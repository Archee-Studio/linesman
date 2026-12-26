use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::compare::{Lines, length, samples, share_near};
use crate::dxf_ir::{DimFact, LinetypeClass, Seg2D, SheetIR, TextFact, point_in_polygon};
use crate::iso286;
use crate::part::{Curve, DimPlan, Kind, PartPlan, Side, ViewPlan};
use crate::part_sheet::{FRAME_BOX, TITLE_BOX, hit, seg_hits, within};
use crate::text::{first_number, normal, plain};
use crate::verdict::Verdict;

type Pt = [f64; 2];
type Area = [f64; 4];

const TOL: f64 = 0.05;
const LINEAR: f64 = 0.01;
const ANGULAR: f64 = 0.1;
const ATTACH: f64 = 0.2;
const HATCH: f64 = 0.02;
const DEVIATION: f64 = 0.001;
const MIN_TEXT: f64 = 2.5;
const MIN_CIRCLE: f64 = 3.0;
const CENTRE_GAP: f64 = 0.5;
const SHRINK: f64 = 0.9;
const NEAR: f64 = 30.0;
const ALIGN: f64 = 0.5;
const LEAST: f64 = 0.4;
const MAX_REDRAW: f64 = 20.0;
const MAX_DIMS: usize = 400;
const MAX_TEXTS: usize = 2_000;
const WEIGHTS: [(&str, f64); 6] =
    [("views", 0.2), ("dims", 0.4), ("fits", 0.1), ("titleblock", 0.1), ("drafting", 0.1), ("finish", 0.1)];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub score: f64,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Marks {
    pub verdict: Verdict,
    pub checks: Vec<Check>,
}

fn check(id: &str, score: f64, notes: Vec<String>) -> Check {
    Check { id: id.into(), score: score.clamp(0.0, 1.0), notes }
}

struct Spot<'a> {
    view: &'a ViewPlan,
    at: Pt,
    area: Area,
    got: f64,
}

fn curves(view: &ViewPlan) -> impl Iterator<Item = (&Curve, LinetypeClass)> {
    view.outline.iter().map(|c| (c, LinetypeClass::Solid)).chain(view.hidden.iter().map(|c| (c, LinetypeClass::Dashed)))
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

struct Reader<'a> {
    sheet: &'a SheetIR,
    plan: &'a PartPlan,
    segs: Vec<Seg2D>,
    lines: HashMap<LinetypeClass, Lines>,
}

fn edges(b: Area) -> [(Pt, Pt); 4] {
    let p = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    [(p[0], p[1]), (p[1], p[2]), (p[2], p[3]), (p[3], p[0])]
}

fn seg(a: Pt, b: Pt, linetype: LinetypeClass) -> Seg2D {
    Seg2D { a, b, layer: String::new(), linetype, visible: true }
}

fn box_drawn(lines: &Lines, area: Area) -> bool {
    edges(area).iter().all(|(a, b)| {
        let side = [seg(*a, *b, LinetypeClass::Solid)];
        share_near(&samples(side.iter(), 1.0), lines, TOL) >= 0.98
    })
}

impl<'a> Reader<'a> {
    fn new(sheet: &'a SheetIR, plan: &'a PartPlan) -> Self {
        let [title, frame] = [TITLE_BOX, FRAME_BOX].map(edges);
        let border = |s: &Seg2D| {
            title
                .iter()
                .chain(&frame)
                .any(|(a, b)| [s.a, s.b].iter().all(|p| crate::dxf_ir::pt_to_seg_dist(*p, *a, *b) <= TOL))
        };
        let in_title = |s: &Seg2D| {
            let area = [s.a[0].min(s.b[0]), s.a[1].min(s.b[1]), s.a[0].max(s.b[0]), s.a[1].max(s.b[1])];
            within(area, TITLE_BOX, TOL)
        };
        let segs: Vec<Seg2D> = sheet.segs.iter().filter(|s| s.visible && !border(s) && !in_title(s)).cloned().collect();
        let lines = [LinetypeClass::Solid, LinetypeClass::Dashed, LinetypeClass::DashDot]
            .map(|c| (c, Lines::new(segs.iter().filter(|s| s.linetype == c))))
            .into_iter()
            .collect();
        Self { sheet, plan, segs, lines }
    }

