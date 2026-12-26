use crate::compare::Feature;
use crate::draw::{CENTER, FRAME, Measure, OUTLINE, Pt, Sheet, TEXT, layer_of, polar};
use crate::drive::{DriveNode, ModuleKind};
use crate::dxf_ir::{LinetypeClass, Seg2D};
use crate::standards::{BEARINGS, BearingSpec, din471_ring};

pub const END_VIEW_X: f64 = -900.0;
pub const PLAN_TO_ELEVATION: f64 = 4000.0;
const CLEARANCE: f64 = 10.0;

pub const CONVENTION: &str = "\
Every node gets its own sheet, sheets/sub_<node id>.dxf, drawn at 1:1 in millimetres with $INSUNITS = 4.

Names: b = gear face width, m = gear module, z = pinion teeth, d = shaft diameter, D and B = bearing outer \
diameter and width from the catalogue, key = key width x key length, d2 and s = ring groove floor and width \
(DIN 471), M = bolt size.

Side view, gear centre at (0, 0), shaft along X:
- gear: solid rectangle b wide and m(z + 2) high, centred on (0, 0)
- roots: two dashed lines at y = +-m(z - 2.5)/2 over the face width
- two bearings: solid rectangles B wide and D high, centred on x = +-(b/2 + 10 + B/2), y = 0
- ring groove: solid rectangle s wide and d2 high, starting 2 mm outside the right-hand bearing
- key: solid rectangle, key length x key width, centred on y = 0, starting 10 mm outside the ring groove
- shaft: solid rectangle d high, from 10 mm outside the left-hand bearing to 10 mm beyond the key
- axis: centre line on y = 0 from 10 mm before the shaft to 10 mm beyond it

End view, centre at (-900, 0):
- tip circle m(z + 2) and shaft circle d: solid; pitch circle mz: centre line
- four bolt holes, solid circles, at 45, 135, 225 and 315 degrees on a circle of radius D/2 + 2M
- planetary nodes also show the planets, solid circles of diameter m(zp + 2) at 0, 90, 180 and 270 degrees on \
a radius of m(zs + zp)/2, and the ring pitch circle m x zr as a centre line

Dimensions are DIMENSION entities whose points sit on the drawn lines, with no typed-over value: face width, \
tip diameter, shaft diameter with its fit, bearing outer diameter, bearing width, key length, key width, groove \
floor, bolt hole diameter.

Frame, notes and dimensions go on the layers FRAME, TEXT and DIMS. Every line on another layer counts as part of \
the machine.

ga.dxf holds every node at 1:1 in two views: the plan (x, y) and, 4000 mm above it, the elevation (x, z). In each \
view a node is a solid rectangle as long as its shaft and as high as the larger of its tip diameter and bearing \
outer diameter, placed so that the gear centre sits on the node's coordinates, with the shaft axis as a centre \
line and the text N<node id> inside the rectangle.
";

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub b: f64,
    pub tip_r: f64,
    pub root_r: f64,
    pub pitch_r: f64,
    pub d: f64,
    pub bearing: BearingSpec,
    pub groove_x: f64,
    pub groove_w: f64,
    pub groove_d: f64,
    pub key_x: f64,
    pub key_b: f64,
    pub key_l: f64,
    pub left: f64,
    pub right: f64,
    pub hole_r: f64,
    pub hole_at: f64,
}

impl Shape {
    pub fn of(n: &DriveNode) -> Option<Self> {
        let bearing = *BEARINGS.iter().find(|b| b.designation == n.bearing)?;
        let (m, z) = (n.gear_module_mm, f64::from(n.pinion_teeth));
        let sizes = [n.gear_face_width_mm, m, z, n.shaft_d_mm, n.key_b_mm, n.key_len_mm, n.ring_d2_mm, n.hole_mm];
        if sizes.iter().any(|v| !v.is_finite() || *v <= 0.0 || *v > 5000.0) {
            return None;
        }
        let out = n.gear_face_width_mm / 2.0 + CLEARANCE + bearing.width_mm;
        let groove_x = out + 2.0;
        let groove_w = din471_ring(n.shaft_d_mm).map_or(1.3, |g| g.m);
        let key_x = groove_x + groove_w + CLEARANCE;
        Some(Self {
            b: n.gear_face_width_mm,
            tip_r: m * (z + 2.0) / 2.0,
            root_r: m * (z - 2.5) / 2.0,
            pitch_r: m * z / 2.0,
            d: n.shaft_d_mm,
            bearing,
            groove_x,
            groove_w,
            groove_d: n.ring_d2_mm,
            key_x,
            key_b: n.key_b_mm,
            key_l: n.key_len_mm,
            left: -out - CLEARANCE,
            right: key_x + n.key_len_mm + CLEARANCE,
            hole_r: n.hole_mm / 2.0,
            hole_at: bearing.od_mm / 2.0 + 2.0 * f64::from(n.bolt_m),
        })
    }

    pub fn half_height(&self) -> f64 {
        self.tip_r.max(self.bearing.od_mm / 2.0)
    }
}

