use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::draw::{Ent, Pt};
use crate::dxf_ir::pt_to_seg_dist;
use crate::part::{Kind, PartPlan, Side};
use crate::part_grade::{pair_up, side_name};
use crate::part_sheet::{Drafted, draft, wording};
use crate::places::{Place, places};
use crate::text::{first_number, normal, plain};
use crate::verdict::Verdict;

pub const REACH: f64 = 15.0;
const MAX_BYTES: usize = 1_000_000;
const MAX_FINDINGS: usize = 500;
const EASY: f64 = 0.25;
const VIEW_ODDS: f64 = 0.5;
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

impl Fault {
    fn weight(self) -> f64 {
        if matches!(self, Self::MissingView | Self::WrongTitleField) { EASY } else { 1.0 }
    }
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
    pub spots: Vec<Place>,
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
- missing-dim: a dimension the request needs is not there. Point at an edge or centre it should measure, in any \
view that shows it; where equal holes or edges share the dimension, any of them will do. should is its value.
- wrong-fit: a dimension shows the wrong fit. Point at its text; should is the right fit designation.
- wrong-title-field: part, material or scale is wrong in the title block. Point at the text; should is the right entry.
- missing-view: a view the request asks for is not there. Point at where first-angle projection puts it; should is \
its name, top or left. The dimensions that go with that view are part of this mistake, not further ones.

A finding counts when its kind and its should are right and its point is within 15 mm. The score is the share of \
mistakes found times the share of findings that are right, so a guess costs as much as a miss. A missing view and a \
wrong title field are easy to guess, so each counts a quarter of any other mistake in the first share.
";

fn on(at: Pt, s: f64, p: Pt) -> Pt {
    [at[0] + s * p[0], at[1] + s * p[1]]
}

pub fn gen_review(plan: &PartPlan, seed: u64) -> Option<Review> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut d = draft(plan)?;
    let wanted = rng.gen_range(2..=4);
    let mut kinds = [Fault::WrongValue, Fault::MissingDim, Fault::WrongFit, Fault::WrongTitleField, Fault::MissingView];
    kinds.shuffle(&mut rng);
    let no_view = kinds[wanted..].contains(&Fault::MissingView) || rng.gen_bool(VIEW_ODDS);
    kinds.sort_by_key(|k| *k != Fault::MissingView);
    let mut used: Vec<String> = Vec::new();
    let mut faults = Vec::new();
    for kind in &kinds[usize::from(no_view)..] {
        if faults.len() < wanted || !faults.iter().any(|f: &Planted| f.kind.weight() > EASY) {
            faults.extend(plant(*kind, plan, &mut d, &mut used, &mut rng));
        }
    }
    if faults.len() < 2 || !faults.iter().any(|f| f.kind.weight() > EASY) {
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
    Planted { kind, spots: Vec::new(), area: [at[0], at[1], at[0], at[1]], should }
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
            d.sheet.ents.remove(i);
            used.push(want.id.clone());
            let spots = places(plan, &d.views, want);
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
                        spots: Vec::new(),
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
            d.views.retain(|v| v.0 != side);
            Some(Planted {
                kind,
                spots: Vec::new(),
                area: [lo[0], lo[1], hi[0], hi[1]],
                should: side_name(side).to_string(),
            })
        }
    }
}

fn fits(f: &Finding, p: &Planted) -> bool {
    let number = |v: f64| told(f).and_then(|t| first_number(&t)).is_some_and(|t| (t - v).abs() <= 0.011);
    let near = |s: &Place| pt_to_seg_dist([f.x, f.y], s.a, s.b) <= REACH;
    f.kind == p.kind && (close(f, p) && says(f, p) || p.spots.iter().any(|s| number(s.value) && near(s)))
}

fn close(f: &Finding, p: &Planted) -> bool {
    let a = p.area;
    let gap = [(a[0] - f.x).max(f.x - a[2]).max(0.0), (a[1] - f.y).max(f.y - a[3]).max(0.0)];
    gap[0].hypot(gap[1]) <= REACH
}

fn told(f: &Finding) -> Option<String> {
    match &f.should {
        serde_json::Value::String(s) => Some(normal(s)),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn says(f: &Finding, p: &Planted) -> bool {
    let Some(said) = told(f) else { return false };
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
        return Verdict::zero("findings.json holds a finding whose x or y is no number");
    }
    let near: Vec<Vec<usize>> =
        faults.iter().map(|p| (0..list.len()).filter(|&i| fits(&list[i], p)).collect()).collect();
    let owner = pair_up(&near);
    let hits = owner.len() as f64;
    let all: f64 = faults.iter().map(|p| p.kind.weight()).sum();
    let found: f64 = owner.values().fold(0.0, |sum, &i| sum + faults[i].kind.weight());
    let (recall, precision) = (found / all, hits / list.len() as f64);
    let notes = if recall < 1.0 || precision < 1.0 {
        let missed = faults.iter().enumerate().filter(|(i, _)| !owner.values().any(|o| o == i)).map(|(_, p)| {
            let at = middle(p);
            format!("not found: {} at ({:.1}, {:.1}), should be {}", kind_name(p.kind), at[0], at[1], p.should)
        });
        let wrong = list.iter().enumerate().filter(|(i, _)| !owner.contains_key(i)).take(5).map(|(i, f)| {
            format!("finding {} ({} at ({:.1}, {:.1})) matches no mistake", i + 1, kind_name(f.kind), f.x, f.y)
        });
        let head = format!("{hits} of {} mistakes found with {} findings", faults.len(), list.len());
        std::iter::once(head).chain(missed).chain(wrong).collect()
    } else {
        Vec::new()
    };
    Verdict::new(recall * precision, notes)
}

fn middle(p: &Planted) -> Pt {
    [(p.area[0] + p.area[2]) / 2.0, (p.area[1] + p.area[3]) / 2.0]
}

fn kind_name(kind: Fault) -> &'static str {
    match kind {
        Fault::WrongValue => "wrong-value",
        Fault::MissingDim => "missing-dim",
        Fault::WrongFit => "wrong-fit",
        Fault::WrongTitleField => "wrong-title-field",
        Fault::MissingView => "missing-view",
    }
}

pub fn answer(faults: &[Planted]) -> Vec<Finding> {
    faults
        .iter()
        .map(|p| {
            let at = p.spots.first().map_or_else(|| middle(p), |s| s.a);
            Finding { kind: p.kind, x: at[0], y: at[1], should: p.should.clone().into() }
        })
        .collect()
}