    fn cover(&self, view: &ViewPlan, at: Pt) -> (f64, f64) {
        let s = self.plan.scale;
        let mut shares = Vec::new();
        let mut long = [0.0, 0.0];
        for (c, class) in curves(view) {
            let want = c.segs(s, at, class);
            let size = length(want.iter());
            let step = (size / 200.0).clamp(TOL, 1.0);
            let got = share_near(&samples(want.iter(), step), &self.lines[&class], TOL);
            let got = if got >= 0.98 {
                1.0
            } else if got >= 0.8 {
                got
            } else {
                0.0
            };
            shares.push(got);
            long[0] += got * size;
            long[1] += size;
        }
        let (count, long) = (mean(&shares), if long[1] > 0.0 { long[0] / long[1] } else { 0.0 });
        (count.min(long), count.max(long))
    }

    fn clean(&self, view: &ViewPlan, at: Pt, area: Area) -> f64 {
        let s = self.plan.scale;
        let place = |list: &[Curve], class| list.iter().flat_map(|c| c.segs(s, at, class)).collect::<Vec<_>>();
        let solid = place(&view.outline, LinetypeClass::Solid);
        let hidden = place(&view.hidden, LinetypeClass::Dashed);
        let extra = place(&view.extra, LinetypeClass::Solid);
        let center = place(&view.center, LinetypeClass::DashDot);
        let any = Lines::new(solid.iter().chain(&hidden).chain(&extra).chain(&center));
        let own = [
            (LinetypeClass::Solid, Lines::new(solid.iter().chain(&extra))),
            (LinetypeClass::Dashed, Lines::new(hidden.iter().chain(&extra))),
        ];
        let grown = [area[0] - 0.5, area[1] - 0.5, area[2] + 0.5, area[3] + 0.5];
        let (mut on, mut all) = (0.0, 0.0);
        for (class, lines) in own {
            let mine = self.segs.iter().filter(|s| s.linetype == class && seg_hits(s.a, s.b, grown));
            for p in samples(mine, 0.5) {
                if p[0] < grown[0] || p[0] > grown[2] || p[1] < grown[1] || p[1] > grown[3] {
                    continue;
                }
                all += 1.0;
                on += if lines.near(p, TOL) {
                    1.0
                } else if any.near(p, TOL) {
                    0.5
                } else {
                    0.0
                };
            }
        }
        if all <= 0.0 {
            0.0
        } else if on / all >= 0.99 {
            1.0
        } else {
            on / all
        }
    }

