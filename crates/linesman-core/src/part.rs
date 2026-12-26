use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::draw::{Measure, Pt, polar};
use crate::dxf_ir::{LinetypeClass, Seg2D};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Front,
    Top,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Linear,
    Diameter,
    Radius,
    Angular,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Line(Pt, Pt),
    Arc { c: Pt, r: f64, from: f64, to: f64 },
}

impl Curve {
    pub fn circle(c: Pt, r: f64) -> Self {
        Self::Arc { c, r, from: 0.0, to: 360.0 }
    }

    pub fn points(&self, scale: f64) -> Vec<Pt> {
        match *self {
            Self::Line(a, b) => vec![a, b],
            Self::Arc { c, r, from, to } => {
                let bend = 2.0 * (1.0 - (0.005 / (r * scale)).min(0.5)).acos();
                let n = (((to - from).to_radians() / bend).ceil() as usize).clamp(8, 1000);
                (0..=n).map(|i| polar(c, r, from + (to - from) * i as f64 / n as f64)).collect()
            }
        }
    }

    pub fn segs(&self, scale: f64, at: Pt, class: LinetypeClass) -> Vec<Seg2D> {
        let place = |p: Pt| [at[0] + scale * p[0], at[1] + scale * p[1]];
        self.points(scale)
            .windows(2)
            .map(|w| Seg2D { a: place(w[0]), b: place(w[1]), layer: String::new(), linetype: class, visible: true })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct ViewPlan {
    pub side: Side,
    pub w: f64,
    pub h: f64,
    pub outline: Vec<Curve>,
    pub hidden: Vec<Curve>,
    pub center: Vec<Curve>,
    pub extra: Vec<Curve>,
    pub hatch: Vec<Vec<Pt>>,
}

impl ViewPlan {
    pub fn new(side: Side, w: f64, h: f64) -> Self {
        Self {
            side,
            w,
            h,
            outline: Vec::new(),
            hidden: Vec::new(),
            center: Vec::new(),
            extra: Vec::new(),
            hatch: Vec::new(),
        }
    }

    pub fn hatch_area(&self) -> f64 {
        let area = |l: &Vec<Pt>| {
            let n = l.len();
            (0..n).map(|i| l[i][0] * l[(i + 1) % n][1] - l[(i + 1) % n][0] * l[i][1]).sum::<f64>().abs() / 2.0
        };
        self.hatch.iter().enumerate().map(|(i, l)| if i == 0 { area(l) } else { -area(l) }).sum()
    }
}

#[derive(Clone, Debug)]
pub struct DimPlan {
    pub id: String,
    pub kind: Kind,
    pub value: f64,
    pub alt: Vec<f64>,
    pub side: Side,
    pub fit: Option<String>,
    pub deviations: bool,
    pub times: usize,
    pub measure: Measure,
    pub also: Vec<Measure>,
}

#[derive(Clone, Debug)]
pub struct PartPlan {
    pub family: &'static str,
    pub part: String,
    pub material: String,
    pub scale: f64,
    pub views: Vec<ViewPlan>,
    pub dims: Vec<DimPlan>,
    pub finish: Vec<(String, f64)>,
    pub request: String,
}

impl PartPlan {
    pub fn view(&self, side: Side) -> Option<&ViewPlan> {
        self.views.iter().find(|v| v.side == side)
    }

    pub fn scale_name(&self) -> &'static str {
        scale_name(self.scale)
    }

    pub fn title(&self) -> [(&'static str, &str); 3] {
        [("part", &self.part), ("material", &self.material), ("scale", self.scale_name())]
    }
}

pub fn scale_name(scale: f64) -> &'static str {
    match scale {
        s if s > 1.5 => "2:1",
        s if s < 0.75 => "1:2",
        _ => "1:1",
    }
}

pub const AREA: [f64; 4] = [30.0, 60.0, 400.0, 277.0];
pub const PAD: f64 = 30.0;
pub const GAP: f64 = 40.0;

pub fn arrange(views: &[(Side, f64, f64)], scale: f64) -> Option<Vec<Pt>> {
    let size = |side: Side| views.iter().find(|v| v.0 == side).map(|v| (v.1 * scale, v.2 * scale));
    let (fw, fh) = size(Side::Front)?;
    let (tw, th) = size(Side::Top).unwrap_or((0.0, 0.0));
    let (lw, lh) = size(Side::Left).unwrap_or((0.0, 0.0));
    let at = |side: Side| match side {
        Side::Front => [0.0, 0.0],
        Side::Top => [(fw - tw) / 2.0, -GAP - th],
        Side::Left => [fw + GAP, (fh - lh) / 2.0],
    };
    let has = |side: Side| views.iter().any(|v| v.0 == side);
    let right = if has(Side::Left) { fw + GAP + lw } else { fw };
    let low = if has(Side::Top) { -GAP - th } else { 0.0 };
    let (low, high) = (low.min((fh - lh) / 2.0), fh.max((fh + lh) / 2.0));
    let spare = [AREA[2] - AREA[0] - 2.0 * PAD - right, AREA[3] - AREA[1] - 2.0 * PAD - (high - low)];
    if spare[0] < 0.0 || spare[1] < 0.0 {
        return None;
    }
    let origin = [AREA[0] + PAD + spare[0] / 2.0, AREA[1] + PAD + spare[1] / 2.0 - low];
    Some(views.iter().map(|v| at(v.0)).map(|p| [origin[0] + p[0], origin[1] + p[1]]).collect())
}

pub fn scale_for(views: &[(Side, f64, f64)]) -> f64 {
    let largest = views.iter().fold(0.0_f64, |m, v| m.max(v.1).max(v.2));
    if largest < 40.0 {
        2.0
    } else if arrange(views, 1.0).is_some() {
        1.0
    } else {
        0.5
    }
}

#[derive(Debug)]
pub struct Inputs<'a>(pub &'a Value);

impl Inputs<'_> {
    pub fn num(&self, name: &str) -> f64 {
        self.0[name].as_f64().unwrap_or(0.0)
    }

    pub fn word(&self, name: &str) -> String {
        self.0[name].as_str().unwrap_or("").to_string()
    }

    pub fn yes(&self, name: &str) -> bool {
        self.0[name].as_bool().unwrap_or(false)
    }

    pub fn calc(&self) -> bool {
        self.yes("calc")
    }

    pub fn finish(&self) -> Vec<(String, f64)> {
        let mut out: Vec<(String, f64)> = self.0["roughness"]
            .as_object()
            .map(|m| m.iter().filter_map(|(k, v)| v.as_f64().map(|v| (k.clone(), v))).collect())
            .unwrap_or_default();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }
}
