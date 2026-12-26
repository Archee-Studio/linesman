use crate::draw::{Measure, Pt, polar};
use crate::part::{Curve, DimPlan, Kind, PartPlan, Side, ViewPlan};

const SAME: f64 = 0.01;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub value: f64,
    pub a: Pt,
    pub b: Pt,
}

#[derive(Clone, Copy)]
struct Mark {
    pos: f64,
    lo: f64,
    hi: f64,
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < SAME
}

fn axis(side: Side, i: usize) -> usize {
    match (side, i) {
        (Side::Front | Side::Top, 0) => 0,
        (Side::Top, _) | (Side::Left, 0) => 1,
        _ => 2,
    }
}

fn drawn(view: &ViewPlan) -> impl Iterator<Item = &Curve> {
    view.outline.iter().chain(&view.hidden)
}

fn edges(view: &ViewPlan, i: usize) -> Vec<Mark> {
    let j = 1 - i;
    let dot = |p: Pt| Mark { pos: p[i], lo: p[j], hi: p[j] };
    let mut out = Vec::new();
    for c in drawn(view) {
        match *c {
            Curve::Line(a, b) if same(a[i], b[i]) => {
                out.push(Mark { pos: a[i], lo: a[j].min(b[j]), hi: a[j].max(b[j]) });
            }
            Curve::Line(a, b) => out.extend([dot(a), dot(b)]),
            Curve::Arc { c, r, from, to } => {
                let on = |deg: f64| (deg - from).rem_euclid(360.0) <= to - from + SAME;
                let turns = [0.0, 90.0, 180.0, 270.0].into_iter().filter(|d| on(*d));
                out.extend(turns.map(|d| dot(polar(c, r, d))));
            }
        }
    }
    out
}