    fn find(&self) -> Vec<Spot<'a>> {
        let s = self.plan.scale;
        let mut ends: HashMap<(i64, i64), Pt> = HashMap::new();
        for g in self.segs.iter().filter(|g| g.length() > 0.4) {
            for p in [g.a, g.b] {
                ends.entry(((p[0] * 50.0).round() as i64, (p[1] * 50.0).round() as i64)).or_insert(p);
            }
        }
        let mut found = Vec::new();
        for view in &self.plan.views {
            let mut votes: HashMap<(i64, i64), (u32, Pt)> = HashMap::new();
            let mut vote = |from: Pt, to: Pt| {
                let d = [to[0] - s * from[0], to[1] - s * from[1]];
                let area = [d[0], d[1], d[0] + s * view.w, d[1] + s * view.h];
                if within(area, FRAME_BOX, 0.5) {
                    let v = votes.entry(((d[0] * 20.0).round() as i64, (d[1] * 20.0).round() as i64)).or_insert((0, d));
                    v.0 += 1;
                }
            };
            let mut lines: Vec<(Pt, Pt)> = Vec::new();
            for c in view.outline.iter().chain(&view.center) {
                match *c {
                    Curve::Line(a, b) => lines.push((a, b)),
                    Curve::Arc { c, r, .. } => {
                        for q in self.sheet.rounds.iter().filter(|q| (q.r - r * s).abs() <= TOL).take(5_000) {
                            vote(c, q.c);
                        }
                    }
                }
            }
            lines.sort_by(|a, b| {
                let long = |l: &(Pt, Pt)| (l.0[0] - l.1[0]).hypot(l.0[1] - l.1[1]);
                long(b).total_cmp(&long(a))
            });
            for from in lines.iter().take(10).flat_map(|l| [l.0, l.1]) {
                for to in ends.values().take(60_000) {
                    vote(from, *to);
                }
            }
            let mut best: Vec<(u32, Pt)> = votes.into_values().collect();
            best.sort_by(|a, b| b.0.cmp(&a.0).then(a.1[0].total_cmp(&b.1[0])).then(a.1[1].total_cmp(&b.1[1])));
            let mut top: Option<(f64, f64, Pt)> = None;
            for (_, at) in best.into_iter().take(12) {
                let (got, seen) = self.cover(view, at);
                if top.is_none_or(|t| got + seen > t.0 + t.1 + 1e-9) {
                    top = Some((got, seen, at));
                }
            }
            if let Some((got, _, at)) = top.filter(|t| t.1 >= LEAST) {
                let area = [at[0], at[1], at[0] + s * view.w, at[1] + s * view.h];
                found.push(Spot { view, at, area, got });
            }
        }
        found
    }

    fn outline(&self, spots: &[Spot<'_>]) -> Check {
        let mut notes = Vec::new();
        let drawn = length(self.segs.iter());
        let wanted: f64 = self
            .plan
            .views
            .iter()
            .flat_map(|v| curves(v).map(|c| length(c.0.segs(self.plan.scale, [0.0; 2], c.1).iter())))
            .sum();
        if drawn > MAX_REDRAW * wanted {
            return check("views.outline", 0.0, vec!["far more lines than the part has".into()]);
        }
        let mut scores = Vec::new();
        for v in &self.plan.views {
            let score =
                spots.iter().find(|s| s.view.side == v.side).map_or(0.0, |s| s.got * self.clean(v, s.at, s.area));
            if score < 1.0 {
                notes.push(format!("the {} view matches the part to {:.0} percent", side_name(v.side), 100.0 * score));
            }
            scores.push(score);
        }
        let score = mean(&scores);
        check("views.outline", if score < 0.5 { 0.0 } else { score }, notes)
    }

    fn views(&self, spots: &[Spot<'_>]) -> Vec<Check> {
        let count = self.plan.views.len() as f64;
        let missing: Vec<String> = self
            .plan
            .views
            .iter()
            .filter(|v| !spots.iter().any(|s| s.view.side == v.side))
            .map(|v| format!("no {} view", side_name(v.side)))
            .collect();
        let mut out = vec![check("views.present", 1.0 - missing.len() as f64 / count, missing)];
        let sections: Vec<&ViewPlan> = self.plan.views.iter().filter(|v| !v.hatch.is_empty()).collect();
        if !sections.is_empty() {
            let mut notes = Vec::new();
            let mut score = 0.0;
            for v in &sections {
                match spots.iter().find(|s| s.view.side == v.side) {
                    Some(s) if self.hatched(s) => score += 0.5 / sections.len() as f64,
                    _ => notes.push(format!("the {} view is not hatched as cut", side_name(v.side))),
                }
            }
            let label = |t: &TextFact| {
                let t: String = t.text.chars().filter(|c| !c.is_whitespace()).collect();
                t.contains("A-A") || t.contains("A\u{2013}A")
            };
            if self.sheet.texts.iter().any(label) {
                score += 0.5
            } else {
                notes.push("no A-A label".into())
            }
            out.push(check("views.section", score, notes));
        }
        let front = spots.iter().find(|s| s.view.side == Side::Front);
        let (mut aligned, mut placed) = (Vec::new(), Vec::new());
        for v in self.plan.views.iter().filter(|v| v.side != Side::Front) {
            let pair = front.zip(spots.iter().find(|s| s.view.side == v.side));
            let mid = |a: Area, i: usize| (a[i] + a[i + 2]) / 2.0;
            let (a, p) = pair.map_or((false, false), |(f, s)| match v.side {
                Side::Top => ((mid(f.area, 0) - mid(s.area, 0)).abs() <= ALIGN, s.area[3] <= f.area[1] + ALIGN),
                _ => ((mid(f.area, 1) - mid(s.area, 1)).abs() <= ALIGN, s.area[0] >= f.area[2] - ALIGN),
            });
            aligned.push((v.side, a));
            placed.push((v.side, p));
        }
        let turn = |id: &str, list: &[(Side, bool)], what: &str| {
            let bad: Vec<String> =
                list.iter().filter(|l| !l.1).map(|l| format!("the {} view {what}", side_name(l.0))).collect();
            check(id, 1.0 - bad.len() as f64 / list.len().max(1) as f64, bad)
        };
        out.push(turn("views.aligned", &aligned, "does not line up with the front view"));
        out.push(turn("views.first_angle", &placed, "is not where first-angle projection puts it"));
        out
    }

    fn hatched(&self, spot: &Spot<'_>) -> bool {
        let s = self.plan.scale;
        let loops: Vec<&Vec<Pt>> = self
            .sheet
            .hatches
            .iter()
            .filter(|h| h.loops.iter().flatten().all(|p| within([p[0], p[1], p[0], p[1]], spot.area, ALIGN)))
            .flat_map(|h| &h.loops)
            .take(500)
            .collect();
        if loops.is_empty() {
            return false;
        }
        let n = 160;
        let (mut off, mut cut) = (0.0, 0.0);
        for i in 0..n {
            for j in 0..n {
                let q = [(i as f64 + 0.5) / f64::from(n) * spot.view.w, (j as f64 + 0.5) / f64::from(n) * spot.view.h];
                let want = spot.view.hatch.iter().filter(|l| point_in_polygon(q, l)).count() % 2 == 1;
                let p = [spot.at[0] + s * q[0], spot.at[1] + s * q[1]];
                let got = loops.iter().filter(|l| point_in_polygon(p, l)).count() % 2 == 1;
                cut += f64::from(u8::from(want));
                off += f64::from(u8::from(want != got));
            }
        }
        cut > 0.0 && off / cut <= HATCH
    }

    fn dims(&self, spots: &[Spot<'_>]) -> (Vec<Check>, Check, Vec<usize>) {
        let s = self.plan.scale;
        let homes: Vec<(Area, Lines)> = spots
            .iter()
            .map(|p| {
                let v = p.view;
                let all = v.outline.iter().chain(&v.hidden).chain(&v.extra).chain(&v.center);
                let segs: Vec<Seg2D> = all.flat_map(|c| c.segs(s, p.at, LinetypeClass::Solid)).collect();
                (p.area, Lines::new(segs.iter()))
            })
            .collect();
        let centres: Vec<Pt> = spots
            .iter()
            .flat_map(|p| {
                p.view.outline.iter().filter_map(|c| match *c {
                    Curve::Arc { c, .. } => Some([p.at[0] + s * c[0], p.at[1] + s * c[1]]),
                    Curve::Line(..) => None,
                })
            })
            .collect();
        let shown: Vec<Shown<'_>> = self.sheet.dims.iter().filter_map(Shown::of).take(MAX_DIMS + 1).collect();
        let on_part = |d: &Shown<'_>| {
            !d.fact.points.is_empty()
                && homes.iter().any(|(area, lines)| {
                    d.fact.points.iter().all(|p| {
                        within([p[0], p[1], p[0], p[1]], *area, ALIGN)
                            && (lines.near(*p, ATTACH)
                                || centres.iter().any(|c| (c[0] - p[0]).hypot(c[1] - p[1]) <= ATTACH))
                    })
                })
        };
        let truthful = |d: &Shown<'_>| match d.kind {
            Kind::Angular => (d.value - d.fact.measured).abs() <= ANGULAR,
            _ => (d.value - d.fact.measured / s).abs() <= LINEAR + 1e-9,
        };
        let scaled =
            |d: &Shown<'_>| d.kind == Kind::Angular || d.fact.overridden || (d.fact.dimlfac * s - 1.0).abs() <= 1e-4;
        let wants = &self.plan.dims;
        let good: Vec<[bool; 3]> = shown.iter().map(|d| [truthful(d), on_part(d), scaled(d)]).collect();
        let mut near: Vec<Vec<usize>> = Vec::new();
        for w in wants {
            let mut list: Vec<usize> = (0..shown.len()).filter(|&i| agrees(w, &shown[i])).collect();
            list.sort_by_key(|&i| {
                let right = good[i].iter().filter(|g| **g).count() + usize::from(shows_fit(w, shown[i].fact));
                std::cmp::Reverse(right)
            });
            near.push(list);
        }
        let owner = pair_up(&near);
        let matched: Vec<Option<usize>> =
            (0..wants.len()).map(|w| owner.iter().find(|(_, o)| **o == w).map(|(d, _)| *d)).collect();
        let hits = matched.iter().flatten().count() as f64;
        let n = wants.len().max(1) as f64;
        let part = |k: usize| matched.iter().flatten().filter(|d| good[**d][k]).count() as f64 / n;
        let missing =
            wants.iter().zip(&matched).filter(|m| m.1.is_none()).map(|m| format!("missing {}", m.0.id)).collect();
        let lies: Vec<String> = shown
            .iter()
            .zip(&good)
            .filter(|g| !g.1[0])
            .take(20)
            .map(|g| {
                format!(
                    "{} does not match the drawing, which measures {}",
                    plain(g.0.value),
                    plain(g.0.fact.measured / s)
                )
            })
            .collect();
        let precision = if shown.is_empty() { 0.0 } else { hits / shown.len() as f64 };
        let true_share = good.iter().filter(|g| g[0]).count() as f64 / shown.len().max(1) as f64;
        let checks = vec![
            check("dims.recall", hits / n, missing),
            check("dims.precision", precision, Vec::new()),
            check("dims.true", true_share, lies),
            check("dims.attached", part(1), Vec::new()),
            check("dims.scale", part(2), Vec::new()),
        ];
        let fitted: Vec<usize> = (0..wants.len()).filter(|&w| wants[w].fit.is_some()).collect();
        let bad: Vec<String> = fitted
            .iter()
            .filter(|&&w| !matched[w].is_some_and(|d| good[d] == [true; 3] && shows_fit(&wants[w], shown[d].fact)))
            .map(|&w| format!("fit not shown on {}", wants[w].id))
            .collect();
        let fits = check("fits.shown", 1.0 - bad.len() as f64 / fitted.len().max(1) as f64, bad);
        let sound = (0..shown.len()).filter(|&d| good[d] == [true; 3]).collect();
        (checks, fits, sound)
    }

    fn title(&self) -> Check {
        let all = Lines::new(self.sheet.segs.iter());
        if !box_drawn(&all, TITLE_BOX) {
            return check("titleblock.fields", 0.0, vec!["no title block".into()]);
        }
        let words = |t: &str| {
            format!(
                " {} ",
                normal(t).to_lowercase().replace([':', ';', '|'], " ").split_whitespace().collect::<Vec<_>>().join(" ")
            )
        };
        let inside = |p: Pt| within([p[0], p[1], p[0], p[1]], TITLE_BOX, 0.0);
        let mut texts: Vec<String> =
            self.sheet.texts.iter().filter(|t| inside(t.anchor)).take(100).map(|t| words(&t.text)).collect();
        texts.extend(self.sheet.attributes.iter().filter(|t| inside(t.anchor)).take(100).map(|t| words(&t.value)));
        let mut bad: Vec<String> = Vec::new();
        for (name, value) in self.plan.title() {
            let found = if name == "scale" {
                let scales: Vec<&str> = texts
                    .iter()
                    .flat_map(|t| {
                        t.split_whitespace().collect::<Vec<_>>().windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
                    })
                    .filter(|w| w.0.parse::<u32>().is_ok() && w.1.parse::<u32>().is_ok())
                    .flat_map(|w| [w.0, w.1])
                    .collect();
                let want: Vec<&str> = value.split(':').collect();
                scales == want
            } else {
                texts.iter().any(|t| t.contains(&words(value)))
            };
            if !found {
                bad.push(format!("missing {name}"));
            }
        }
        check("titleblock.fields", 1.0 - bad.len() as f64 / 3.0, bad)
    }

    fn drafting(&self, spots: &[Spot<'_>]) -> Vec<Check> {
        let all = Lines::new(self.sheet.segs.iter());
        let dims = &self.sheet.dims;
        let texts = &self.sheet.texts;
        if dims.len() > MAX_DIMS || texts.len() > MAX_TEXTS || dims.is_empty() {
            let why = if dims.is_empty() { "no dimensions" } else { "far too many texts or dimensions" };
            return ["drafting.on_sheet", "drafting.text", "drafting.clear", "drafting.linetypes"]
                .map(|id| check(id, 0.0, vec![why.into()]))
                .to_vec();
        }
        let share =
            |id: &str, bad: Vec<String>, total: usize| check(id, 1.0 - bad.len() as f64 / total.max(1) as f64, bad);
        let mut out = Vec::new();
        if box_drawn(&all, FRAME_BOX) {
            let mut bad = Vec::new();
            for s in spots.iter().filter(|s| hit(s.area, TITLE_BOX)) {
                bad.push(format!("the {} view covers the title block", side_name(s.view.side)));
            }
            for d in dims {
                let area = span(d.reach.iter().chain(&d.points));
                if area.is_none_or(|a| !within(a, FRAME_BOX, TOL) || hit(a, TITLE_BOX)) {
                    bad.push(format!("a dimension of {} is off the sheet or on the title block", plain(d.measured)));
                }
            }
            out.push(share("drafting.on_sheet", bad, spots.len() + dims.len()));
        } else {
            out.push(check("drafting.on_sheet", 0.0, vec!["no frame".into()]));
        }
        let small: Vec<String> = texts
            .iter()
            .map(|t| t.height)
            .chain(dims.iter().map(|d| d.label.as_ref().map_or(0.0, |l| l.height)))
            .filter(|h| *h < MIN_TEXT - 1e-6)
            .map(|h| format!("a text is {} mm tall", plain(h)))
            .collect();
        out.push(share("drafting.text", small, texts.len() + dims.len()));
        let labels: Vec<Option<Area>> = dims.iter().map(|d| d.label.as_ref().map(|l| shrink(l.area))).collect();
        let areas: Vec<Area> = texts.iter().map(|t| shrink(t.area)).chain(labels.iter().flatten().copied()).collect();
        let mut bad = Vec::new();
        for (i, a) in areas.iter().enumerate() {
            if areas[i + 1..].iter().any(|b| hit(*a, *b)) {
                bad.push("two texts overlap".to_string());
            }
        }
        let body: Vec<&Seg2D> = self
            .segs
            .iter()
            .filter(|s| s.linetype != LinetypeClass::DashDot && spots.iter().any(|p| seg_hits(s.a, s.b, grow(p.area))))
            .collect();
        for a in &labels {
            match a {
                None => bad.push("a dimension has no text".into()),
                Some(a) if body.iter().any(|s| seg_hits(s.a, s.b, *a)) => {
                    bad.push("a dimension text crosses the part".into())
                }
                Some(_) => {}
            }
        }
        out.push(share("drafting.clear", bad, areas.len() + dims.len()));
        let mut total = 0;
        let mut bad = Vec::new();
        let center: &Lines = &self.lines[&LinetypeClass::DashDot];
        for s in spots {
            for c in &s.view.outline {
                if let Curve::Arc { c, r, from, to } = *c
                    && to - from >= 360.0
                    && 2.0 * r * self.plan.scale >= MIN_CIRCLE
                {
                    total += 1;
                    let p = [s.at[0] + self.plan.scale * c[0], s.at[1] + self.plan.scale * c[1]];
                    if !center.near(p, CENTRE_GAP) {
                        bad.push(format!("a circle in the {} view has no centre line", side_name(s.view.side)));
                    }
                }
            }
        }
        total += self.plan.views.len() - spots.len();
        bad.extend(vec!["a view is missing".to_string(); self.plan.views.len() - spots.len()]);
        out.push(share("drafting.linetypes", bad, total));
        out
    }

    fn finish(&self, sound: &[usize]) -> Check {
        let marks: Vec<(Pt, f64)> = self
            .sheet
            .texts
            .iter()
            .take(MAX_TEXTS)
            .filter_map(|t| {
                let text = normal(&t.text).to_lowercase();
                let at = text.find("ra")?;
                Some((middle(t.area), first_number(&text[at..])?))
            })
            .collect();
        let shown: Vec<Shown<'_>> = self.sheet.dims.iter().filter_map(Shown::of).take(MAX_DIMS + 1).collect();
        let near: Vec<Vec<usize>> = self
            .plan
            .finish
            .iter()
            .map(|(id, ra)| {
                let Some(want) = self.plan.dims.iter().find(|d| d.id == *id) else { return Vec::new() };
                (0..marks.len())
                    .filter(|&m| (marks[m].1 - ra).abs() < 0.01)
                    .filter(|&m| {
                        sound.iter().map(|&d| &shown[d]).filter(|s| agrees(want, s)).any(|s| {
                            let t = s.fact.text_at;
                            (t[0] - marks[m].0[0]).abs() <= NEAR && (t[1] - marks[m].0[1]).abs() <= NEAR
                        })
                    })
                    .collect()
            })
            .collect();
        let hits = pair_up(&near).len() as f64;
        let n = self.plan.finish.len().max(marks.len()).max(1) as f64;
        let notes =
            if hits < n { vec![format!("{hits} of {n} surface marks sit at the right dimension")] } else { Vec::new() };
        check("finish.roughness", hits / n, notes)
    }
}

fn middle(a: Area) -> Pt {
    [(a[0] + a[2]) / 2.0, (a[1] + a[3]) / 2.0]
}

fn grow(a: Area) -> Area {
    [a[0] - 0.5, a[1] - 0.5, a[2] + 0.5, a[3] + 0.5]
}

fn shrink(a: Area) -> Area {
    let (c, k) = (middle(a), SHRINK / 2.0);
    [c[0] - k * (a[2] - a[0]), c[1] - k * (a[3] - a[1]), c[0] + k * (a[2] - a[0]), c[1] + k * (a[3] - a[1])]
}

fn span<'p>(points: impl Iterator<Item = &'p Pt>) -> Option<Area> {
    points.fold(None, |a: Option<Area>, p| {
        let a = a.unwrap_or([p[0], p[1], p[0], p[1]]);
        Some([a[0].min(p[0]), a[1].min(p[1]), a[2].max(p[0]), a[3].max(p[1])])
    })
}

