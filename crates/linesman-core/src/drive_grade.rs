use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::compare::{Feature, Lines, match_features};
use crate::drive::{
    BomEntry, DEFAULT_AMBIENT_C, DEFAULT_INPUT_RPM, DEFAULT_MAX_OIL_C, Drive, DriveNode, DriveScale, MAX_KEY_LEN_RATIO,
    MAX_SHAFT_SHEAR_MPA, MAX_SKID_DEFLECTION_RATIO, ModuleKind, SHIM_TOL_MM, bolt_for_torque, build_bom,
    compute_bearing_loads, node_envelope_bbox_mm, required_housing_area_m2, signature, size_gear, skid_ratio,
};
use crate::drive_sheet::{CONVENTION, footprint, general_arrangement, node_dims, node_features, node_sheet};
use crate::dxf_ir::{AS_PRINTED, SheetIR, ingest_dxf_path, read_capped};
use crate::envelope::emit_envelope_step;
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::standards::{
    BEARINGS, DIN471_GROOVES, din471_ring, din6885_key, din6885_key_ok, gear_ok, iso273_medium_hole, iso281_l10h,
    thermal_oil_ok,
};
use crate::text::{first_number, normal};
use crate::verdict::Verdict;

pub const LINE_TOL: f64 = 0.1;
pub const DIM_TOL: f64 = 0.2;
const RELATIVE: f64 = 0.01;
const SKID_WEIGHT: f64 = 0.1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Port {
    pub node_id: usize,
    pub kind: ModuleKind,
    pub parent: Option<usize>,
    pub depth: usize,
    pub coord_mm: [f64; 3],
    pub stage_ratio: f64,
    pub efficiency: f64,
    pub req_lh: f64,
    pub axial_gap_mm: f64,
    pub power_out_kw: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DriveSpec {
    pub task_id: String,
    pub scale: DriveScale,
    pub envelope_bbox_mm: [f64; 3],
    pub ambient_c: f64,
    pub max_oil_c: f64,
    pub input_rpm: f64,
    pub total_instances: usize,
    pub machined_instances: usize,
    pub cots_instances: usize,
    pub ports: Vec<Port>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Design {
    pub skid_deflection_ratio: f64,
    pub nodes: Vec<DriveNode>,
}

pub fn drive_spec(id: &str, drive: &Drive) -> DriveSpec {
    let mut has_load = vec![false; drive.nodes.len()];
    for n in drive.nodes.iter().filter(|n| n.kind != ModuleKind::M5SkidBay) {
        if let Some(slot) = n.parent.and_then(|p| has_load.get_mut(p)) {
            *slot = true;
        }
    }
    let ports = drive
        .nodes
        .iter()
        .map(|n| Port {
            node_id: n.id,
            kind: n.kind,
            parent: n.parent,
            depth: n.depth,
            coord_mm: n.coord_mm,
            stage_ratio: n.stage_ratio,
            efficiency: n.efficiency,
            req_lh: n.req_lh,
            axial_gap_mm: n.shim_pack.nominal_gap_mm,
            power_out_kw: (!has_load[n.id] && n.kind != ModuleKind::M5SkidBay).then_some(n.power_out_kw),
        })
        .collect();
    DriveSpec {
        task_id: id.to_string(),
        scale: drive.scale,
        envelope_bbox_mm: node_envelope_bbox_mm(&drive.nodes),
        ambient_c: DEFAULT_AMBIENT_C,
        max_oil_c: DEFAULT_MAX_OIL_C,
        input_rpm: DEFAULT_INPUT_RPM,
        total_instances: drive.total_instances,
        machined_instances: drive.machined_instances,
        cots_instances: drive.cots_instances,
        ports,
    }
}

const RULES: &str = "\
## Sizing rules

- Power: a node without driven children delivers the power_out_kw in spec.json; every other node delivers the \
sum of its children's power_in_kw. power_in_kw = power_out_kw / efficiency. Skid bays (M5SkidBay) carry no power \
and count as 0 kW.
- Speed: rpm_in is the parent's rpm_out, or input_rpm at a root. rpm_out = rpm_in / stage_ratio, at least 12.
- Torque: torque_nm = 9549.3 x max(power_in_kw, 0.5) / rpm_out.
- Loads: F_t = torque / max(m z / 2, 12) and at least 0.4 kN, F_r = 0.364 F_t, F_a = 0.42 F_t for M3BevelSplitter, \
0.27 F_t for M2HelicalReducer, 0.12 F_t for the others. anchor_force_kn = max(F_t + F_r + F_a, 1).
- Shaft: diameter equals the bearing bore, torsional shear at most 35 MPa, and no more than twice the smallest \
catalogue bore that meets the shear, bearing life and key rules under the same loads.
- Bearing: one from the catalogue below, with a life of at least req_lh. Life in hours = 10^6 / (60 rpm_out) x \
(C / P)^p, p = 3 for ball and 10/3 for tapered bearings (ISO 281). P = F_r while F_a / F_r is at most e, else \
X F_r + Y F_a.
- Gear: module from 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10, 12; face width b from 8 to 24 modules; at least 12 teeth. With \
F = 2000 torque / (m z) in N and d = m z: F / (b m) x (3.8 + 12 / z) x 1.5 at most 430 MPa and \
416.7 x sqrt(F / (d b) x 1.96) at most 1350 MPa. This is a short model for this task, not ISO 6336. The tip diameter \
m (z + 2) is at most 120 mm, or twice that of the smallest module that passes with 16 teeth and b = 10 m (wider only \
if no module does), whichever is more.
- Key: DIN 6885 width and hub depth t2 for the shaft; with F = 2000 torque / shaft in N and l = key length - key \
width, F / (l t2) at most 150 MPa and F / (l b) at most 90 MPa; length at most 2.8 shaft diameters.
- Ring groove: DIN 471. Bolt: M8 below 120 Nm, M10 below 450, M12 below 1200, M16 below 3000, else M20. Hole: \
ISO 273 medium.
- Housing: oil at most max_oil_c in ambient_c at 20 W/m2K, and at most three times the area needed (areas up to \
1 m2 are always accepted).
- Shims: from 0.1, 0.2, 0.4 and 0.8 mm, at most eight, leaving 0.05 to 0.25 mm of end play at both ends of the \
+-0.045 mm stack tolerance around axial_gap_mm.
- M4PlanetaryFinal: sun teeth = pinion teeth, ring = sun + 2 planet, four planets that assemble and clear each other.
- Skid: skid_deflection_ratio = F L^2 / (384 E I) with F the sum of anchor forces, L = 1200 mm, E = 210 GPa and \
I = max(F[kN] x 1e5, 8.5e7) mm4; at most 0.002.

## Files

- design_manifest.json: {\"skid_deflection_ratio\": ..., \"nodes\": [...]} with one entry per port, in order, as in \
node.example.json.
- master_bom.json: a list of {\"pn\", \"description\", \"qty\", \"is_cots\"}. With SIG = \
<code>-m<module, 1 decimal>-b<bearing>-M<bolt>-sh<shim total, 1 decimal> and code from M1-HEAD, M2-HELI, M3-BEVL, \
M4-PLAN, M5-SKID, M6-BELT, each node adds: machined parts TD-SIG-P01 onwards, one each (M1 6, M2 12, M3 14, M4 9 \
with four of P01, M5 8, M6 5); four bearings ISO15-<bearing>; bolts ISO4014-M<bolt> (M1 24, M2 62, M3 74, M4 68, \
M5 26, M6 17). Equal numbers are added up.
- ga.dxf and sheets/sub_<node id>.dxf as below.

## Scoring

Each node scores its numbers times its sheet. Skid bays carry no load and weigh a tenth of another node. A sheet is compared line by line with the sizes you state in \
design_manifest.json, so numbers without the drawing, or a drawing of something else, score nothing. The match is squared, and under one half it is \
zero. Nodes make 80 \
percent of the score, the general arrangement 10 and the bill of materials 10; the last two count only as far as \
the nodes do.

## Drawing convention

";

pub fn write_drive_task(spec: &DriveSpec, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let mut md = format!(
        "# Transfer drive {}\n\nSize and draw a machine of {} nodes and {} parts ({} machined, {} bought). The duty, \
         the tree of nodes and their places are in spec.json; envelope.step is the space it must stay in.\n\n",
        spec.task_id,
        spec.ports.len(),
        spec.total_instances,
        spec.machined_instances,
        spec.cots_instances,
    );
    md.push_str(RULES);
    md.push_str(CONVENTION);
    md.push('\n');
    md.push_str(AS_PRINTED);
    md.push_str(
        "\n## Bearing catalogue\n\nThe catalogue for this task. Sizes follow ISO 15 and ISO 355. The rating C is computed \
         from them and is no maker's value.\n\n| Bearing | Kind | d | D | B | C kN | e | X | Y |\n|---|---|---|---|---|---|---|---|---|\n",
    );
    for b in BEARINGS {
        let (e, x, y) = b.axial();
        let kind = if b.tapered { "tapered" } else { "ball" };
        let _ = writeln!(
            md,
            "| {} | {kind} | {} | {} | {} | {} | {e} | {x} | {y} |",
            b.designation,
            b.bore_mm,
            b.od_mm,
            b.width_mm,
            b.rating_kn(),
        );
    }
    md.push_str("\n## Ring grooves, DIN 471\n\n| Shaft | d2 | Width |\n|---|---|---|\n");
    for (d, floor, width) in DIN471_GROOVES {
        let _ = writeln!(md, "| {d} | {floor} | {width} |");
    }
    std::fs::write(out.join("TASK.md"), md)?;
    std::fs::write(out.join("spec.json"), serde_json::to_string_pretty(spec)?)?;
    std::fs::write(out.join("envelope.step"), emit_envelope_step(spec.envelope_bbox_mm))?;
    let example = crate::drive::gen_drive(0, DriveScale::Medium).nodes.into_iter().nth(8);
    std::fs::write(out.join("node.example.json"), serde_json::to_string_pretty(&example)?)?;
    Ok(())
}

pub fn write_drive_answer(drive: &Drive, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out.join("sheets"))?;
    std::fs::write(out.join("ga.dxf"), general_arrangement(&drive.nodes).to_dxf())?;
    for n in &drive.nodes {
        std::fs::write(out.join(format!("sheets/sub_{}.dxf", n.id)), node_sheet(n).to_dxf())?;
    }
    std::fs::write(out.join("master_bom.json"), serde_json::to_string_pretty(&drive.master_bom)?)?;
    let design = Design { skid_deflection_ratio: drive.skid_deflection_ratio, nodes: drive.nodes.clone() };
    std::fs::write(out.join("design_manifest.json"), serde_json::to_string_pretty(&design)?)?;
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct Duty {
    p_in: f64,
    p_out: f64,
    rpm_in: f64,
    rpm_out: f64,
    torque: f64,
}

fn duties(spec: &DriveSpec) -> Vec<Duty> {
    let n = spec.ports.len();
    let mut p_in = vec![0.0; n];
    let mut p_out = vec![0.0; n];
    for (i, port) in spec.ports.iter().enumerate().rev() {
        if port.kind == ModuleKind::M5SkidBay {
            continue;
        }
        if let Some(p) = port.power_out_kw {
            p_out[i] = p;
        }
        p_in[i] = p_out[i] / port.efficiency;
        if let Some(parent) = port.parent {
            p_out[parent] += p_in[i];
        }
    }
    let mut out: Vec<Duty> = Vec::with_capacity(n);
    for (i, port) in spec.ports.iter().enumerate() {
        let rpm_in = port.parent.and_then(|p| out.get(p)).map_or(spec.input_rpm, |d| d.rpm_out);
        let rpm_out = (rpm_in / port.stage_ratio).max(12.0);
        let torque = p_in[i].max(0.5) * 60_000.0 / (std::f64::consts::TAU * rpm_out);
        out.push(Duty { p_in: p_in[i], p_out: p_out[i], rpm_in, rpm_out, torque });
    }
    out
}

fn close(a: f64, b: f64) -> bool {
    a.is_finite() && (a - b).abs() <= RELATIVE * b.abs().max(0.05)
}

fn share(checks: &[(&str, bool)], node: usize, notes: &mut Vec<String>) -> f64 {
    let bad: Vec<&str> = checks.iter().filter(|c| !c.1).map(|c| c.0).collect();
    if !bad.is_empty() {
        notes.push(format!("node {node}: {}", bad.join(", ")));
    }
    (checks.len() - bad.len()) as f64 / checks.len() as f64
}

fn node_numbers(n: &DriveNode, port: &Port, duty: Duty, spec: &DriveSpec, notes: &mut Vec<String>) -> f64 {
    let place = n.coord_mm.iter().zip(port.coord_mm).all(|(a, b)| (a - b).abs() <= 0.01);
    if n.id != port.node_id || n.kind != port.kind || n.parent != port.parent || !place {
        notes.push(format!("node {}: not the node in spec.json", port.node_id));
        return 0.0;
    }
    let t = duty.torque;
    let chain = share(
        &[
            ("power", close(n.power_in_kw, duty.p_in) && close(n.power_out_kw, duty.p_out)),
            ("speed", close(n.rpm_in, duty.rpm_in) && close(n.rpm_out, duty.rpm_out)),
            ("torque", close(n.torque_nm, t)),
            ("ratio", close(n.stage_ratio, port.stage_ratio) && close(n.efficiency, port.efficiency)),
        ],
        n.id,
        notes,
    );
    let (ft, fr, fa) = compute_bearing_loads(n.kind, t, n.gear_module_mm, n.pinion_teeth);
    let bearing = BEARINGS.iter().find(|b| b.designation == n.bearing);
    let life = bearing.map_or(0.0, |b| iso281_l10h(*b, fr, fa, duty.rpm_out));
    let torsion = (16_000.0 * t / (std::f64::consts::PI * MAX_SHAFT_SHEAR_MPA)).cbrt();
    let least_bore = BEARINGS
        .iter()
        .filter(|b| b.bore_mm >= torsion - 0.01 && iso281_l10h(**b, fr, fa, duty.rpm_out) >= port.req_lh)
        .filter(|b| din6885_key_ok(t, b.bore_mm, (MAX_KEY_LEN_RATIO * b.bore_mm).floor()))
        .fold(0.0_f64, |m, b| if m == 0.0 { b.bore_mm } else { m.min(b.bore_mm) });
    let (m, z, b) = (n.gear_module_mm, n.pinion_teeth, n.gear_face_width_mm);
    let least = size_gear(t, 16);
    let largest = 2.0 * least.0 * f64::from(least.2 + 2);
    let gear = crate::standards::ISO54_MODULES.iter().any(|v| (v - m).abs() < 1e-6)
        && (8.0 * m - 0.01..=24.0 * m + 0.01).contains(&b)
        && gear_ok(t, m, b, z)
        && m * f64::from(z + 2) <= largest.max(120.0);
    let key = din6885_key(n.shaft_d_mm).is_ok_and(|k| (k.b - n.key_b_mm).abs() < 1e-6)
        && n.key_len_mm <= MAX_KEY_LEN_RATIO * n.shaft_d_mm + 1e-6
        && din6885_key_ok(t, n.shaft_d_mm, n.key_len_mm);
    let sizing = [
        ("shaft", {
            let d = n.shaft_d_mm;
            bearing.is_some_and(|b| (b.bore_mm - d).abs() < 1e-6) && d >= torsion - 0.01 && d <= 2.0 * least_bore
        }),
        ("bearing life", life >= port.req_lh && close(n.req_lh, port.req_lh)),
        ("gear", gear),
        ("key", key),
    ];
    let failed = sizing.iter().filter(|c| !c.1).count();
    share(&sizing, n.id, notes);
    if failed > 1 {
        return 0.0;
    }
    let loss = duty.p_in - duty.p_out;
    let area = n.housing_area_m2;
    let needed = required_housing_area_m2(n.kind, duty.p_in, duty.p_out);
    let sh = &n.shim_pack;
    let total: f64 = sh.shims_mm.iter().sum();
    let play = port.axial_gap_mm - total;
    let shims = sh.shims_mm.len() <= 8
        && sh.shims_mm.iter().all(|s| [0.1, 0.2, 0.4, 0.8].iter().any(|d| (s - d).abs() < 1e-6))
        && (total - sh.shim_total_mm).abs() < 1e-3
        && (play - SHIM_TOL_MM - sh.endplay_min_mm).abs() < 2e-3
        && (play + SHIM_TOL_MM - sh.endplay_max_mm).abs() < 2e-3
        && play - SHIM_TOL_MM >= 0.049
        && play + SHIM_TOL_MM <= 0.251;
    let fits = ["k6", "m6", "js6"].contains(&n.shaft_fit.as_str()) && n.bore_fit == "H7";
    let name = signature(n.kind, m, &n.bearing, n.bolt_m, sh.shim_total_mm);
    let details = share(
        &[
            ("ring groove", din471_ring(n.shaft_d_mm).is_some_and(|g| (g.d2 - n.ring_d2_mm).abs() < 0.01)),
            ("bolt", n.bolt_m == bolt_for_torque(t)),
            ("bolt hole", iso273_medium_hole(n.bolt_m).is_ok_and(|h| (h - n.hole_mm).abs() < 0.01)),
            (
                "housing",
                thermal_oil_ok(loss.max(0.0), area, spec.ambient_c, spec.max_oil_c) && area <= (3.0 * needed).max(1.0),
            ),
            ("shims", shims),
            ("planets", planets_ok(n)),
            ("anchor force", close(n.anchor_force_kn, (ft + fr + fa).max(1.0))),
            ("fits", fits),
            ("stated life", close(n.bearing_l10h, life)),
            ("part signature", n.pn_signature == name),
        ],
        n.id,
        notes,
    );
    0.25 * chain + 0.5 * (1.0 - 0.5 * failed as f64) + 0.25 * details
}

fn planets_ok(n: &DriveNode) -> bool {
    match (&n.planetary, n.kind) {
        (None, kind) => kind != ModuleKind::M4PlanetaryFinal,
        (Some(p), ModuleKind::M4PlanetaryFinal) => {
            let small = p.z_sun < 500 && p.z_planet < 500 && p.z_ring < 2000;
            let clear = || {
                let across = f64::from(p.z_sun + p.z_planet) * (std::f64::consts::PI / 4.0).sin();
                across - f64::from(p.z_planet + 2)
            };
            small
                && p.z_sun == n.pinion_teeth
                && p.z_planet >= 12
                && p.z_ring == p.z_sun + 2 * p.z_planet
                && p.n_planets == 4
                && (p.z_sun + p.z_ring).is_multiple_of(4)
                && clear() > 0.0
                && (clear() - p.tip_clearance_modules).abs() < 0.01
        }
        _ => false,
    }
}

fn dim_share(sheet: &SheetIR, n: &DriveNode, features: &[Feature], drawn: &[f64], notes: &mut Vec<String>) -> f64 {
    let wanted = node_dims(n);
    let mut used = vec![false; sheet.dims.len()];
    let mut got = 0.0;
    let mut missing = Vec::new();
    for w in &wanted {
        let host: Vec<&Feature> = features
            .iter()
            .zip(drawn)
            .filter(|(f, share)| w.on.contains(&f.name) && **share >= 0.8)
            .map(|(f, _)| f)
            .collect();
        let lines = Lines::new(host.iter().flat_map(|f| f.segs.iter()));
        let hit = sheet.dims.iter().enumerate().position(|(i, d)| {
            let text = normal(&d.raw_text);
            let value =
                if text.is_empty() || text.contains("<>") { Some(d.measured * d.dimlfac) } else { first_number(&text) };
            !used[i]
                && !host.is_empty()
                && d.points.len() >= 2
                && (d.measured - w.value).abs() <= 0.01
                && (d.dimlfac - 1.0).abs() < 1e-6
                && value.is_some_and(|v| (v - w.value).abs() <= 0.01)
                && w.fit.as_ref().is_none_or(|f| text.contains(f.as_str()))
                && d.points.iter().all(|p| lines.near(*p, DIM_TOL))
        });
        if let Some(i) = hit {
            used[i] = true;
            got += 1.0;
        } else {
            missing.push(w.name);
        }
    }
    let extra = used.iter().filter(|u| !**u).count();
    if !missing.is_empty() {
        notes.push(format!("node {}: no true dimension for {}", n.id, missing.join(", ")));
    }
    let clutter = (extra as f64 - wanted.len() as f64).max(0.0) / 20.0;
    (got / wanted.len().max(1) as f64 - clutter).max(0.0)
}

fn sheet_score(path: &Path, n: &DriveNode, limits: &Limits, notes: &mut Vec<String>) -> f64 {
    let sheet = match ingest_dxf_path(path, limits) {
        Ok(s) if s.insunits_mm => s,
        Ok(_) => {
            notes.push(format!("node {}: the sheet is not in millimetres", n.id));
            return 0.0;
        }
        Err(e) => {
            notes.push(format!("node {}: {e}", n.id));
            return 0.0;
        }
    };
    let features = node_features(n);
    if features.is_empty() {
        notes.push(format!("node {}: the stated sizes cannot be drawn", n.id));
        return 0.0;
    }
    let got = match_features(&sheet.segs, &features, LINE_TOL);
    let missing: Vec<&str> = features.iter().zip(&got.drawn).filter(|(_, s)| **s < 1.0).map(|(f, _)| f.name).collect();
    if !missing.is_empty() {
        notes.push(format!("node {}: not drawn as stated: {}", n.id, missing.join(", ")));
    }
    if got.clean < 1.0 {
        notes.push(format!("node {}: {:.0}% of the lines belong to the part", n.id, 100.0 * got.clean));
    }
    if got.score <= 0.0 {
        return 0.0;
    }
    got.score * got.score * (0.7 + 0.3 * dim_share(&sheet, n, &features, &got.drawn, notes))
}

fn arrangement_score(
    path: &Path,
    spec: &DriveSpec,
    nodes: &[DriveNode],
    limits: &Limits,
    notes: &mut Vec<String>,
) -> f64 {
    let sheet = match ingest_dxf_path(path, limits) {
        Ok(s) if s.insunits_mm => s,
        Ok(_) => {
            notes.push("ga.dxf is not in millimetres".into());
            return 0.0;
        }
        Err(e) => {
            notes.push(format!("ga.dxf: {e}"));
            return 0.0;
        }
    };
    let marks: Vec<_> = nodes.iter().zip(&spec.ports).filter_map(|(n, p)| footprint(n, p.coord_mm)).collect();
    if marks.len() != spec.ports.len() {
        return 0.0;
    }
    let features: Vec<Feature> = marks.iter().flat_map(|m| m.features.iter().cloned()).collect();
    let got = match_features(&sheet.segs, &features, 0.5);
    let mut unnamed: Vec<usize> = marks
        .iter()
        .flat_map(|m| m.boxes.iter().map(move |b| (m.node, b)))
        .filter(|(node, b)| {
            let name = format!("N{node}");
            !sheet.texts.iter().any(|t| {
                t.text == name
                    && t.anchor[0] >= b[0]
                    && t.anchor[0] <= b[2]
                    && t.anchor[1] >= b[1]
                    && t.anchor[1] <= b[3]
            })
        })
        .map(|(node, _)| node)
        .collect();
    let names = 1.0 - unnamed.len() as f64 / (2 * marks.len()) as f64;
    unnamed.dedup();
    let score = got.score * (0.7 + 0.3 * names);
    if score < 1.0 {
        let mut at = 0;
        let mut undrawn = Vec::new();
        for m in &marks {
            let next = at + m.features.len();
            if got.drawn[at..next].iter().any(|s| *s < 1.0) {
                undrawn.push(m.node);
            }
            at = next;
        }
        notes.push(format!("ga.dxf: {:.0}% matches the stated machine", 100.0 * score));
        for (list, what) in [(undrawn, "not drawn as stated"), (unnamed, "without its name in the box")] {
            if !list.is_empty() {
                let names: Vec<String> = list.iter().take(5).map(|n| format!("N{n}")).collect();
                notes.push(format!("ga.dxf: {} nodes {what}, for example {}", list.len(), names.join(", ")));
            }
        }
    }
    score
}

fn short(name: &str) -> String {
    name.chars().take(40).collect()
}

fn bom_score(bom: &[BomEntry], nodes: &[DriveNode], notes: &mut Vec<String>) -> f64 {
    let mut want: BTreeMap<(String, bool), usize> = BTreeMap::new();
    for b in build_bom(nodes) {
        *want.entry((b.pn, b.is_cots)).or_default() += b.qty;
    }
    let mut got: BTreeMap<(String, bool), usize> = BTreeMap::new();
    for b in bom {
        let slot = got.entry((b.pn.clone(), b.is_cots)).or_default();
        *slot = slot.saturating_add(b.qty);
    }
    let same: usize = want.iter().map(|(k, q)| got.get(k).map_or(0, |g| *g.min(q))).sum();
    let all: f64 = want.values().map(|q| *q as f64).sum::<f64>().max(got.values().map(|q| *q as f64).sum());
    let rows =
        want.iter().filter(|(k, q)| got.get(*k) == Some(q)).count() as f64 / want.len().max(got.len()).max(1) as f64;
    let score = 0.5 * same as f64 / all.max(1.0) + 0.5 * rows;
    if score < 1.0 {
        let bad = want.iter().filter(|(k, q)| got.get(*k) != Some(q)).map(|(k, q)| format!("{q} x {}", k.0));
        let bad: Vec<String> = bad.take(3).collect();
        let odd: Vec<String> = got.keys().filter(|k| !want.contains_key(*k)).map(|k| short(&k.0)).take(3).collect();
        let mut note = format!("master_bom.json: {:.0}% matches the stated machine", 100.0 * score);
        if !bad.is_empty() {
            note += &format!("; it needs {}", bad.join(", "));
        }
        if !odd.is_empty() {
            note += &format!("; not in the machine: {}", odd.join(", "));
        }
        notes.push(note);
    }
    score
}

fn json<T: serde::de::DeserializeOwned>(path: &Path, limits: &Limits) -> Result<T> {
    Ok(serde_json::from_slice(&read_capped(path, limits)?)?)
}

pub fn grade_drive(answer: &Path, spec: &DriveSpec, limits: &Limits) -> Result<Verdict> {
    let design: Design = json(&answer.join("design_manifest.json"), limits)?;
    let bom: Vec<BomEntry> = json(&answer.join("master_bom.json"), limits)?;
    if design.nodes.len() != spec.ports.len() {
        return Err(Error::InvalidGeometry(format!(
            "design_manifest.json has {} nodes, the task has {}",
            design.nodes.len(),
            spec.ports.len()
        )));
    }
    let mut notes = Vec::new();
    let duties = duties(spec);
    let rows: Vec<(f64, Vec<String>)> = design
        .nodes
        .par_iter()
        .zip(&spec.ports)
        .zip(&duties)
        .map(|((n, port), duty)| {
            let mut notes = Vec::new();
            let numbers = node_numbers(n, port, *duty, spec, &mut notes);
            let path = answer.join(format!("sheets/sub_{}.dxf", port.node_id));
            let drawn = sheet_score(&path, n, limits, &mut notes);
            (numbers * drawn, notes)
        })
        .collect();
    let weight = |p: &Port| if p.kind == ModuleKind::M5SkidBay { SKID_WEIGHT } else { 1.0 };
    let whole: f64 = spec.ports.iter().map(weight).sum();
    let nodes = rows.iter().zip(&spec.ports).map(|(r, p)| r.0 * weight(p)).sum::<f64>() / whole.max(1.0);
    notes.extend(rows.into_iter().flat_map(|r| r.1));
    let skid = design.skid_deflection_ratio;
    let skid_ok = (skid - skid_ratio(&design.nodes)).abs() <= 2e-5 && skid <= MAX_SKID_DEFLECTION_RATIO;
    if !skid_ok {
        notes.push("design_manifest.json: skid_deflection_ratio is wrong".into());
    }
    let arrangement = arrangement_score(&answer.join("ga.dxf"), spec, &design.nodes, limits, &mut notes);
    let bill = bom_score(&bom, &design.nodes, &mut notes);
    let rest = 0.1 * arrangement + 0.08 * bill + if skid_ok { 0.02 } else { 0.0 };
    Ok(Verdict::new(0.8 * nodes + rest * nodes, notes))
}