fn seg(a: Pt, b: Pt, class: LinetypeClass) -> Seg2D {
    Seg2D { a, b, layer: layer_of(class).to_string(), linetype: class, visible: true }
}

fn rect(name: &'static str, x: f64, y: f64, w: f64, h: f64) -> Feature {
    let p = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let segs = (0..4).map(|i| seg(p[i], p[(i + 1) % 4], LinetypeClass::Solid)).collect();
    Feature { name, class: LinetypeClass::Solid, segs }
}

fn circles(name: &'static str, class: LinetypeClass, list: &[(Pt, f64)]) -> Feature {
    let mut segs = Vec::new();
    for &(c, r) in list {
        let n = ((r.sqrt() * 24.0) as usize).clamp(48, 512);
        for i in 0..n {
            let at = |k: usize| polar(c, r, 360.0 * k as f64 / n as f64);
            segs.push(seg(at(i), at(i + 1), class));
        }
    }
    Feature { name, class, segs }
}

pub fn node_features(n: &DriveNode) -> Vec<Feature> {
    let Some(s) = Shape::of(n) else {
        return Vec::new();
    };
    let end = [END_VIEW_X, 0.0];
    let (bw, od) = (s.bearing.width_mm, s.bearing.od_mm);
    let line = |name, class, list: &[(Pt, Pt)]| Feature {
        name,
        class,
        segs: list.iter().map(|&(a, b)| seg(a, b, class)).collect(),
    };
    let half = s.b / 2.0;
    let mut out = vec![
        rect("gear", -half, -s.tip_r, s.b, 2.0 * s.tip_r),
        line(
            "roots",
            LinetypeClass::Dashed,
            &[([-half, s.root_r], [half, s.root_r]), ([-half, -s.root_r], [half, -s.root_r])],
        ),
        rect("left bearing", -half - CLEARANCE - bw, -od / 2.0, bw, od),
        rect("right bearing", half + CLEARANCE, -od / 2.0, bw, od),
        rect("shaft", s.left, -s.d / 2.0, s.right - s.left, s.d),
        rect("ring groove", s.groove_x, -s.groove_d / 2.0, s.groove_w, s.groove_d),
        rect("key", s.key_x, -s.key_b / 2.0, s.key_l, s.key_b),
        line("axis", LinetypeClass::DashDot, &[([s.left - 10.0, 0.0], [s.right + 10.0, 0.0])]),
        circles("tip circle", LinetypeClass::Solid, &[(end, s.tip_r)]),
        circles("pitch circle", LinetypeClass::DashDot, &[(end, s.pitch_r)]),
        circles("shaft circle", LinetypeClass::Solid, &[(end, s.d / 2.0)]),
        circles("bolt holes", LinetypeClass::Solid, &bolt_holes(&s)),
    ];
    if let Some(p) = n.planetary.as_ref().filter(|p| p.z_planet < 1000 && p.z_ring < 3000) {
        let m = n.gear_module_mm;
        let at = m * f64::from(p.z_sun + p.z_planet) / 2.0;
        let list: Vec<(Pt, f64)> =
            (0..4).map(|i| (polar(end, at, 90.0 * f64::from(i)), m * f64::from(p.z_planet + 2) / 2.0)).collect();
        out.push(circles("planets", LinetypeClass::Solid, &list));
        out.push(circles("ring", LinetypeClass::DashDot, &[(end, m * f64::from(p.z_ring) / 2.0)]));
    }
    out
}

fn bolt_holes(s: &Shape) -> Vec<(Pt, f64)> {
    (0..4).map(|i| (polar([END_VIEW_X, 0.0], s.hole_at, 45.0 + 90.0 * f64::from(i)), s.hole_r)).collect()
}

#[derive(Clone, Debug)]
pub struct WantedDim {
    pub name: &'static str,
    pub value: f64,
    pub on: Vec<&'static str>,
    pub fit: Option<String>,
    pub measure: Measure,
}