pub fn side_name(side: Side) -> &'static str {
    match side {
        Side::Front => "front",
        Side::Top => "top",
        Side::Left => "left",
    }
}

#[derive(Debug)]
pub struct Shown<'a> {
    pub fact: &'a DimFact,
    pub kind: Kind,
    pub value: f64,
}

impl<'a> Shown<'a> {
    pub fn of(fact: &'a DimFact) -> Option<Self> {
        let text = normal(&fact.raw_text);
        let kind = match fact.kind.as_str() {
            "linear" | "aligned" if text.contains('\u{2300}') => Kind::Diameter,
            "linear" | "aligned" => Kind::Linear,
            "diameter" => Kind::Diameter,
            "radius" => Kind::Radius,
            "angular" => Kind::Angular,
            _ => return None,
        };
        let value = if fact.overridden {
            let own = text.split_once("x ").map_or(text.as_str(), |t| t.1);
            first_number(own)?
        } else if kind == Kind::Angular {
            fact.measured
        } else {
            fact.measured * fact.dimlfac
        };
        value.is_finite().then_some(Self { fact, kind, value })
    }
}

pub fn agrees(want: &DimPlan, shown: &Shown<'_>) -> bool {
    let tol = if want.kind == Kind::Angular { ANGULAR } else { LINEAR };
    want.kind == shown.kind
        && std::iter::once(&want.value).chain(&want.alt).any(|v| (v - shown.value).abs() <= tol + 1e-9)
}

