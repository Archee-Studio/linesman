use std::collections::BTreeMap;

use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::standards::{
    BEARINGS, BinaryShimPack, DIN6885_KEYS, ISO54_MODULES, din471_ring, din6885_key, din6885_key_ok, gear_ok,
    iso273_medium_hole, iso281_l10h, select_bearing, solve_binary_shim_pack,
};

pub const DEFAULT_AMBIENT_C: f64 = 25.0;
pub const DEFAULT_MAX_OIL_C: f64 = 90.0;
pub const DEFAULT_INPUT_RPM: f64 = 1450.0;
pub const MAX_KEY_LEN_RATIO: f64 = 2.8;
pub const MAX_SKID_DEFLECTION_RATIO: f64 = 0.002;
pub const MAX_SHAFT_SHEAR_MPA: f64 = 35.0;
const MARGIN: f64 = 1.002;
pub const SHIM_TOL_MM: f64 = 0.045;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DriveScale {
    Small,
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ModuleKind {
    M1DriveHead,
    M2HelicalReducer,
    M3BevelSplitter,
    M4PlanetaryFinal,
    M5SkidBay,
    M6BeltTakeoff,
}

impl ModuleKind {
    pub const fn part_counts(self) -> (usize, usize, usize, usize, usize) {
        match self {
            Self::M1DriveHead => (34, 6, 28, 14, 1),
            Self::M2HelicalReducer => (78, 12, 66, 46, 3),
            Self::M3BevelSplitter => (92, 14, 78, 58, 4),
            Self::M4PlanetaryFinal => (84, 12, 72, 52, 3),
            Self::M5SkidBay => (38, 8, 30, 20, 1),
            Self::M6BeltTakeoff => (26, 5, 21, 16, 1),
        }
    }

    pub const fn nominal_efficiency(self) -> f64 {
        match self {
            Self::M1DriveHead => 0.99,
            Self::M2HelicalReducer => 0.975,
            Self::M3BevelSplitter => 0.965,
            Self::M4PlanetaryFinal => 0.96,
            Self::M5SkidBay => 1.0,
            Self::M6BeltTakeoff => 0.95,
        }
    }

    pub const fn short_code(self) -> &'static str {
        match self {
            Self::M1DriveHead => "M1-HEAD",
            Self::M2HelicalReducer => "M2-HELI",
            Self::M3BevelSplitter => "M3-BEVL",
            Self::M4PlanetaryFinal => "M4-PLAN",
            Self::M5SkidBay => "M5-SKID",
            Self::M6BeltTakeoff => "M6-BELT",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanetaryClosure {
    pub z_sun: u32,
    pub z_planet: u32,
    pub z_ring: u32,
    pub n_planets: u32,
    pub tip_clearance_modules: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriveNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub kind: ModuleKind,
    pub depth: usize,
    pub coord_mm: [f64; 3],
    pub stage_ratio: f64,
    pub power_out_kw: f64,
    pub power_in_kw: f64,
    pub efficiency: f64,
    pub rpm_in: f64,
    pub rpm_out: f64,
    pub torque_nm: f64,
    pub gear_module_mm: f64,
    pub gear_face_width_mm: f64,
    pub pinion_teeth: u32,
    pub shaft_d_mm: f64,
    pub shaft_fit: String,
    pub bore_fit: String,
    pub bearing: String,
    pub bearing_l10h: f64,
    pub req_lh: f64,
    pub key_b_mm: f64,
    pub key_len_mm: f64,
    pub ring_d2_mm: f64,
    pub bolt_m: u8,
    pub hole_mm: f64,
    pub housing_area_m2: f64,
    pub shim_pack: BinaryShimPack,
    pub planetary: Option<PlanetaryClosure>,
    pub anchor_force_kn: f64,
    pub pn_signature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BomEntry {
    pub pn: String,
    pub description: String,
    pub qty: usize,
    pub is_cots: bool,
}

pub(crate) fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub(crate) fn compute_bearing_loads(
    kind: ModuleKind,
    torque_nm: f64,
    gear_module_mm: f64,
    pinion_teeth: u32,
) -> (f64, f64, f64) {
    let pitch_r_mm = (0.5 * gear_module_mm * f64::from(pinion_teeth)).max(12.0);
    let ft_kn = (torque_nm / pitch_r_mm).max(0.4);
    let fr_kn = ft_kn * 0.364;
    let fa_kn = match kind {
        ModuleKind::M3BevelSplitter => ft_kn * 0.42,
        ModuleKind::M2HelicalReducer => ft_kn * 0.27,
        _ => ft_kn * 0.12,
    };
    (ft_kn, fr_kn, fa_kn)
}

pub(crate) fn size_gear(torque_nm: f64, z_pinion: u32) -> (f64, f64, u32) {
    let z = z_pinion.max(16);
    for &b_mult in &[10.0_f64, 12.0, 14.0, 16.0] {
        for &m in ISO54_MODULES {
            let b = m * b_mult;
            if gear_ok(torque_nm, m, b, z) {
                return (m, round2(b), z);
            }
        }
    }
    let m = 12.0_f64;
    for z_try in [z, 20, 22, 24, 28, 32] {
        let mut b = m * 16.0;
        while b <= m * 24.0 {
            if gear_ok(torque_nm, m, b, z_try) {
                return (m, round2(b), z_try);
            }
            b += 4.0;
        }
    }
    (m, m * 18.0, z.max(24))
}

fn size_key_len_mm(torque_nm: f64, shaft_d_mm: f64) -> Option<f64> {
    let start = ((shaft_d_mm * 1.1) / 5.0).ceil() * 5.0;
    let max_len = (shaft_d_mm * MAX_KEY_LEN_RATIO).floor();
    let mut len = start.max(20.0);
    while len <= max_len + 1e-6 {
        if din6885_key_ok(torque_nm * MARGIN, shaft_d_mm, len) {
            return Some(len);
        }
        len += 5.0;
    }
    None
}

pub(crate) fn required_housing_area_m2(kind: ModuleKind, power_in_kw: f64, power_out_kw: f64) -> f64 {
    if kind == ModuleKind::M5SkidBay {
        return 0.25;
    }
    let loss_kw = (power_in_kw - power_out_kw).max(0.0);
    let delta_t = (DEFAULT_MAX_OIL_C - DEFAULT_AMBIENT_C).max(1.0);
    let min_area = (loss_kw * 1000.0) / (20.0 * delta_t);
    let padded = (min_area * 1.15).max(0.35);
    ((padded / 0.05).ceil() * 0.05 * 100.0).round() / 100.0
}

pub(crate) fn node_envelope_bbox_mm(nodes: &[DriveNode]) -> [f64; 3] {
    let mut max_x = 800.0_f64;
    let mut max_y = 600.0_f64;
    let mut max_z = 500.0_f64;
    for n in nodes {
        let span = (n.gear_module_mm * 28.0 + n.shaft_d_mm * 3.0).max(260.0);
        max_x = max_x.max(n.coord_mm[0] + span);
        max_y = max_y.max(n.coord_mm[1] + span);
        max_z = max_z.max(n.coord_mm[2] + span * 0.75);
    }
    [(max_x / 50.0).ceil() * 50.0, (max_y / 50.0).ceil() * 50.0, (max_z / 50.0).ceil() * 50.0]
}

#[derive(Clone, Debug)]
pub struct Drive {
    pub scale: DriveScale,
    pub total_instances: usize,
    pub machined_instances: usize,
    pub cots_instances: usize,
    pub skid_deflection_ratio: f64,
    pub nodes: Vec<DriveNode>,
    pub master_bom: Vec<BomEntry>,
}

pub fn gen_drive(seed: u64, scale: DriveScale) -> Drive {
    let mut rng = ChaCha8Rng::seed_from_u64(
        seed ^ match scale {
            DriveScale::Small => 0x1111_2222_3333_4444,
            DriveScale::Medium => 0x5555_6666_7777_8888,
            DriveScale::Large => 0x9999_AAAA_BBBB_CCCC,
        },
    );
    loop {
        let drive = draw_drive(&mut rng, scale);
        if drive.nodes.iter().all(buildable) {
            return drive;
        }
    }
}

fn buildable(n: &DriveNode) -> bool {
    let shear = 16_000.0 * MARGIN * n.torque_nm / (std::f64::consts::PI * n.shaft_d_mm.powi(3));
    shear <= MAX_SHAFT_SHEAR_MPA
        && n.bearing_l10h >= n.req_lh
        && din6885_key_ok(n.torque_nm * MARGIN, n.shaft_d_mm, n.key_len_mm)
}

fn draw_drive(rng: &mut ChaCha8Rng, scale: DriveScale) -> Drive {
    let mut specs: Vec<(ModuleKind, Option<usize>)> = Vec::new();
    match scale {
        DriveScale::Small => {
            specs.push((ModuleKind::M1DriveHead, None));
            specs.push((ModuleKind::M2HelicalReducer, Some(0)));
        }
        DriveScale::Medium => {
            specs.push((ModuleKind::M1DriveHead, None));
            specs.push((ModuleKind::M3BevelSplitter, Some(0)));
            specs.push((ModuleKind::M3BevelSplitter, Some(1)));
            for p in [1, 1, 2, 2, 2] {
                specs.push((ModuleKind::M2HelicalReducer, Some(p)));
            }
            specs.push((ModuleKind::M4PlanetaryFinal, Some(3)));
            specs.push((ModuleKind::M4PlanetaryFinal, Some(6)));
            for i in 0..6 {
                specs.push((ModuleKind::M5SkidBay, Some(i % 3)));
            }
        }
        DriveScale::Large => {
            specs.push((ModuleKind::M1DriveHead, None));
            specs.push((ModuleKind::M1DriveHead, None));
            for spine in 0..2 {
                let mut prev = spine;
                for _ in 0..8 {
                    let id = specs.len();
                    specs.push((ModuleKind::M3BevelSplitter, Some(prev)));
                    prev = id;
                }
            }
            let first_m3 = 2usize;
            for s in 0..16 {
                let parent_m3 = first_m3 + s;
                let a = specs.len();
                specs.push((ModuleKind::M2HelicalReducer, Some(parent_m3)));
                specs.push((ModuleKind::M2HelicalReducer, Some(a)));
                let b = specs.len();
                specs.push((ModuleKind::M2HelicalReducer, Some(parent_m3)));
                specs.push((ModuleKind::M2HelicalReducer, Some(b)));
            }
            let first_m2 = 18usize;
            for k in 0..16 {
                specs.push((ModuleKind::M4PlanetaryFinal, Some(first_m2 + k * 4 + 1)));
            }
            for k in 0..12 {
                specs.push((ModuleKind::M6BeltTakeoff, Some(first_m2 + k * 4 + 3)));
            }
            for k in 0..48 {
                specs.push((ModuleKind::M5SkidBay, Some(first_m3 + (k % 16))));
            }
        }
    }

    let n = specs.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut depth = vec![0usize; n];
    for (i, &(_, parent)) in specs.iter().enumerate() {
        if let Some(p) = parent {
            children[p].push(i);
            depth[i] = depth[p] + 1;
        }
    }

    let load = if scale == DriveScale::Large { 15..=85 } else { 30..=250 };
    let mut power_out = vec![0.0f64; n];
    let mut power_in = vec![0.0f64; n];
    let mut eff = vec![0.97f64; n];
    let mut req_lh = vec![15_000.0f64; n];
    let mut ratio = vec![1.0f64; n];

    for i in 0..n {
        let kind = specs[i].0;
        eff[i] = kind.nominal_efficiency();
        ratio[i] = match kind {
            ModuleKind::M1DriveHead | ModuleKind::M5SkidBay => 1.0,
            ModuleKind::M2HelicalReducer => [2.5, 3.15, 4.0, 5.0][rng.gen_range(0..4)],
            ModuleKind::M3BevelSplitter => [1.5, 2.0, 2.5][rng.gen_range(0..3)],
            ModuleKind::M4PlanetaryFinal => [4.0, 5.0, 6.0][rng.gen_range(0..3)],
            ModuleKind::M6BeltTakeoff => [1.6, 2.0, 2.5][rng.gen_range(0..3)],
        };
        req_lh[i] = [10_000.0, 15_000.0, 20_000.0, 25_000.0][rng.gen_range(0..4)];
        if children[i].is_empty() && kind != ModuleKind::M5SkidBay {
            power_out[i] = (rng.gen_range(load.clone()) as f64) / 10.0;
        }
    }

    for i in (0..n).rev() {
        if specs[i].0 == ModuleKind::M5SkidBay {
            continue;
        }
        let child_sum: f64 =
            children[i].iter().filter(|&&c| specs[c].0 != ModuleKind::M5SkidBay).map(|&c| power_in[c]).sum();
        if child_sum > 0.0 {
            power_out[i] = child_sum;
        }
        power_in[i] = power_out[i] / eff[i];
    }

    let mut rpm_in = vec![DEFAULT_INPUT_RPM; n];
    let mut rpm_out = vec![DEFAULT_INPUT_RPM; n];
    let mut nodes = Vec::with_capacity(n);

    for i in 0..n {
        let (kind, parent) = specs[i];
        if let Some(p) = parent {
            rpm_in[i] = rpm_out[p];
        }
        rpm_out[i] = (rpm_in[i] / ratio[i]).max(12.0);

        let p_in_r = round3(power_in[i]);
        let p_out_r = round3(power_out[i]);
        let rpm_in_r = round2(rpm_in[i]);
        let rpm_out_r = round2(rpm_out[i]);

        let p_kw = p_in_r.max(0.5);
        let omega = std::f64::consts::TAU * rpm_out_r / 60.0;
        let torque_nm = round2((p_kw * 1000.0) / omega);

        let planetary = if kind == ModuleKind::M4PlanetaryFinal {
            let n_p = 4u32;
            let z_s = 16u32 + ((i as u32 % 3) * 4);
            let z_p = 18u32 + ((i as u32 % 2) * 2);
            let z_r = z_s + 2 * z_p;
            let tip_clear = ((z_s + z_p) as f64) * (std::f64::consts::PI / f64::from(n_p)).sin() - (z_p as f64 + 2.0);
            Some(PlanetaryClosure {
                z_sun: z_s,
                z_planet: z_p,
                z_ring: z_r,
                n_planets: n_p,
                tip_clearance_modules: round3(tip_clear),
            })
        } else {
            None
        };

        let base_z_pinion = planetary.as_ref().map_or(18u32, |pl| pl.z_sun);
        let (module, face_width_mm, pinion_teeth) = size_gear(torque_nm, base_z_pinion);

        let mut d_min = ((16.0 * torque_nm * 1000.0) / (std::f64::consts::PI * 35.0)).cbrt().max(20.0);
        let (ft_kn, fr_kn, fa_kn) = compute_bearing_loads(kind, torque_nm, module, pinion_teeth);

        let mut bearing = select_bearing(d_min, fr_kn, fa_kn, rpm_out_r, req_lh[i]);
        let key_len_mm = loop {
            if let Some(len) = size_key_len_mm(torque_nm, bearing.bore_mm) {
                break len;
            }
            if let Some(next_b) = BEARINGS
                .iter()
                .copied()
                .filter(|b| b.bore_mm > bearing.bore_mm + 0.1)
                .min_by(|a, b| a.bore_mm.total_cmp(&b.bore_mm))
            {
                d_min = next_b.bore_mm;
                bearing = select_bearing(d_min, fr_kn, fa_kn, rpm_out_r, req_lh[i]);
            } else {
                break (bearing.bore_mm * MAX_KEY_LEN_RATIO).floor();
            }
        };

        let l10h = iso281_l10h(bearing, fr_kn, fa_kn, rpm_out_r);
        let shaft_d = bearing.bore_mm;
        let key = din6885_key(shaft_d).unwrap_or(DIN6885_KEYS[0]);
        let ring = din471_ring(shaft_d);

        let bolt_m = bolt_for_torque(torque_nm);
        let hole_mm = iso273_medium_hole(bolt_m).unwrap_or(11.0);
        let housing_area_m2 = required_housing_area_m2(kind, p_in_r, p_out_r);

        let nominal_gap = 0.8 + ((i % 7) as f64) * 0.15;
        let shim_pack = solve_binary_shim_pack(nominal_gap, 0.045, 0.05, 0.25);

        let anchor_force_kn = round2((ft_kn + fr_kn + fa_kn).max(1.0));
        let coord_mm = [
            round2(250.0 + (depth[i] as f64) * 480.0),
            round2(250.0 + ((i % 8) as f64) * 340.0),
            round2(180.0 + ((i / 8) as f64) * 280.0),
        ];
        let pn_signature = signature(kind, module, bearing.designation, bolt_m, shim_pack.shim_total_mm);

        nodes.push(DriveNode {
            id: i,
            parent,
            kind,
            depth: depth[i],
            coord_mm,
            stage_ratio: ratio[i],
            power_out_kw: p_out_r,
            power_in_kw: p_in_r,
            efficiency: eff[i],
            rpm_in: rpm_in_r,
            rpm_out: rpm_out_r,
            torque_nm,
            gear_module_mm: module,
            gear_face_width_mm: face_width_mm,
            pinion_teeth,
            shaft_d_mm: shaft_d,
            shaft_fit: if bearing.tapered { "m6".into() } else { "k6".into() },
            bore_fit: "H7".into(),
            bearing: bearing.designation.to_string(),
            bearing_l10h: l10h.round(),
            req_lh: req_lh[i],
            key_b_mm: key.b,
            key_len_mm,
            ring_d2_mm: ring.map_or(0.0, |r| r.d2),
            bolt_m,
            hole_mm,
            housing_area_m2,
            shim_pack,
            planetary,
            anchor_force_kn,
            pn_signature,
        });
    }

    let counts: Vec<_> = nodes.iter().map(|x| x.kind.part_counts()).collect();
    let skid_deflection_ratio = skid_ratio(&nodes);
    let master_bom = build_bom(&nodes);
    Drive {
        scale,
        total_instances: counts.iter().map(|c| c.0).sum(),
        machined_instances: counts.iter().map(|c| c.1).sum(),
        cots_instances: counts.iter().map(|c| c.2).sum(),
        skid_deflection_ratio,
        nodes,
        master_bom,
    }
}

pub fn signature(kind: ModuleKind, module: f64, bearing: &str, bolt_m: u8, shim: f64) -> String {
    format!("{}-m{module:.1}-b{bearing}-M{bolt_m}-sh{shim:.1}", kind.short_code())
}

pub fn build_bom(nodes: &[DriveNode]) -> Vec<BomEntry> {
    let mut rows: BTreeMap<(String, bool), (String, usize)> = BTreeMap::new();
    let mut add = |pn: String, is_cots: bool, description: String, qty: usize| {
        rows.entry((pn, is_cots)).or_insert((description, 0)).1 += qty;
    };
    for n in nodes {
        let (_, machined, cots, _, _) = n.kind.part_counts();
        let planetary = n.kind == ModuleKind::M4PlanetaryFinal;
        let slots = if planetary { machined - 3 } else { machined };
        for slot in 1..=slots {
            let qty = if planetary && slot == 1 { 4 } else { 1 };
            let pn = format!("TD-{}-P{slot:02}", n.pn_signature);
            add(pn, false, format!("{} machined part {slot}", n.kind.short_code()), qty);
        }
        add(format!("ISO15-{}", n.bearing), true, format!("Rolling bearing {}", n.bearing), 4);
        add(format!("ISO4014-M{}", n.bolt_m), true, format!("Hex bolt M{}", n.bolt_m), cots - 4);
    }
    rows.into_iter().map(|((pn, is_cots), (description, qty))| BomEntry { pn, description, qty, is_cots }).collect()
}

pub fn skid_ratio(nodes: &[DriveNode]) -> f64 {
    let load: f64 = nodes.iter().map(|x| x.anchor_force_kn).sum();
    let span = 1200.0_f64;
    let inertia = (load * 1.0e5).max(8.5e7);
    let sag = (load * 1000.0 * span.powi(3)) / (384.0 * 210_000.0 * inertia);
    (sag / span * 1e6).round() / 1e6
}

pub fn bolt_for_torque(torque_nm: f64) -> u8 {
    match torque_nm {
        t if t < 120.0 => 8,
        t if t < 450.0 => 10,
        t if t < 1200.0 => 12,
        t if t < 3000.0 => 16,
        _ => 20,
    }
}
