use std::rc::Rc;

use rstar::{AABB, RTree, RTreeObject};

use crate::dxf_ir::{Seg2D, point_in_polygon};
use crate::error::{Error, Result};

type Pt = [f64; 2];
pub type Loop = Vec<Pt>;

const EDGE: f64 = 0.06;
const BROAD: f64 = 0.75;
const STEP: f64 = 2.0;
const MOST_INK: f64 = 0.05;
const MAX_STEPS: usize = 64;
const MAX_WORK: usize = 200_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drawn {
    pub segs: usize,
    pub texts: usize,
    pub attributes: usize,
    pub dims: usize,
    pub hatches: usize,
}

#[derive(Clone, Debug)]
pub struct Cover {
    pub loops: Vec<Loop>,
    pub nested: bool,
    pub inked: bool,
    pub clips: Vec<Rc<Loop>>,
    pub over: Drawn,
}

fn bounds(loops: &[Loop]) -> [Pt; 2] {
    loops.iter().flatten().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |b, p| {
        [[b[0][0].min(p[0]), b[0][1].min(p[1])], [b[1][0].max(p[0]), b[1][1].max(p[1])]]
    })
}

impl Cover {
    fn holds(&self, p: Pt) -> bool {
        let n = self.loops.iter().filter(|l| point_in_polygon(p, l)).count();
        (if self.nested { n % 2 == 1 } else { n > 0 }) && self.clips.iter().all(|c| point_in_polygon(p, c))
    }

    fn size(&self) -> usize {
        self.loops.iter().map(Vec::len).sum::<usize>() + self.clips.iter().map(|c| c.len()).sum::<usize>()
    }
}

#[derive(Debug)]
struct Boxed {
    n: usize,
    lo: Pt,
    hi: Pt,
}

impl RTreeObject for Boxed {
    type Envelope = AABB<Pt>;

    fn envelope(&self) -> Self::Envelope {
        AABB::from_corners(self.lo, self.hi)
    }
}

pub fn strip(a: Pt, b: Pt, half: f64) -> Loop {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx.hypot(dy);
    let (u, v) = if long > 1e-9 { ([dx / long, dy / long], [-dy / long, dx / long]) } else { ([1.0, 0.0], [0.0, 1.0]) };
    let at = |p: Pt, s: f64, t: f64| [p[0] + half * (s * u[0] + t * v[0]), p[1] + half * (s * u[1] + t * v[1])];
    vec![at(a, -1.0, -1.0), at(b, 1.0, -1.0), at(b, 1.0, 1.0), at(a, -1.0, 1.0)]
}