pub fn pair_up(near: &[Vec<usize>]) -> HashMap<usize, usize> {
    fn claim(w: usize, near: &[Vec<usize>], owner: &mut HashMap<usize, usize>, seen: &mut Vec<usize>) -> bool {
        for &d in &near[w] {
            if seen.contains(&d) {
                continue;
            }
            seen.push(d);
            let old = owner.get(&d).copied();
            if old.is_none_or(|o| claim(o, near, owner, seen)) {
                owner.insert(d, w);
                return true;
            }
        }
        false
    }
    let mut owner = HashMap::new();
    for w in 0..near.len() {
        claim(w, near, &mut owner, &mut Vec::new());
    }
    owner
}

fn signed(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut sign = None;
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_digit() || c == '.' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            let v = word.trim_end_matches('.').parse::<f64>().unwrap_or(f64::NAN);
            match sign {
                Some(s) => out.push(s * v),
                None if v == 0.0 => out.push(0.0),
                None => {}
            }
            word.clear();
            sign = None;
        }
        match c {
            '+' => sign = Some(1.0),
            '-' | '\u{2212}' => sign = Some(-1.0),
            ' ' => {}
            _ => sign = None,
        }
    }
    out
}

pub fn shows_fit(want: &DimPlan, shown: &DimFact) -> bool {
    let Some(fit) = &want.fit else { return true };
    let text = normal(&shown.raw_text).replace("\\S", " ").replace(['^', '/', '#', ';', '{', '}'], " ");
    let Some((up, low)) = iso286::limits(fit, want.value) else { return false };
    let same = |a: f64, b: f64| (a - b).abs() <= DEVIATION + 1e-9;
    let written = signed(&text);
    let both = match text.split_once('\u{b1}') {
        Some((_, half)) => first_number(half).is_some_and(|h| same(h, up) && same(-h, low)),
        None => written.len() == 2 && same(written[0], up) && same(written[1], low),
    };
    if want.deviations || !written.is_empty() || text.contains('\u{b1}') {
        return both;
    }
    let named: Vec<String> = fit_names(&text);
    named.len() == 1 && named[0] == *fit
}