pub fn node_dims(n: &DriveNode) -> Vec<WantedDim> {
    let Some(s) = Shape::of(n) else {
        return Vec::new();
    };
    let (bw, od, half) = (s.bearing.width_mm, s.bearing.od_mm, s.b / 2.0);
    let bx = half + CLEARANCE;
    let across = |p1: Pt, p2: Pt, vertical: bool| Measure::Across { p1, p2, vertical };
    let up = |x: f64, h: f64| across([x, -h / 2.0], [x, h / 2.0], true);
    let wide = |x: f64, w: f64, y: f64| across([x, y], [x + w, y], false);
    let want =
        |name, value, on: &[&'static str], measure| WantedDim { name, value, on: on.to_vec(), fit: None, measure };
    let hole = bolt_holes(&s)[0].0;
    let mut out = vec![
        want("face width", s.b, &["gear"], wide(-half, s.b, s.tip_r)),
        want("tip diameter", 2.0 * s.tip_r, &["gear", "tip circle"], up(-half, 2.0 * s.tip_r)),
        want("shaft diameter", s.d, &["shaft", "shaft circle"], up(s.right, s.d)),
        want("bearing diameter", od, &["left bearing", "right bearing"], up(bx + bw, od)),
        want("bearing width", bw, &["left bearing", "right bearing"], wide(bx, bw, od / 2.0)),
        want("key length", s.key_l, &["key"], wide(s.key_x, s.key_l, s.key_b / 2.0)),
        want("key width", s.key_b, &["key"], up(s.key_x + s.key_l, s.key_b)),
        want("groove floor", s.groove_d, &["ring groove"], up(s.groove_x + s.groove_w, s.groove_d)),
        want("bolt hole", 2.0 * s.hole_r, &["bolt holes"], Measure::Diameter { c: hole, r: s.hole_r, angle: 45.0 }),
    ];
    out[2].fit = Some(n.shaft_fit.clone());
    out
}

fn emit(sheet: &mut Sheet, features: &[Feature]) {
    for f in features {
        for s in &f.segs {
            sheet.line(s.a, s.b, layer_of(f.class));
        }
    }
}

pub fn node_sheet(n: &DriveNode) -> Sheet {
    let mut sheet = Sheet { text_height: 5.0, ..Sheet::default() };
    let Some(s) = Shape::of(n) else {
        return sheet;
    };
    for f in node_features(n) {
        if f.name.contains("circle") || matches!(f.name, "bolt holes" | "planets" | "ring") {
            continue;
        }
        emit(&mut sheet, &[f]);
    }
    let end = [END_VIEW_X, 0.0];
    sheet.circle(end, s.tip_r, OUTLINE);
    sheet.circle(end, s.pitch_r, CENTER);
    sheet.circle(end, s.d / 2.0, OUTLINE);
    for (c, r) in bolt_holes(&s) {
        sheet.circle(c, r, OUTLINE);
    }
    if let Some(p) = &n.planetary {
        let m = n.gear_module_mm;
        for i in 0..4 {
            let at = polar(end, m * f64::from(p.z_sun + p.z_planet) / 2.0, 90.0 * f64::from(i));
            sheet.circle(at, m * f64::from(p.z_planet + 2) / 2.0, OUTLINE);
        }
        sheet.circle(end, m * f64::from(p.z_ring) / 2.0, CENTER);
    }
    let high = s.half_height();
    for (i, d) in node_dims(n).iter().enumerate() {
        let off = 20.0 + 12.0 * i as f64;
        let fit = d.fit.as_deref().unwrap_or("");
        let at = match d.measure {
            Measure::Across { p1, vertical: true, .. } => [s.right + off, p1[1] / 2.0],
            Measure::Across { p1, p2, .. } => [(p1[0] + p2[0]) / 2.0, high + off],
            _ => [END_VIEW_X + s.hole_at + 60.0, s.hole_at + 40.0],
        };
        let shown = format!("{}{fit}", crate::text::plain(d.value));
        sheet.dim(d.measure, &format!("<>{fit}"), &shown, at);
    }
    let label = format!("N{} {} {}", n.id, n.kind.short_code(), n.bearing);
    sheet.text([s.left, -high - 40.0], 10.0, &label, TEXT);
    sheet
}

#[derive(Clone, Debug)]
pub struct Footprint {
    pub node: usize,
    pub features: Vec<Feature>,
    pub boxes: [[f64; 4]; 2],
}

pub fn footprint(n: &DriveNode, at: [f64; 3]) -> Option<Footprint> {
    let s = Shape::of(n)?;
    let h = s.half_height();
    let mut features = Vec::new();
    let mut boxes = [[0.0; 4]; 2];
    for (k, y) in [at[1], at[2] + PLAN_TO_ELEVATION].into_iter().enumerate() {
        let x = at[0];
        let names = if k == 0 { ("plan", "plan axis") } else { ("elevation", "elevation axis") };
        features.push(rect(names.0, x + s.left, y - h, s.right - s.left, 2.0 * h));
        features.push(Feature {
            name: names.1,
            class: LinetypeClass::DashDot,
            segs: vec![seg([x + s.left, y], [x + s.right, y], LinetypeClass::DashDot)],
        });
        boxes[k] = [x + s.left, y - h, x + s.right, y + h];
    }
    Some(Footprint { node: n.id, features, boxes })
}

pub fn general_arrangement(nodes: &[DriveNode]) -> Sheet {
    let mut sheet = Sheet { text_height: 10.0, ..Sheet::default() };
    for n in nodes {
        if let Some(f) = footprint(n, n.coord_mm) {
            emit(&mut sheet, &f.features);
            for b in f.boxes {
                sheet.text([b[0] + 5.0, b[1] + 5.0], 10.0, &format!("N{}", n.id), TEXT);
            }
        }
    }
    let machines = nodes.iter().filter(|n| n.kind != ModuleKind::M5SkidBay).count();
    sheet.text([0.0, -200.0], 20.0, &format!("GENERAL ARRANGEMENT {machines} UNITS"), FRAME);
    sheet.line([0.0, -210.0], [500.0, -210.0], FRAME);
    sheet
}