fn cuts<'a>(a: Pt, b: Pt, loops: impl Iterator<Item = &'a Loop>) -> Vec<f64> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let mut out = vec![0.0, 1.0];
    for l in loops {
        for i in 0..l.len() {
            let (p, q) = (l[i], l[(i + 1) % l.len()]);
            let e = [q[0] - p[0], q[1] - p[1]];
            let k = d[0] * e[1] - d[1] * e[0];
            if k.abs() < 1e-12 {
                continue;
            }
            let g = [p[0] - a[0], p[1] - a[1]];
            let (t, s) = ((g[0] * e[1] - g[1] * e[0]) / k, (g[0] * d[1] - g[1] * d[0]) / k);
            if t > 0.0 && t < 1.0 && (-1e-9..=1.0 + 1e-9).contains(&s) {
                out.push(t);
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out
}

fn on(a: Pt, b: Pt, t: f64) -> Pt {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

fn kept(a: Pt, b: Pt, at: &[f64], hidden: impl Fn(Pt) -> bool) -> Option<Vec<(Pt, Pt)>> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut whole = true;
    for w in at.windows(2).filter(|w| w[1] - w[0] > 1e-9) {
        if hidden(on(a, b, (w[0] + w[1]) / 2.0)) {
            whole = false;
        } else if let Some(l) = out.last_mut().filter(|l| l.1 == w[0]) {
            l.1 = w[1];
        } else {
            out.push((w[0], w[1]));
        }
    }
    (!whole).then(|| out.into_iter().map(|(s, t)| (on(a, b, s), on(a, b, t))).collect())
}

pub fn clip(a: Pt, b: Pt, clips: &[Rc<Loop>]) -> Vec<(Pt, Pt)> {
    let at = cuts(a, b, clips.iter().map(Rc::as_ref));
    let out = |p: Pt| {
        let edge = |q: Pt| !clips.iter().all(|c| point_in_polygon(q, c));
        let n = [b[1] - a[1], a[0] - b[0]];
        let k = 1e-6 / n[0].hypot(n[1]).max(1e-12);
        edge([p[0] + k * n[0], p[1] + k * n[1]]) && edge([p[0] - k * n[0], p[1] - k * n[1]])
    };
    kept(a, b, &at, out).unwrap_or_else(|| vec![(a, b)])
}

#[derive(Debug)]
pub struct Covers {
    list: Vec<Cover>,
    tree: RTree<Boxed>,
}

impl Covers {
    pub fn new(list: Vec<Cover>) -> Self {
        let boxed = |(n, c): (usize, &Cover)| {
            let [lo, hi] = bounds(&c.loops);
            (lo[0] <= hi[0]).then_some(Boxed { n, lo, hi })
        };
        let tree = RTree::bulk_load(list.iter().enumerate().filter_map(boxed).collect());
        Self { list, tree }
    }

    fn near(&self, lo: Pt, hi: Pt, over: impl Fn(&Drawn) -> bool) -> Vec<&Cover> {
        let area = AABB::from_corners([lo[0] - BROAD, lo[1] - BROAD], [hi[0] + BROAD, hi[1] + BROAD]);
        self.tree.locate_in_envelope_intersecting(area).map(|b| &self.list[b.n]).filter(|c| over(&c.over)).collect()
    }

    pub fn segs(&self, segs: Vec<Seg2D>) -> Result<Vec<Seg2D>> {
        if self.list.is_empty() {
            return Ok(segs);
        }
        let whole: f64 = segs.iter().map(Seg2D::length).sum();
        let blank = self.left(&segs, false)?;
        if self.list.iter().any(|c| c.inked) {
            let inked = self.left(&segs, true)?;
            let long = |list: &[Seg2D]| list.iter().map(Seg2D::length).sum::<f64>();
            if long(&blank) - long(&inked) > MOST_INK * whole {
                return Ok(inked);
            }
        }
        Ok(blank)
    }

    fn left(&self, segs: &[Seg2D], ink: bool) -> Result<Vec<Seg2D>> {
        let mut out = Vec::with_capacity(segs.len());
        let mut work = 0;
        for (i, s) in segs.iter().enumerate() {
            let (a, b) = (s.a, s.b);
            let lo = [a[0].min(b[0]), a[1].min(b[1])];
            let hi = [a[0].max(b[0]), a[1].max(b[1])];
            let mut above = self.near(lo, hi, |d| i < d.segs);
            above.retain(|c| ink || !c.inked);
            if above.is_empty() {
                out.push(s.clone());
                continue;
            }
            let mut at = cuts(a, b, above.iter().flat_map(|c| c.loops.iter().chain(c.clips.iter().map(Rc::as_ref))));
            let steps = ((s.length() / STEP).ceil() as usize).clamp(1, MAX_STEPS);
            at.extend((1..steps).map(|k| k as f64 / steps as f64));
            at.sort_by(f64::total_cmp);
            work += at.len() * above.iter().map(|c| c.size()).sum::<usize>();
            if work > MAX_WORK {
                return Err(Error::LimitExceeded { kind: "covers", detail: "too many fills over the lines".into() });
            }
            let long = s.length().max(1e-12);
            let n = [(b[1] - a[1]) / long, (a[0] - b[0]) / long];
            let hidden = |p: Pt| {
                let under = |t: f64, all: bool| {
                    let q = [p[0] + t * n[0], p[1] + t * n[1]];
                    above.iter().any(|c| (all || !c.inked) && c.holds(q))
                };
                [-EDGE, EDGE].iter().all(|t| under(*t, false))
                    || ink && [-BROAD, -BROAD / 2.0, -EDGE, EDGE, BROAD / 2.0, BROAD].iter().all(|t| under(*t, true))
            };
            match kept(a, b, &at, hidden) {
                None => out.push(s.clone()),
                Some(parts) => out.extend(parts.into_iter().map(|(a, b)| Seg2D { a, b, ..s.clone() })),
            }
        }
        Ok(out)
    }

    pub fn hides(&self, points: &[Pt], over: impl Fn(&Drawn) -> bool) -> bool {
        let [lo, hi] = bounds(&[points.to_vec()]);
        if self.list.is_empty() || !lo[0].is_finite() {
            return false;
        }
        let above = self.near(lo, hi, over);
        points.iter().all(|p| above.iter().any(|c| c.holds(*p)))
    }
}