fn centres(plan: &PartPlan, which: usize) -> Vec<f64> {
    let mut out = Vec::new();
    for v in &plan.views {
        for i in [0, 1].into_iter().filter(|i| axis(v.side, *i) == which) {
            out.extend(drawn(v).chain(&v.center).filter_map(|c| match *c {
                Curve::Arc { c, .. } => Some(c[i]),
                Curve::Line(a, b) if v.center.contains(c) && same(a[i], b[i]) => Some(a[i]),
                Curve::Line(..) => None,
            }));
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| same(*a, *b));
    out
}

fn middles(plan: &PartPlan, view: &ViewPlan, i: usize) -> Vec<Mark> {
    let j = 1 - i;
    let mut out: Vec<Mark> = Vec::new();
    for c in drawn(view).chain(&view.center) {
        match *c {
            Curve::Arc { c, .. } => out.push(Mark { pos: c[i], lo: c[j], hi: c[j] }),
            Curve::Line(..) => {}
        }
    }
    for c in &view.center {
        if let Curve::Line(a, b) = *c
            && same(a[i], b[i])
        {
            out.push(Mark { pos: a[i], lo: a[j].min(b[j]), hi: a[j].max(b[j]) });
        }
    }
    let lines: Vec<Mark> = edges(view, i).into_iter().filter(|m| m.hi - m.lo > SAME).collect();
    for u in centres(plan, axis(view.side, i)) {
        for m in lines.iter().filter(|m| m.pos < u - SAME) {
            if lines.iter().any(|n| same(m.pos + n.pos, 2.0 * u) && same(m.lo, n.lo) && same(m.hi, n.hi)) {
                out.push(Mark { pos: u, ..*m });
            }
        }
    }
    out
}

fn pair(i: usize, m: &Mark, n: &Mark) -> Vec<(Pt, Pt)> {
    let at = |pos: f64, t: f64| if i == 0 { [pos, t] } else { [t, pos] };
    let mut out = vec![(at(m.pos, m.lo), at(m.pos, m.hi)), (at(n.pos, n.lo), at(n.pos, n.hi))];
    let (lo, hi) = (m.lo.max(n.lo), m.hi.min(n.hi));
    if lo <= hi + SAME {
        let mid = (m.pos + n.pos) / 2.0;
        out.extend([lo, hi].map(|t| (at(mid, t), at(mid, t))));
    }
    out
}

fn pairs(plan: &PartPlan, view: &ViewPlan, i: usize, ends: [f64; 2], centred: [bool; 2]) -> Vec<(Pt, Pt)> {
    let (edges, middles) = (edges(view, i), middles(plan, view, i));
    let side = |k: usize| -> Vec<Mark> {
        let from = if centred[k] { &middles } else { &edges };
        from.iter().filter(|m| same(m.pos, ends[k])).copied().collect()
    };
    let (first, second) = (side(0), side(1));
    first.iter().flat_map(|m| second.iter().flat_map(move |n| pair(i, m, n))).collect()
}

fn linear(plan: &PartPlan, want: &DimPlan, measure: Measure, view: &ViewPlan) -> Vec<(f64, Pt, Pt)> {
    let Measure::Across { p1, p2, vertical } = measure else { return Vec::new() };
    let Some(home) = plan.view(want.side) else { return Vec::new() };
    let i = usize::from(vertical);
    let size = |v: &ViewPlan, i: usize| if i == 0 { v.w } else { v.h };
    let whole = size(home, i);
    let spots = middles(plan, home, i);
    let centred = [p1, p2].map(|p| {
        spots.iter().any(|m| same(m.pos, p[i]) && m.lo - SAME <= p[1 - i] && p[1 - i] <= m.hi + SAME)
            && !edges(home, i).iter().any(|m| same(m.pos, p[i]) && same(m.lo, p[1 - i]) && same(m.hi, p[1 - i]))
    });
    let mut ends = vec![(want.value, [p1[i], p2[i]], centred)];
    for alt in &want.alt {
        for (p, c) in [(p1[i], centred[0]), (p2[i], centred[1])] {
            let near = [0.0, whole].into_iter().filter(|e| same((e - p).abs(), *alt));
            ends.extend(near.map(|e| (*alt, [e, p], [false, c])));
        }
    }
    let mut out = Vec::new();
    for k in (0..2).filter(|k| axis(view.side, *k) == axis(want.side, i)) {
        for (value, at, centred) in &ends {
            for at in [*at, at.map(|p| whole - p)] {
                out.extend(pairs(plan, view, k, at, *centred).into_iter().map(|(a, b)| (*value, a, b)));
            }
        }
    }
    out
}

fn diameter(plan: &PartPlan, want: &DimPlan, view: &ViewPlan) -> Vec<(f64, Pt, Pt)> {
    let r = want.value / 2.0;
    let mut out = Vec::new();
    for c in drawn(view).chain(&view.center) {
        if let Curve::Arc { c, r: own, from, to } = *c
            && same(own, r)
        {
            let ring = (0..72).map(|k| 5.0 * f64::from(k)).filter(|d| (d - from).rem_euclid(360.0) <= to - from + SAME);
            out.extend(ring.map(|d| (polar(c, r, d), polar(c, r, d))));
            out.push((c, c));
        }
    }
    for i in 0..2 {
        for u in centres(plan, axis(view.side, i)) {
            for centred in [false, true] {
                out.extend(pairs(plan, view, i, [u - r, u + r], [centred; 2]));
            }
        }
    }
    out.into_iter().map(|(a, b)| (want.value, a, b)).collect()
}

fn radius(want: &DimPlan, view: &ViewPlan) -> Vec<(f64, Pt, Pt)> {
    let mut out = Vec::new();
    for c in drawn(view) {
        if let Curve::Arc { c, r, from, to } = *c
            && same(r, want.value)
            && to - from < 360.0
        {
            let steps = ((to - from) / 5.0).ceil() as usize;
            let on = (0..=steps).map(|k| polar(c, r, from + (to - from) * k as f64 / steps.max(1) as f64));
            out.extend(on.chain([c]).map(|p| (want.value, p, p)));
        }
    }
    out
}

fn angle(want: &DimPlan, view: &ViewPlan) -> Vec<(f64, Pt, Pt)> {
    let Measure::Angle { v, p1, p2 } = want.measure else { return Vec::new() };
    if view.side != want.side {
        return Vec::new();
    }
    let mut out = Vec::new();
    for flip in [[false, false], [true, false], [false, true], [true, true]] {
        let turn = |p: Pt| [if flip[0] { view.w - p[0] } else { p[0] }, if flip[1] { view.h - p[1] } else { p[1] }];
        let (v, p1, p2) = (turn(v), turn(p1), turn(p2));
        let at = |p: Pt, q: Pt| same(p[0], q[0]) && same(p[1], q[1]);
        let leg = |p: Pt| {
            drawn(view).any(|c| matches!(*c, Curve::Line(a, b) if (at(a, v) && at(b, p)) || (at(a, p) && at(b, v))))
        };
        if leg(p1) && leg(p2) {
            out.extend([(want.value, v, p1), (want.value, v, p2)]);
        }
    }
    out
}

pub fn places(plan: &PartPlan, views: &[(Side, Pt)], want: &DimPlan) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for (side, at) in views {
        let Some(view) = plan.view(*side) else { continue };
        let found = match want.kind {
            Kind::Linear => {
                std::iter::once(&want.measure).chain(&want.also).flat_map(|m| linear(plan, want, *m, view)).collect()
            }
            Kind::Diameter => diameter(plan, want, view),
            Kind::Radius => radius(want, view),
            Kind::Angular => angle(want, view),
        };
        let on = |p: Pt| [at[0] + plan.scale * p[0], at[1] + plan.scale * p[1]];
        for (value, a, b) in found {
            let place = Place { value, a: on(a), b: on(b) };
            if !out.contains(&place) {
                out.push(place);
            }
        }
    }
    out
}
