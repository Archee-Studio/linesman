use std::collections::HashMap;

use rstar::{AABB, RTree};

use crate::dxf_ir::{IndexedSeg, LinetypeClass, Seg2D, pt_to_seg_dist};

const MAX_SAMPLES: f64 = 400_000.0;
const MAX_REDRAW: f64 = 20.0;

pub struct Lines {
    tree: RTree<IndexedSeg>,
}

impl std::fmt::Debug for Lines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Lines({})", self.tree.size())
    }
}

impl Lines {
    pub fn new<'a>(segs: impl Iterator<Item = &'a Seg2D>) -> Self {
        let items = segs.enumerate().map(|(idx, s)| IndexedSeg { idx, a: s.a, b: s.b }).collect();
        Self { tree: RTree::bulk_load(items) }
    }

    pub fn near(&self, p: [f64; 2], tol: f64) -> bool {
        let query = AABB::from_corners([p[0] - tol, p[1] - tol], [p[0] + tol, p[1] + tol]);
        self.tree.locate_in_envelope_intersecting(query).any(|s| pt_to_seg_dist(p, s.a, s.b) <= tol)
    }
}

pub fn length<'a>(segs: impl Iterator<Item = &'a Seg2D>) -> f64 {
    segs.map(Seg2D::length).sum()
}

pub fn samples<'a>(segs: impl Iterator<Item = &'a Seg2D>, step: f64) -> Vec<[f64; 2]> {
    let mut cells: HashMap<(i64, i64), [f64; 2]> = HashMap::new();
    for s in segs {
        let n = ((s.length() / step).ceil() as usize).max(1);
        for k in 0..n {
            let t = (k as f64 + 0.5) / n as f64;
            let p = [s.a[0] + t * (s.b[0] - s.a[0]), s.a[1] + t * (s.b[1] - s.a[1])];
            let cell = ((p[0] / step).floor() as i64, (p[1] / step).floor() as i64);
            cells.entry(cell).or_insert(p);
        }
    }
    cells.into_values().collect()
}

pub fn share_near(points: &[[f64; 2]], lines: &Lines, tol: f64) -> f64 {
    if points.is_empty() {
        return 0.0;
    }
    let hit = points.iter().filter(|p| lines.near(**p, tol)).count();
    hit as f64 / points.len() as f64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Off {
    pub share: f64,
    pub at: Option<[f64; 2]>,
}

fn off(points: &[[f64; 2]], lines: &Lines, tol: f64) -> Off {
    let away = |p: &&[f64; 2]| !lines.near(**p, tol);
    let at = points.iter().filter(away).min_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    Off { share: 1.0 - share_near(points, lines, tol), at: at.copied() }
}

pub fn curve_mismatch(drawn: &[Seg2D], wanted: &[Seg2D], tol: f64) -> [Off; 2] {
    let (drawn_len, wanted_len) = (length(drawn.iter()), length(wanted.iter()));
    if drawn_len <= 1e-9 && wanted_len <= 1e-9 {
        return [Off { share: 0.0, at: None }; 2];
    }
    if drawn_len <= 1e-9 || wanted_len <= 1e-9 || drawn_len > MAX_REDRAW * wanted_len {
        return [Off { share: 1.0, at: None }; 2];
    }
    let step = tol.max(wanted_len / MAX_SAMPLES);
    [
        off(&samples(wanted.iter(), step), &Lines::new(drawn.iter()), tol),
        off(&samples(drawn.iter(), step), &Lines::new(wanted.iter()), tol),
    ]
}

#[derive(Clone, Debug)]
pub struct Feature {
    pub name: &'static str,
    pub class: LinetypeClass,
    pub segs: Vec<Seg2D>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    pub score: f64,
    pub drawn: Vec<f64>,
    pub clean: f64,
}

const FEATURE_OK: f64 = 0.98;
const LEAST: f64 = 0.5;

pub fn match_features(drawn: &[Seg2D], features: &[Feature], tol: f64) -> Match {
    let none = Match { score: 0.0, drawn: vec![0.0; features.len()], clean: 0.0 };
    let wanted_len: f64 = features.iter().map(|f| length(f.segs.iter())).sum();
    let is_note = |s: &&Seg2D| crate::draw::is_note_layer(&s.layer);
    let part_len = length(drawn.iter().filter(|s| !is_note(s)));
    let note_len = length(drawn.iter().filter(is_note));
    if wanted_len <= 0.0 || part_len <= 0.0 || part_len > MAX_REDRAW * wanted_len {
        return none;
    }
    let mut on = 0.0;
    let mut all = 0.0;
    let mut shares = vec![0.0; features.len()];
    let whole = Lines::new(features.iter().flat_map(|f| f.segs.iter()));
    for class in [LinetypeClass::Solid, LinetypeClass::Dashed, LinetypeClass::DashDot] {
        let mine = || drawn.iter().filter(move |s| s.linetype == class && !crate::draw::is_note_layer(&s.layer));
        let lines = Lines::new(mine());
        for (share, f) in shares.iter_mut().zip(features).filter(|(_, f)| f.class == class) {
            let step = (length(f.segs.iter()) / 400.0).clamp(tol, 2.0);
            let got = share_near(&samples(f.segs.iter(), step), &lines, tol);
            *share = if got >= FEATURE_OK {
                1.0
            } else if got >= 0.8 {
                got
            } else {
                0.0
            };
        }
        let same = Lines::new(features.iter().filter(|f| f.class == class).flat_map(|f| f.segs.iter()));
        let points = samples(mine(), 0.5);
        all += points.len() as f64;
        on += points
            .iter()
            .map(|p| {
                if same.near(*p, tol) {
                    1.0
                } else if whole.near(*p, tol) {
                    0.5
                } else {
                    0.0
                }
            })
            .sum::<f64>();
    }
    let mut clean = if all > 0.0 { on / all } else { 0.0 };
    clean *= (6.0 * wanted_len / note_len.max(1e-9)).min(1.0);
    if clean >= 0.995 {
        clean = 1.0;
    }
    let mean = shares.iter().sum::<f64>() / shares.len().max(1) as f64;
    let score = mean * clean;
    Match { score: if score < LEAST { 0.0 } else { score }, drawn: shares, clean }
}