fn fit_names(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && chars[i].is_ascii_alphabetic() {
            i += 1;
        }
        let letters = i - start;
        let digits = i;
        while letters > 0 && i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        if (1..=2).contains(&letters) && i > digits {
            out.push(chars[start..i].iter().collect());
        }
        i = i.max(start + 1);
    }
    out
}

pub fn grade_part(sheet: &SheetIR, plan: &PartPlan) -> Marks {
    if !sheet.insunits_mm {
        let gate = check("gate.opens", 0.0, vec!["the sheet is not in millimetres".into()]);
        return Marks { verdict: Verdict::zero("the sheet is not in millimetres"), checks: vec![gate] };
    }
    let r = Reader::new(sheet, plan);
    let spots = r.find();
    let outline = r.outline(&spots);
    let shape = outline.score;
    let (dims, fits, sound) = r.dims(&spots);
    let value = |id: &str| dims.iter().find(|c| c.id == id).map_or(0.0, |c| c.score);
    let dims_score = value("dims.recall").min(value("dims.attached")).min(value("dims.scale"))
        * value("dims.true")
        * value("dims.precision");
    let views = r.views(&spots);
    let drafting = r.drafting(&spots);
    let average = |list: &[Check]| mean(&list.iter().map(|c| c.score).collect::<Vec<_>>());
    let title = r.title();
    let finish = r.finish(&sound);
    let has = |part: &str| match part {
        "fits" => plan.dims.iter().any(|d| d.fit.is_some()),
        "finish" => !plan.finish.is_empty(),
        _ => true,
    };
    let parts = [average(&views), dims_score, fits.score, title.score, average(&drafting), finish.score];
    let used: Vec<(f64, f64)> = WEIGHTS.iter().zip(parts).filter(|(w, _)| has(w.0)).map(|(w, p)| (w.1, p)).collect();
    let score = shape * shape * used.iter().map(|u| u.0 * u.1).sum::<f64>() / used.iter().map(|u| u.0).sum::<f64>();
    let mut checks = vec![check("gate.opens", 1.0, Vec::new()), outline];
    checks.extend(views);
    checks.extend(dims);
    if has("fits") {
        checks.push(fits);
    }
    checks.push(title);
    checks.extend(drafting);
    if has("finish") {
        checks.push(finish);
    }
    let notes = checks
        .iter()
        .filter(|c| c.score < 1.0)
        .map(|c| format!("{} {:.2}: {}", c.id, c.score, c.notes.iter().take(3).cloned().collect::<Vec<_>>().join("; ")))
        .collect();
    Marks { verdict: Verdict::new(score, notes), checks }
}
