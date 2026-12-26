use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::draw::{Ent, Measure, Pt};
use crate::part::{Kind, PartPlan, Side};
use crate::part_grade::{pair_up, side_name};
use crate::part_sheet::{Drafted, draft, wording};
use crate::text::{first_number, normal, plain};
use crate::verdict::Verdict;

pub const REACH: f64 = 15.0;
const MAX_BYTES: usize = 1_000_000;
const MAX_FINDINGS: usize = 500;
const FITS: [(&str, &str); 9] = [
    ("H7", "H8"),
    ("H8", "H9"),
    ("H9", "H8"),
    ("F7", "H7"),
    ("k6", "m6"),
    ("m6", "k6"),
    ("js6", "k6"),
    ("p6", "s6"),
    ("s6", "p6"),
];
const MATERIALS: [&str; 6] = ["S235", "C45", "AlMg3", "42CrMo4", "EN-GJL-250", "16MnCr5"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Fault {
    WrongValue,
    MissingDim,
    WrongFit,
    WrongTitleField,
    MissingView,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub kind: Fault,
    pub x: f64,
    pub y: f64,
    pub should: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Planted {
    pub kind: Fault,
    pub spots: Vec<Pt>,
    pub area: [f64; 4],
    pub should: String,
}

#[derive(Clone, Debug)]
pub struct Review {
    pub sheet: String,
    pub faults: Vec<Planted>,
}

pub const RULES: &str = "\
sheet.dxf is a drawing that someone made for the request below. It holds a few mistakes. Find them.

Write findings.json: a list of {\"kind\", \"x\", \"y\", \"should\"}. x and y are millimetres on the sheet. kind and \
should are one of:

- wrong-value: a dimension shows the wrong number. Point at its text; should is the right number.
- missing-dim: a dimension the request needs is not there. Point at the edge or centre it should measure; should is \
its value.
- wrong-fit: a dimension shows the wrong fit. Point at its text; should is the right fit designation.
- wrong-title-field: part, material or scale is wrong in the title block. Point at the text; should is the right entry.
- missing-view: a view the request asks for is not there. Point at where first-angle projection puts it; should is \
its name, top or left. The dimensions that go with that view are part of this mistake, not further ones.

A finding counts when its kind and its should are right and its point is within 15 mm. The score is the share of \
mistakes found times the share of findings that are right, so a guess costs as much as a miss.
";

fn on(at: Pt, s: f64, p: Pt) -> Pt {
    [at[0] + s * p[0], at[1] + s * p[1]]
}

fn ends(m: &Measure) -> Vec<Pt> {
    match *m {
        Measure::Across { p1, p2, .. } => vec![p1, p2, [(p1[0] + p2[0]) / 2.0, (p1[1] + p2[1]) / 2.0]],
        Measure::Diameter { c, r, .. } | Measure::Radius { c, r, .. } => {
            let mut list: Vec<Pt> = (0..24).map(|k| crate::draw::polar(c, r, 15.0 * f64::from(k))).collect();
            list.push(c);
            list
        }
        Measure::Angle { v, p1, p2 } => vec![v, p1, p2],
    }
}

pub fn gen_review(plan: &PartPlan, seed: u64) -> Option<Review> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut d = draft(plan)?;
    let wanted = rng.gen_range(2..=4);
    let mut kinds = [Fault::WrongValue, Fault::MissingDim, Fault::WrongFit, Fault::WrongTitleField, Fault::MissingView];
    kinds.shuffle(&mut rng);
    let no_view = kinds[wanted..].contains(&Fault::MissingView);
    kinds.sort_by_key(|k| *k != Fault::MissingView);
    let mut used: Vec<String> = Vec::new();
    let mut faults = Vec::new();
    for kind in &kinds[usize::from(no_view)..] {
        if faults.len() < wanted {
            faults.extend(plant(*kind, plan, &mut d, &mut used, &mut rng));
        }
    }
    if faults.len() < 2 {
        return None;
    }
    faults.shuffle(&mut rng);
    for e in &mut d.sheet.ents {
        if let Ent::Dim(d) = e {
            d.text.clone_from(&d.shown);
        }
    }
    Some(Review { sheet: d.sheet.to_dxf(), faults })
}

fn dim_at(d: &Drafted, id: &str) -> Option<(usize, Pt)> {
    let at = d.dims.iter().find(|p| p.id == id)?.text_at;
    let i = d.sheet.ents.iter().position(|e| matches!(e, Ent::Dim(x) if x.text_at == at))?;
    Some((i, at))
}

fn point(kind: Fault, at: Pt, should: String) -> Planted {
    Planted { kind, spots: vec![at], area: [at[0], at[1], at[0], at[1]], should }
}

fn plant(
    kind: Fault,
    plan: &PartPlan,
    d: &mut Drafted,
    used: &mut Vec<String>,
    rng: &mut ChaCha8Rng,
) -> Option<Planted> {
    let alone = |id: &str| {
        plan.dims.iter().find(|w| w.id == id).is_some_and(|w| {
            plan.dims.iter().filter(|o| o.kind == w.kind && (o.value - w.value).abs() < 0.01).count() == 1
        })
    };
    let mut free: Vec<_> =
        plan.dims.iter().filter(|w| !used.contains(&w.id) && alone(&w.id) && dim_at(d, &w.id).is_some()).collect();
    free.shuffle(rng);
    match kind {
        Fault::WrongValue => {
            let want = free.into_iter().find(|w| w.kind != Kind::Angular)?;
            let (i, at) = dim_at(d, &want.id)?;
            let step = [1.0, 2.0, 5.0][rng.gen_range(0..3)];
            let wrong =
                if rng.gen_bool(0.5) && want.value > 2.0 * step { want.value - step } else { want.value + step };
            let (text, _) = wording(want);
            if let Ent::Dim(x) = &mut d.sheet.ents[i] {
                x.shown = text.replace("<>", &plain(wrong));
            }
            used.push(want.id.clone());
            Some(point(kind, at, plain(want.value)))
        }
        Fault::MissingDim => {
            let want = free.into_iter().find(|w| w.fit.is_none() && !plan.finish.iter().any(|f| f.0 == w.id))?;
            let (i, at) = dim_at(d, &want.id)?;
            let Ent::Dim(gone) = d.sheet.ents.remove(i) else { return None };
            used.push(want.id.clone());
            let mut spots = ends(&gone.measure);
            spots.push(at);
            Some(Planted { kind, spots, area: [at[0], at[1], at[0], at[1]], should: plain(want.value) })
        }
        Fault::WrongFit => {
            let (want, other) = free
                .into_iter()
                .filter(|w| !w.deviations)
                .find_map(|w| FITS.iter().find(|f| Some(f.0) == w.fit.as_deref()).map(|f| (w, f.1)))?;
            let (i, at) = dim_at(d, &want.id)?;
            let right = want.fit.clone()?;
            if let Ent::Dim(x) = &mut d.sheet.ents[i] {
                x.shown = x.shown.replace(&right, other);
            }
            used.push(want.id.clone());
            Some(point(kind, at, right))
        }
        Fault::WrongTitleField => {
            let (name, right) = plan.title()[rng.gen_range(0..3)];
            let wrong = match name {
                "part" => ["Spacer", "Guide plate", "Clamp", "Housing"][rng.gen_range(0..4)],
                "material" => MATERIALS.into_iter().filter(|m| *m != right).nth(rng.gen_range(0..4))?,
                _ => ["1:1", "2:1", "1:2"].into_iter().filter(|m| *m != right).nth(rng.gen_range(0..2))?,
            };
            let head = format!("{}:", name.to_uppercase());
            d.sheet.ents.iter_mut().find_map(|e| match e {
                Ent::Text { at, text, .. } if text.starts_with(&head) => {
                    *text = format!("{head} {wrong}");
                    Some(Planted {
                        kind,
                        spots: vec![*at],
                        area: [at[0], at[1], at[0] + 40.0, at[1] + 3.5],
                        should: right.to_string(),
                    })
                }
                _ => None,
            })
        }
        Fault::MissingView => {
            let views: Vec<Side> = plan.views.iter().map(|v| v.side).filter(|s| *s != Side::Front).collect();
            let side = *views.choose(rng)?;
            let view = plan.view(side)?;
            let at = d.views.iter().find(|v| v.0 == side)?.1;
            let (lo, hi) = (at, on(at, plan.scale, [view.w, view.h]));
            let mut whole = vec![lo, hi];
            for c in view.outline.iter().chain(&view.hidden).chain(&view.center) {
                whole.extend(c.points(plan.scale).into_iter().map(|p| on(at, plan.scale, p)));
            }
            let area = whole.iter().fold([lo[0], lo[1], hi[0], hi[1]], |a, p| {
                [a[0].min(p[0]), a[1].min(p[1]), a[2].max(p[0]), a[3].max(p[1])]
            });
            let inside = |p: &Pt| {
                p[0] >= area[0] - 0.01 && p[1] >= area[1] - 0.01 && p[0] <= area[2] + 0.01 && p[1] <= area[3] + 0.01
            };
            let ids: Vec<String> = plan.dims.iter().filter(|w| w.side == side).map(|w| w.id.clone()).collect();
            let texts: Vec<Pt> = d.dims.iter().filter(|p| ids.contains(&p.id)).map(|p| p.text_at).collect();
            let marks = plan.finish.iter().filter(|f| ids.contains(&f.0)).count();
            d.sheet.ents.retain(|e| match e {
                Ent::Line { a, b, .. } => !(inside(a) && inside(b)),
                Ent::Circle { c, .. } | Ent::Arc { c, .. } => !inside(c),
                Ent::Dim(x) => !texts.contains(&x.text_at),
                _ => true,
            });
            for t in texts.iter().take(if marks > 0 { texts.len() } else { 0 }) {
                d.sheet.ents.retain(|e| match e {
                    Ent::Text { at, text, .. } if text.starts_with("Ra") => (at[0] - t[0]).hypot(at[1] - t[1]) > 32.0,
                    _ => true,
                });
            }
            used.extend(ids);
            Some(Planted {
                kind,
                spots: Vec::new(),
                area: [lo[0], lo[1], hi[0], hi[1]],
                should: side_name(side).to_string(),
            })
        }
    }
}

fn close(f: &Finding, p: &Planted) -> bool {
    let a = p.area;
    let gap = [(a[0] - f.x).max(f.x - a[2]).max(0.0), (a[1] - f.y).max(f.y - a[3]).max(0.0)];
    gap[0].hypot(gap[1]) <= REACH || p.spots.iter().any(|s| (s[0] - f.x).hypot(s[1] - f.y) <= REACH)
}

fn says(f: &Finding, p: &Planted) -> bool {
    let said = match &f.should {
        serde_json::Value::String(s) => normal(s),
        serde_json::Value::Number(n) => n.to_string(),
        _ => return false,
    };
    if matches!(p.kind, Fault::WrongValue | Fault::MissingDim) {
        return first_number(&said).zip(p.should.parse::<f64>().ok()).is_some_and(|(a, b)| (a - b).abs() <= 0.011);
    }
    let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let same = words(&said);
    let right = words(&normal(&p.should));
    if p.kind == Fault::WrongFit { same == right } else { same.eq_ignore_ascii_case(&right) }
}

pub fn grade_review(findings: &[u8], faults: &[Planted]) -> Verdict {
    if findings.len() > MAX_BYTES {
        return Verdict::zero("findings.json is over 1 MB");
    }
    let list: Vec<Finding> = match serde_json::from_slice(findings) {
        Ok(list) => list,
        Err(e) => return Verdict::zero(format!("findings.json is not a list of findings: {e}")),
    };
    if list.is_empty() || list.len() > MAX_FINDINGS || faults.is_empty() {
        return Verdict::zero(format!("{} findings", list.len()));
    }
    if !list.iter().all(|f| f.x.is_finite() && f.y.is_finite()) {
        return Verdict::zero("a finding has no real point");
    }
    let near: Vec<Vec<usize>> = faults
        .iter()
        .map(|p| {
            (0..list.len()).filter(|&i| list[i].kind == p.kind && close(&list[i], p) && says(&list[i], p)).collect()
        })
        .collect();
    let hits = pair_up(&near).len() as f64;
    let (recall, precision) = (hits / faults.len() as f64, hits / list.len() as f64);
    let notes = if recall < 1.0 || precision < 1.0 {
        vec![format!("{hits} of {} mistakes found with {} findings", faults.len(), list.len())]
    } else {
        Vec::new()
    };
    Verdict::new(recall * precision, notes)
}

pub fn answer(faults: &[Planted]) -> Vec<Finding> {
    faults
        .iter()
        .map(|p| {
            let at = p.spots.first().copied().unwrap_or([(p.area[0] + p.area[2]) / 2.0, (p.area[1] + p.area[3]) / 2.0]);
            Finding { kind: p.kind, x: at[0], y: at[1], should: p.should.clone().into() }
        })
        .collect()
}
