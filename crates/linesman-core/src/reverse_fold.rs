use std::collections::{HashMap, VecDeque};

use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::dxf_ir::{LinetypeClass, Seg2D, ingest_dxf_bytes, write_dxf_2d};
use crate::error::Result;
use crate::limits::Limits;
use crate::step_ir::{cross3, dot3, norm3, sub3, unit3};
use crate::text::plain;
use crate::verdict::Verdict;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BendSpec {
    pub p1: [f64; 2],
    pub p2: [f64; 2],
    pub angle_deg: f64,
    pub inner_radius_mm: f64,
    pub order: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewCamera {
    pub name: String,
    pub origin: [f64; 2],
    pub u: [f64; 3],
    pub v: [f64; 3],
    pub d: [f64; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReverseFoldTask {
    pub id: String,
    pub bend_count: usize,
    pub thickness_mm: f64,
    pub inner_radius_mm: f64,
    pub k_factor: f64,
    pub views: Vec<ViewCamera>,
    pub input_dxf: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PiercingHole {
    pub ray_id: usize,
    pub center_3d: [f64; 3],
    pub axis_3d: [f64; 3],
    pub radius_mm: f64,
    pub center_2d: [f64; 2],
    pub major_r: f64,
    pub minor_r: f64,
    pub angle_rad: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FoldedPanel3D {
    pub id: usize,
    #[serde(default)]
    pub parent_id: Option<usize>,
    #[serde(default)]
    pub parent_bend_idx: Option<usize>,
    pub frame_origin: [f64; 3],
    pub frame_x: [f64; 3],
    pub frame_y: [f64; 3],
    pub frame_z: [f64; 3],
    pub width: f64,
    pub length: f64,
    pub corners_top: [[f64; 3]; 4],
    pub corners_bot: [[f64; 3]; 4],
    pub hole_center_3d: Option<[f64; 3]>,
    pub hole_radius_mm: f64,
    #[serde(default)]
    pub piercing_holes: Vec<PiercingHole>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoaxialRay {
    pub id: usize,
    pub origin: [f64; 3],
    pub dir: [f64; 3],
    pub radius_mm: f64,
    pub pierced_panels: Vec<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReverseFoldWitness {
    pub flat_dxf: String,
    pub bends: Vec<BendSpec>,
    pub panels_3d: Vec<FoldedPanel3D>,
    pub blank_area_mm2: f64,
    pub surface_area_mm2: f64,
    #[serde(default)]
    pub coaxial_rays: Vec<CoaxialRay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeSide {
    Right,
    Left,
    Top,
    Bottom,
}

impl EdgeSide {
    fn all() -> [EdgeSide; 4] {
        [EdgeSide::Right, EdgeSide::Top, EdgeSide::Left, EdgeSide::Bottom]
    }
}

#[derive(Clone, Debug)]
struct Panel2D {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    used_edges: [bool; 4],
    parent: Option<usize>,
    parent_bend_idx: Option<usize>,
    depth: usize,
    piercing_holes: Vec<PiercingHole>,
}

impl Panel2D {
    fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Self {
            x0,
            y0,
            x1,
            y1,
            used_edges: [false; 4],
            parent: None,
            parent_bend_idx: None,
            depth: 0,
            piercing_holes: Vec::new(),
        }
    }

    fn corners_ccw(&self) -> [[f64; 2]; 4] {
        [[self.x0, self.y0], [self.x1, self.y0], [self.x1, self.y1], [self.x0, self.y1]]
    }

    fn center(&self) -> [f64; 2] {
        [0.5 * (self.x0 + self.x1), 0.5 * (self.y0 + self.y1)]
    }

    fn width(&self) -> f64 {
        self.y1 - self.y0
    }

    fn length(&self) -> f64 {
        self.x1 - self.x0
    }
}

#[derive(Clone, Debug)]
struct Edge2D {
    a: [f64; 2],
    b: [f64; 2],
    mid: [f64; 2],
    dir: [f64; 2],
    out_normal: [f64; 2],
    len: f64,
}

#[derive(Clone, Debug)]
struct Rect2D {
    corners: [[f64; 2]; 4],
    edges: [Edge2D; 4],
    center: [f64; 2],
    axis_u: [f64; 2],
    axis_v: [f64; 2],
    len_u: f64,
    len_v: f64,
}

#[derive(Clone, Debug)]
struct TreeAdj {
    parent: usize,
    child: usize,
    bend_idx: usize,
    parent_edge: Edge2D,
    child_edge: Edge2D,
    dist_parent: f64,
    dist_child: f64,
}

pub fn gen_fold(id: &str, seed: u64, bend_count: usize) -> (ReverseFoldTask, ReverseFoldWitness) {
    let m = bend_count.clamp(1, 14);
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ ((m as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)));

    let t = (rng.gen_range(10..=26) as f64) / 10.0;
    let r = ((t * rng.gen_range(12..=22) as f64 / 10.0) * 10.0).round() / 10.0;
    let k = (rng.gen_range(33..=47) as f64) / 100.0;
    let rn = r + k * t;

    let w0 = rng.gen_range(34..=52) as f64;
    let h0 = rng.gen_range(34..=52) as f64;
    let mut panels: Vec<Panel2D> = Vec::with_capacity(m + 1);
    panels.push(Panel2D::new(-0.5 * w0, -0.5 * h0, 0.5 * w0, 0.5 * h0));

    let mut bends: Vec<BendSpec> = Vec::with_capacity(m);
    let mut adjs: Vec<TreeAdj> = Vec::with_capacity(m);

    let angle_choices: &[f64] = if m <= 2 { &[90.0] } else { &[42.0, 52.5, 63.0, 72.5, 90.0, 102.5, 112.0] };

    for i in 0..m {
        let mut added = false;
        for attempt in 0..64usize {
            let parent_idx = if i == 0 || (i < 4 && attempt < 24) {
                0
            } else if attempt < 40 {
                rng.gen_range(0..panels.len())
            } else {
                attempt % panels.len()
            };

            let free_edges: Vec<usize> = (0..4).filter(|&ei| !panels[parent_idx].used_edges[ei]).collect();
            if free_edges.is_empty() {
                continue;
            }
            let edge_idx = free_edges[rng.gen_range(0..free_edges.len())];
            let side = EdgeSide::all()[edge_idx];

            let mag = if attempt < 48 {
                angle_choices[rng.gen_range(0..angle_choices.len())]
            } else {
                if attempt % 2 == 0 { 63.0 } else { 90.0 }
            };
            let sign = if attempt < 40 {
                if rng.gen_bool(0.72) { 1.0 } else { -1.0 }
            } else if attempt % 2 == 0 {
                1.0
            } else {
                -1.0
            };
            let angle_deg = sign * mag;
            let ba = angle_deg.abs().to_radians() * rn;

            let p_ref = &panels[parent_idx];
            let span_len = match side {
                EdgeSide::Right | EdgeSide::Left => p_ref.y1 - p_ref.y0,
                EdgeSide::Top | EdgeSide::Bottom => p_ref.x1 - p_ref.x0,
            };
            let shrink = if attempt < 32 { rng.gen_range(0..=4) as f64 } else { 0.0 };
            let flange_span = (span_len - shrink).max(20.0).min(span_len);
            let flange_ext = rng.gen_range(24..=42) as f64;

            let (cx0, cy0, cx1, cy1, bp1, bp2, p_edge, c_edge) =
                place_child_panel(p_ref, side, ba, flange_span, flange_ext);

            let mut overlap_2d = false;
            for other in &panels {
                if rects_overlap_2d([cx0, cy0, cx1, cy1], [other.x0, other.y0, other.x1, other.y1], 1.5) {
                    overlap_2d = true;
                    break;
                }
            }
            if overlap_2d {
                continue;
            }
            let bx0 = bp1[0].min(bp2[0]) - 0.5 * ba;
            let by0 = bp1[1].min(bp2[1]) - 0.5 * ba;
            let bx1 = bp1[0].max(bp2[0]) + 0.5 * ba;
            let by1 = bp1[1].max(bp2[1]) + 0.5 * ba;
            let mut strip_overlap = false;
            for (oi, other) in panels.iter().enumerate() {
                if oi == parent_idx {
                    continue;
                }
                if rects_overlap_2d([bx0, by0, bx1, by1], [other.x0, other.y0, other.x1, other.y1], 0.5) {
                    strip_overlap = true;
                    break;
                }
            }
            if strip_overlap {
                continue;
            }

            let child_idx = panels.len();
            let mut child_panel = Panel2D::new(cx0, cy0, cx1, cy1);
            child_panel.parent = Some(parent_idx);
            child_panel.parent_bend_idx = Some(bends.len());
            child_panel.depth = panels[parent_idx].depth + 1;
            child_panel.used_edges[opposite_edge_idx(edge_idx)] = true;

            let cand_bend = BendSpec { p1: bp1, p2: bp2, angle_deg, inner_radius_mm: r, order: i + 1 };
            let cand_adj = TreeAdj {
                parent: parent_idx,
                child: child_idx,
                bend_idx: bends.len(),
                parent_edge: p_edge,
                child_edge: c_edge,
                dist_parent: 0.5 * ba,
                dist_child: 0.5 * ba,
            };

            panels[parent_idx].used_edges[edge_idx] = true;
            panels.push(child_panel);
            bends.push(cand_bend);
            adjs.push(cand_adj);

            let rects: Vec<Rect2D> = panels.iter().map(panel_to_rect2d).collect();
            let (ok_sweep, _) = check_sweep_collision_free(&rects, &adjs, &bends, t, r, k, 0);
            if ok_sweep {
                added = true;
                break;
            }
            adjs.pop();
            bends.pop();
            panels.pop();
            panels[parent_idx].used_edges[edge_idx] = false;
        }

        if !added {
            let parent_idx = (0..panels.len())
                .filter(|&pi| !panels[pi].used_edges[0])
                .max_by(|&a, &b| panels[a].x1.total_cmp(&panels[b].x1))
                .unwrap_or(0);
            let side = EdgeSide::Right;
            let angle_deg: f64 = if i % 2 == 0 { 45.0 } else { -45.0 };
            let ba = angle_deg.abs().to_radians() * rn;
            let span_len = (panels[parent_idx].y1 - panels[parent_idx].y0).max(20.0);
            let (cx0, cy0, cx1, cy1, bp1, bp2, p_edge, c_edge) =
                place_child_panel(&panels[parent_idx], side, ba, span_len, 28.0);
            let child_idx = panels.len();
            let mut child_panel = Panel2D::new(cx0, cy0, cx1, cy1);
            child_panel.parent = Some(parent_idx);
            child_panel.parent_bend_idx = Some(bends.len());
            child_panel.depth = panels[parent_idx].depth + 1;
            child_panel.used_edges[opposite_edge_idx(0)] = true;
            panels[parent_idx].used_edges[0] = true;
            panels.push(child_panel);
            bends.push(BendSpec { p1: bp1, p2: bp2, angle_deg, inner_radius_mm: r, order: i + 1 });
            adjs.push(TreeAdj {
                parent: parent_idx,
                child: child_idx,
                bend_idx: bends.len() - 1,
                parent_edge: p_edge,
                child_edge: c_edge,
                dist_parent: 0.5 * ba,
                dist_child: 0.5 * ba,
            });
        }
    }

    let rects: Vec<Rect2D> = panels.iter().map(panel_to_rect2d).collect();
    let mut panels_3d = fold_tree_from_rects(
        &rects,
        &adjs,
        &bends,
        FoldParams { thickness: t, inner_radius: r, k_factor: k, root_idx: 0 },
        None,
    );

    for (pi, p) in panels.iter().enumerate() {
        panels_3d[pi].parent_id = p.parent;
        panels_3d[pi].parent_bend_idx = p.parent_bend_idx;
    }

    let coaxial_rays = inject_coaxial_piercing_holes(&mut panels, &mut panels_3d, &adjs, &mut rng);

    let flat_dxf = emit_flat_dxf(&panels, &bends);

    let blank_area: f64 = panels
        .iter()
        .map(|p| {
            let rect = p.length() * p.width();
            let holes: f64 = p.piercing_holes.iter().map(|h| std::f64::consts::PI * h.major_r * h.minor_r).sum();
            (rect - holes).max(0.0)
        })
        .sum::<f64>()
        + bends
            .iter()
            .map(|b| {
                let len = norm2(sub2(b.p2, b.p1));
                len * b.angle_deg.abs().to_radians() * rn
            })
            .sum::<f64>();
    let surface_area = 2.0 * blank_area;

    let views = standard_four_views();
    let input_dxf = emit_four_view_hlr(&panels_3d, &views);

    let task = ReverseFoldTask {
        id: id.to_string(),
        bend_count: m,
        thickness_mm: t,
        inner_radius_mm: r,
        k_factor: k,
        views,
        input_dxf,
    };
    let witness = ReverseFoldWitness {
        flat_dxf,
        bends,
        panels_3d,
        blank_area_mm2: (blank_area * 100.0).round() / 100.0,
        surface_area_mm2: (surface_area * 100.0).round() / 100.0,
        coaxial_rays,
    };
    (task, witness)
}

fn opposite_edge_idx(ei: usize) -> usize {
    match ei {
        0 => 2,
        1 => 3,
        2 => 0,
        _ => 1,
    }
}

#[allow(clippy::type_complexity)]
fn place_child_panel(
    p: &Panel2D,
    side: EdgeSide,
    ba: f64,
    span: f64,
    ext: f64,
) -> (f64, f64, f64, f64, [f64; 2], [f64; 2], Edge2D, Edge2D) {
    let cx = 0.5 * (p.x0 + p.x1);
    let cy = 0.5 * (p.y0 + p.y1);
    let hs = 0.5 * span;

    match side {
        EdgeSide::Right => {
            let bx = p.x1 + 0.5 * ba;
            let x0 = p.x1 + ba;
            let x1 = x0 + ext;
            let y0 = cy - hs;
            let y1 = cy + hs;
            let p_edge = make_edge([p.x1, p.y0], [p.x1, p.y1]);
            let c_edge = make_edge([x0, y1], [x0, y0]);
            (x0, y0, x1, y1, [bx, y0], [bx, y1], p_edge, c_edge)
        }
        EdgeSide::Left => {
            let bx = p.x0 - 0.5 * ba;
            let x1 = p.x0 - ba;
            let x0 = x1 - ext;
            let y0 = cy - hs;
            let y1 = cy + hs;
            let p_edge = make_edge([p.x0, p.y1], [p.x0, p.y0]);
            let c_edge = make_edge([x1, y0], [x1, y1]);
            (x0, y0, x1, y1, [bx, y1], [bx, y0], p_edge, c_edge)
        }
        EdgeSide::Top => {
            let by = p.y1 + 0.5 * ba;
            let y0 = p.y1 + ba;
            let y1 = y0 + ext;
            let x0 = cx - hs;
            let x1 = cx + hs;
            let p_edge = make_edge([p.x1, p.y1], [p.x0, p.y1]);
            let c_edge = make_edge([x0, y0], [x1, y0]);
            (x0, y0, x1, y1, [x0, by], [x1, by], p_edge, c_edge)
        }
        EdgeSide::Bottom => {
            let by = p.y0 - 0.5 * ba;
            let y1 = p.y0 - ba;
            let y0 = y1 - ext;
            let x0 = cx - hs;
            let x1 = cx + hs;
            let p_edge = make_edge([p.x0, p.y0], [p.x1, p.y0]);
            let c_edge = make_edge([x1, y1], [x0, y1]);
            (x0, y0, x1, y1, [x1, by], [x0, by], p_edge, c_edge)
        }
    }
}

fn rects_overlap_2d(a: [f64; 4], b: [f64; 4], margin: f64) -> bool {
    !(a[2] + margin <= b[0] || b[2] + margin <= a[0] || a[3] + margin <= b[1] || b[3] + margin <= a[1])
}

fn make_edge(a: [f64; 2], b: [f64; 2]) -> Edge2D {
    let d = sub2(b, a);
    let len = norm2(d);
    let dir = if len > 1e-12 { [d[0] / len, d[1] / len] } else { [1.0, 0.0] };
    let out_normal = [dir[1], -dir[0]];
    Edge2D { a, b, mid: [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])], dir, out_normal, len }
}

fn panel_to_rect2d(p: &Panel2D) -> Rect2D {
    let c = p.corners_ccw();
    let edges = [make_edge(c[0], c[1]), make_edge(c[1], c[2]), make_edge(c[2], c[3]), make_edge(c[3], c[0])];
    Rect2D {
        corners: c,
        edges,
        center: p.center(),
        axis_u: [1.0, 0.0],
        axis_v: [0.0, 1.0],
        len_u: p.length(),
        len_v: p.width(),
    }
}

#[derive(Clone, Debug)]
struct PanelMap2Dto3D {
    anchor_2d: [f64; 2],
    u_2d: [f64; 2],
    v_2d: [f64; 2],
    origin_3d: [f64; 3],
    ax_3d: [f64; 3],
    ay_3d: [f64; 3],
    az_3d: [f64; 3],
}

impl PanelMap2Dto3D {
    fn map_pt(&self, q2: [f64; 2], lz: f64) -> [f64; 3] {
        let dq = sub2(q2, self.anchor_2d);
        let lx = dot2(dq, self.u_2d);
        let ly = dot2(dq, self.v_2d);
        [
            self.origin_3d[0] + lx * self.ax_3d[0] + ly * self.ay_3d[0] + lz * self.az_3d[0],
            self.origin_3d[1] + lx * self.ax_3d[1] + ly * self.ay_3d[1] + lz * self.az_3d[1],
            self.origin_3d[2] + lx * self.ax_3d[2] + ly * self.ay_3d[2] + lz * self.az_3d[2],
        ]
    }

    fn map_vec2(&self, vec2: [f64; 2]) -> [f64; 3] {
        let lx = dot2(vec2, self.u_2d);
        let ly = dot2(vec2, self.v_2d);
        [
            lx * self.ax_3d[0] + ly * self.ay_3d[0],
            lx * self.ax_3d[1] + ly * self.ay_3d[1],
            lx * self.ax_3d[2] + ly * self.ay_3d[2],
        ]
    }

    fn unmap_vec3_to_2d(&self, v3: [f64; 3]) -> [f64; 2] {
        let lx = dot3(v3, self.ax_3d);
        let ly = dot3(v3, self.ay_3d);
        [lx * self.u_2d[0] + ly * self.v_2d[0], lx * self.u_2d[1] + ly * self.v_2d[1]]
    }

    fn unmap_pt_to_2d(&self, p3: [f64; 3]) -> [f64; 2] {
        let rel = sub3(p3, self.origin_3d);
        let d2 = self.unmap_vec3_to_2d(rel);
        [self.anchor_2d[0] + d2[0], self.anchor_2d[1] + d2[1]]
    }
}

#[derive(Clone, Copy, Debug)]
struct FoldParams {
    thickness: f64,
    inner_radius: f64,
    k_factor: f64,
    root_idx: usize,
}

fn fold_tree_with_maps(
    rects: &[Rect2D],
    adjs: &[TreeAdj],
    bends: &[BendSpec],
    params: FoldParams,
    step_scales: Option<&[f64]>,
) -> (Vec<FoldedPanel3D>, Vec<PanelMap2Dto3D>) {
    let t = params.thickness;
    let r = params.inner_radius;
    let k = params.k_factor;
    let root_idx = params.root_idx;
    let n = rects.len();
    let rn = r + k * t;

    let mut graph: Vec<Vec<(usize, usize, bool)>> = vec![Vec::new(); n];
    for (ai, adj) in adjs.iter().enumerate() {
        graph[adj.parent].push((adj.child, ai, true));
        graph[adj.child].push((adj.parent, ai, false));
    }

    let mut maps: Vec<Option<PanelMap2Dto3D>> = vec![None; n];
    let root_r = &rects[root_idx];
    maps[root_idx] = Some(PanelMap2Dto3D {
        anchor_2d: root_r.center,
        u_2d: root_r.axis_u,
        v_2d: root_r.axis_v,
        origin_3d: [0.0, 0.0, 0.0],
        ax_3d: [1.0, 0.0, 0.0],
        ay_3d: [0.0, 1.0, 0.0],
        az_3d: [0.0, 0.0, 1.0],
    });

    let mut queue = VecDeque::new();
    queue.push_back(root_idx);
    let mut visited = vec![false; n];
    visited[root_idx] = true;

    while let Some(u_idx) = queue.pop_front() {
        let Some(u_map) = maps[u_idx].clone() else {
            continue;
        };
        for &(v_idx, ai, forward) in &graph[u_idx] {
            if visited[v_idx] {
                continue;
            }
            visited[v_idx] = true;
            let adj = &adjs[ai];
            let bend = &bends[adj.bend_idx];

            let (src_edge, _dst_edge, d_src, d_dst) = if forward {
                (&adj.parent_edge, &adj.child_edge, adj.dist_parent, adj.dist_child)
            } else {
                (&adj.child_edge, &adj.parent_edge, adj.dist_child, adj.dist_parent)
            };

            let u_out = src_edge.out_normal;
            let t_edge = [-u_out[1], u_out[0]];

            let b_mid = [0.5 * (bend.p1[0] + bend.p2[0]), 0.5 * (bend.p1[1] + bend.p2[1])];
            let p_src_2d = [b_mid[0] - d_src * u_out[0], b_mid[1] - d_src * u_out[1]];
            let p_dst_2d = [b_mid[0] + d_dst * u_out[0], b_mid[1] + d_dst * u_out[1]];

            let p_start_3d = u_map.map_pt(p_src_2d, 0.0);
            let bx = unit3(u_map.map_vec2(u_out));
            let _by = unit3(u_map.map_vec2(t_edge));
            let bz = u_map.az_3d;

            let scale = step_scales.and_then(|s| s.get(adj.bend_idx)).copied().unwrap_or(1.0).clamp(0.0, 1.0);

            let full_alpha = bend.angle_deg.to_radians();
            let ba_full = full_alpha.abs() * rn;
            let eff_alpha = full_alpha * scale;
            let mag = eff_alpha.abs();
            let s_alpha = if full_alpha >= 0.0 { 1.0 } else { -1.0 };

            let partial_flat = 0.5 * (1.0 - scale) * ba_full;
            let slack_src = (d_src - 0.5 * ba_full) + partial_flat;
            let slack_dst = (d_dst - 0.5 * ba_full) + partial_flat;

            let arc_start = [
                p_start_3d[0] + slack_src * bx[0],
                p_start_3d[1] + slack_src * bx[1],
                p_start_3d[2] + slack_src * bx[2],
            ];

            let (arc_end, new_bx, new_bz) = if mag < 1e-12 {
                (arc_start, bx, bz)
            } else {
                let c_x = arc_start[0] + s_alpha * rn * bz[0];
                let c_y = arc_start[1] + s_alpha * rn * bz[1];
                let c_z = arc_start[2] + s_alpha * rn * bz[2];
                let ca = mag.cos();
                let sa = mag.sin();
                let nbx = unit3([
                    bx[0] * ca + s_alpha * bz[0] * sa,
                    bx[1] * ca + s_alpha * bz[1] * sa,
                    bx[2] * ca + s_alpha * bz[2] * sa,
                ]);
                let nbz = unit3([
                    bz[0] * ca - s_alpha * bx[0] * sa,
                    bz[1] * ca - s_alpha * bx[1] * sa,
                    bz[2] * ca - s_alpha * bx[2] * sa,
                ]);
                let end = [c_x - s_alpha * rn * nbz[0], c_y - s_alpha * rn * nbz[1], c_z - s_alpha * rn * nbz[2]];
                (end, nbx, nbz)
            };
            let new_by = unit3(cross3(new_bz, new_bx));

            let p_dst_3d = [
                arc_end[0] + slack_dst * new_bx[0],
                arc_end[1] + slack_dst * new_bx[1],
                arc_end[2] + slack_dst * new_bx[2],
            ];

            maps[v_idx] = Some(PanelMap2Dto3D {
                anchor_2d: p_dst_2d,
                u_2d: u_out,
                v_2d: t_edge,
                origin_3d: p_dst_3d,
                ax_3d: new_bx,
                ay_3d: new_by,
                az_3d: new_bz,
            });
            queue.push_back(v_idx);
        }
    }

    let mut out = Vec::with_capacity(n);
    for (i, r2) in rects.iter().enumerate() {
        let m = maps[i].clone().unwrap_or(PanelMap2Dto3D {
            anchor_2d: r2.center,
            u_2d: r2.axis_u,
            v_2d: r2.axis_v,
            origin_3d: [0.0, 0.0, 0.0],
            ax_3d: [1.0, 0.0, 0.0],
            ay_3d: [0.0, 1.0, 0.0],
            az_3d: [0.0, 0.0, 1.0],
        });
        let center_3d = m.map_pt(r2.center, 0.0);
        let fx = unit3(m.map_vec2(r2.axis_u));
        let fy = unit3(m.map_vec2(r2.axis_v));
        let fz = unit3(m.az_3d);
        let corners_top = [
            m.map_pt(r2.corners[0], 0.5 * t),
            m.map_pt(r2.corners[1], 0.5 * t),
            m.map_pt(r2.corners[2], 0.5 * t),
            m.map_pt(r2.corners[3], 0.5 * t),
        ];
        let corners_bot = [
            m.map_pt(r2.corners[0], -0.5 * t),
            m.map_pt(r2.corners[1], -0.5 * t),
            m.map_pt(r2.corners[2], -0.5 * t),
            m.map_pt(r2.corners[3], -0.5 * t),
        ];
        out.push(FoldedPanel3D {
            id: i,
            parent_id: None,
            parent_bend_idx: None,
            frame_origin: center_3d,
            frame_x: fx,
            frame_y: fy,
            frame_z: fz,
            width: r2.len_v,
            length: r2.len_u,
            corners_top,
            corners_bot,
            hole_center_3d: None,
            hole_radius_mm: 0.0,
            piercing_holes: Vec::new(),
        });
    }

    let final_maps: Vec<PanelMap2Dto3D> = maps
        .into_iter()
        .enumerate()
        .map(|(i, om)| {
            om.unwrap_or_else(|| PanelMap2Dto3D {
                anchor_2d: rects[i].center,
                u_2d: rects[i].axis_u,
                v_2d: rects[i].axis_v,
                origin_3d: [0.0, 0.0, 0.0],
                ax_3d: [1.0, 0.0, 0.0],
                ay_3d: [0.0, 1.0, 0.0],
                az_3d: [0.0, 0.0, 1.0],
            })
        })
        .collect();
    (out, final_maps)
}

fn fold_tree_from_rects(
    rects: &[Rect2D],
    adjs: &[TreeAdj],
    bends: &[BendSpec],
    params: FoldParams,
    step_scales: Option<&[f64]>,
) -> Vec<FoldedPanel3D> {
    fold_tree_with_maps(rects, adjs, bends, params, step_scales).0
}

fn inject_coaxial_piercing_holes(
    panels: &mut [Panel2D],
    panels_3d: &mut [FoldedPanel3D],
    adjs: &[TreeAdj],
    rng: &mut ChaCha8Rng,
) -> Vec<CoaxialRay> {
    let n = panels.len();
    let rects: Vec<Rect2D> = panels.iter().map(panel_to_rect2d).collect();
    let is_adj = |i: usize, j: usize| -> bool {
        adjs.iter().any(|a| (a.parent == i && a.child == j) || (a.parent == j && a.child == i))
    };

    let maps: Vec<PanelMap2Dto3D> = panels_3d
        .iter()
        .enumerate()
        .map(|(i, p3)| PanelMap2Dto3D {
            anchor_2d: rects[i].center,
            u_2d: [1.0, 0.0],
            v_2d: [0.0, 1.0],
            origin_3d: p3.frame_origin,
            ax_3d: p3.frame_x,
            ay_3d: p3.frame_y,
            az_3d: p3.frame_z,
        })
        .collect();

    let mut rays = Vec::new();
    struct BestRay {
        hits: Vec<(usize, PiercingHole)>,
        origin: [f64; 3],
        dir: [f64; 3],
        radius: f64,
    }
    let mut best_ray: Option<BestRay> = None;

    let mut candidates = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            if !is_adj(i, j) {
                candidates.push((i, j));
            }
        }
    }

    for &(i, j) in &candidates {
        let radius = (rng.gen_range(22..=38) as f64) / 10.0;
        let p_a = panels_3d[i].frame_origin;
        let p_b = panels_3d[j].frame_origin;
        let skew_a = [
            p_a[0] + 0.08 * panels_3d[i].length * panels_3d[i].frame_x[0],
            p_a[1] + 0.08 * panels_3d[i].length * panels_3d[i].frame_x[1],
            p_a[2] + 0.08 * panels_3d[i].length * panels_3d[i].frame_x[2],
        ];
        let skew_b = [
            p_b[0] - 0.08 * panels_3d[j].length * panels_3d[j].frame_x[0],
            p_b[1] - 0.08 * panels_3d[j].length * panels_3d[j].frame_x[1],
            p_b[2] - 0.08 * panels_3d[j].length * panels_3d[j].frame_x[2],
        ];
        let dvec = sub3(skew_b, skew_a);
        if norm3(dvec) < 5.0 {
            continue;
        }
        let ray_dir = unit3(dvec);
        let hits = trace_cylinder_hits(panels, panels_3d, &maps, skew_a, ray_dir, radius);
        if hits.len() >= 2 {
            let mut has_non_adj = false;
            for a in 0..hits.len() {
                for b in (a + 1)..hits.len() {
                    if !is_adj(hits[a].0, hits[b].0) {
                        has_non_adj = true;
                        break;
                    }
                }
            }
            if has_non_adj {
                best_ray = Some(BestRay { hits, origin: skew_a, dir: ray_dir, radius });
                break;
            }
        }
    }

    if let Some(BestRay { hits, origin, dir, radius }) = best_ray {
        let mut pierced = Vec::with_capacity(hits.len());
        for (pi, hole) in hits {
            pierced.push(pi);
            if panels_3d[pi].hole_center_3d.is_none() {
                panels_3d[pi].hole_center_3d = Some(hole.center_3d);
                panels_3d[pi].hole_radius_mm = hole.radius_mm;
            }
            panels_3d[pi].piercing_holes.push(hole.clone());
            panels[pi].piercing_holes.push(hole);
        }
        rays.push(CoaxialRay { id: 1, origin, dir, radius_mm: radius, pierced_panels: pierced });
    } else if !panels.is_empty() {
        let radius = (rng.gen_range(35..=55) as f64) / 10.0;
        let c2 = panels[0].center();
        let c3 = panels_3d[0].frame_origin;
        let hole = PiercingHole {
            ray_id: 1,
            center_3d: c3,
            axis_3d: panels_3d[0].frame_z,
            radius_mm: radius,
            center_2d: c2,
            major_r: radius,
            minor_r: radius,
            angle_rad: 0.0,
        };
        panels_3d[0].hole_center_3d = Some(c3);
        panels_3d[0].hole_radius_mm = radius;
        panels_3d[0].piercing_holes.push(hole.clone());
        panels[0].piercing_holes.push(hole);
        rays.push(CoaxialRay {
            id: 1,
            origin: c3,
            dir: panels_3d[0].frame_z,
            radius_mm: radius,
            pierced_panels: vec![0],
        });
    }

    rays
}

fn trace_cylinder_hits(
    panels: &[Panel2D],
    panels_3d: &[FoldedPanel3D],
    maps: &[PanelMap2Dto3D],
    ray_origin: [f64; 3],
    ray_dir: [f64; 3],
    radius: f64,
) -> Vec<(usize, PiercingHole)> {
    let mut hits = Vec::new();
    for (pi, p3) in panels_3d.iter().enumerate() {
        let cn = dot3(ray_dir, p3.frame_z);
        if cn.abs() < 0.40 {
            continue;
        }
        let t_hit = dot3(sub3(p3.frame_origin, ray_origin), p3.frame_z) / cn;
        let hit_3d = [
            ray_origin[0] + t_hit * ray_dir[0],
            ray_origin[1] + t_hit * ray_dir[1],
            ray_origin[2] + t_hit * ray_dir[2],
        ];
        let major_r = radius / cn.abs();
        let minor_r = radius;
        let c2 = maps[pi].unmap_pt_to_2d(hit_3d);
        let p = &panels[pi];
        let margin = major_r + 2.0;
        if c2[0] <= p.x0 + margin || c2[0] >= p.x1 - margin || c2[1] <= p.y0 + margin || c2[1] >= p.y1 - margin {
            continue;
        }
        let d_proj = sub3(ray_dir, [cn * p3.frame_z[0], cn * p3.frame_z[1], cn * p3.frame_z[2]]);
        let angle_rad = if norm3(d_proj) > 1e-6 {
            let maj_2d = maps[pi].unmap_vec3_to_2d(unit3(d_proj));
            maj_2d[1].atan2(maj_2d[0])
        } else {
            0.0
        };
        hits.push((
            pi,
            PiercingHole {
                ray_id: 1,
                center_3d: hit_3d,
                axis_3d: ray_dir,
                radius_mm: radius,
                center_2d: c2,
                major_r,
                minor_r,
                angle_rad,
            },
        ));
    }
    hits
}

fn obb_overlap_3d(a: &FoldedPanel3D, b: &FoldedPanel3D, thickness: f64, shrink_eps: f64) -> bool {
    let ca = a.frame_origin;
    let cb = b.frame_origin;
    let ua = [a.frame_x, a.frame_y, a.frame_z];
    let ub = [b.frame_x, b.frame_y, b.frame_z];
    let ha = [
        (0.5 * a.length - shrink_eps).max(0.01),
        (0.5 * a.width - shrink_eps).max(0.01),
        (0.5 * thickness - shrink_eps).max(0.01),
    ];
    let hb = [
        (0.5 * b.length - shrink_eps).max(0.01),
        (0.5 * b.width - shrink_eps).max(0.01),
        (0.5 * thickness - shrink_eps).max(0.01),
    ];
    let t_vec = sub3(cb, ca);

    let proj_radius = |axes: &[[f64; 3]; 3], half: &[f64; 3], axis: [f64; 3]| -> f64 {
        half[0] * dot3(axes[0], axis).abs() + half[1] * dot3(axes[1], axis).abs() + half[2] * dot3(axes[2], axis).abs()
    };

    for &ax in &ua {
        if dot3(t_vec, ax).abs() > proj_radius(&ua, &ha, ax) + proj_radius(&ub, &hb, ax) {
            return false;
        }
    }
    for &ax in &ub {
        if dot3(t_vec, ax).abs() > proj_radius(&ua, &ha, ax) + proj_radius(&ub, &hb, ax) {
            return false;
        }
    }
    for &aa in &ua {
        for &bb in &ub {
            let c = cross3(aa, bb);
            let ln = norm3(c);
            if ln < 1e-6 {
                continue;
            }
            let ax = [c[0] / ln, c[1] / ln, c[2] / ln];
            if dot3(t_vec, ax).abs() > proj_radius(&ua, &ha, ax) + proj_radius(&ub, &hb, ax) {
                return false;
            }
        }
    }
    true
}

fn check_sweep_collision_free(
    rects: &[Rect2D],
    adjs: &[TreeAdj],
    bends: &[BendSpec],
    t: f64,
    r: f64,
    k: f64,
    root_idx: usize,
) -> (bool, Option<String>) {
    let m = bends.len();
    let mut seq: Vec<usize> = (0..m).collect();
    seq.sort_by_key(|&bi| bends[bi].order);

    let mut is_adj = vec![vec![false; rects.len()]; rects.len()];
    for a in adjs {
        is_adj[a.parent][a.child] = true;
        is_adj[a.child][a.parent] = true;
    }

    let params = FoldParams { thickness: t, inner_radius: r, k_factor: k, root_idx };
    let mut scales = vec![0.0; m];
    for (step_pos, &bend_idx) in seq.iter().enumerate() {
        for &tau in &[0.25_f64, 0.5, 0.75, 1.0] {
            scales[bend_idx] = tau;
            let folded = fold_tree_from_rects(rects, adjs, bends, params, Some(&scales));
            for i in 0..folded.len() {
                for j in (i + 1)..folded.len() {
                    if is_adj[i][j] {
                        continue;
                    }
                    if obb_overlap_3d(&folded[i], &folded[j], t, 0.05) {
                        return (
                            false,
                            Some(format!(
                                "3D panel collision between {i} and {j} at step {} (tau={tau:.2})",
                                step_pos + 1
                            )),
                        );
                    }
                }
            }
        }
        scales[bend_idx] = 1.0;
    }
    (true, None)
}

fn emit_flat_dxf(panels: &[Panel2D], bends: &[BendSpec]) -> String {
    let mut segs = Vec::new();
    for p in panels {
        let pts = p.corners_ccw();
        for k in 0..4 {
            segs.push(Seg2D {
                a: pts[k],
                b: pts[(k + 1) % 4],
                layer: "CUT_OUTER".to_string(),
                linetype: LinetypeClass::Solid,
                visible: true,
            });
        }
        for h in &p.piercing_holes {
            let n = 32usize;
            let ca = h.angle_rad.cos();
            let sa = h.angle_rad.sin();
            for k in 0..n {
                let t0 = std::f64::consts::TAU * (k as f64 / n as f64);
                let t1 = std::f64::consts::TAU * ((k + 1) as f64 / n as f64);
                let lx0 = h.major_r * t0.cos();
                let ly0 = h.minor_r * t0.sin();
                let lx1 = h.major_r * t1.cos();
                let ly1 = h.minor_r * t1.sin();
                segs.push(Seg2D {
                    a: [h.center_2d[0] + lx0 * ca - ly0 * sa, h.center_2d[1] + lx0 * sa + ly0 * ca],
                    b: [h.center_2d[0] + lx1 * ca - ly1 * sa, h.center_2d[1] + lx1 * sa + ly1 * ca],
                    layer: "CUT_INNER".to_string(),
                    linetype: LinetypeClass::Solid,
                    visible: true,
                });
            }
        }
    }
    for b in bends {
        segs.push(Seg2D {
            a: b.p1,
            b: b.p2,
            layer: "BEND".to_string(),
            linetype: LinetypeClass::DashDot,
            visible: true,
        });
    }
    write_dxf_2d(&segs, &[])
}

fn standard_four_views() -> Vec<ViewCamera> {
    let aux_d = unit3([3.0, 5.0, 7.0]);
    let aux_u = unit3(cross3([0.0, 0.0, 1.0], aux_d));
    let aux_v = unit3(cross3(aux_d, aux_u));
    vec![
        ViewCamera {
            name: "FRONT".into(),
            origin: [100.0, 200.0],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 0.0, 1.0],
            d: [0.0, -1.0, 0.0],
        },
        ViewCamera {
            name: "TOP".into(),
            origin: [100.0, 80.0],
            u: [1.0, 0.0, 0.0],
            v: [0.0, 1.0, 0.0],
            d: [0.0, 0.0, -1.0],
        },
        ViewCamera {
            name: "LEFT".into(),
            origin: [260.0, 200.0],
            u: [0.0, -1.0, 0.0],
            v: [0.0, 0.0, 1.0],
            d: [1.0, 0.0, 0.0],
        },
        ViewCamera { name: "AUX-A".into(), origin: [260.0, 80.0], u: aux_u, v: aux_v, d: aux_d },
    ]
}

fn emit_four_view_hlr(panels: &[FoldedPanel3D], views: &[ViewCamera]) -> String {
    let mut segs = Vec::new();
    for cam in views {
        let proj = |p: [f64; 3]| -> [f64; 2] { [cam.origin[0] + dot3(p, cam.u), cam.origin[1] + dot3(p, cam.v)] };
        for p in panels {
            let facing = dot3(p.frame_z, cam.d) <= 0.0;
            let (front_c, back_c) =
                if facing { (&p.corners_top, &p.corners_bot) } else { (&p.corners_bot, &p.corners_top) };
            for k in 0..4 {
                segs.push(Seg2D {
                    a: proj(front_c[k]),
                    b: proj(front_c[(k + 1) % 4]),
                    layer: "VISIBLE".to_string(),
                    linetype: LinetypeClass::Solid,
                    visible: true,
                });
                segs.push(Seg2D {
                    a: proj(back_c[k]),
                    b: proj(back_c[(k + 1) % 4]),
                    layer: "HIDDEN".to_string(),
                    linetype: LinetypeClass::Dashed,
                    visible: true,
                });
                segs.push(Seg2D {
                    a: proj(front_c[k]),
                    b: proj(back_c[k]),
                    layer: "VISIBLE".to_string(),
                    linetype: LinetypeClass::Solid,
                    visible: true,
                });
            }
            for h in &p.piercing_holes {
                let cn = dot3(h.axis_3d, p.frame_z);
                let d_proj = sub3(h.axis_3d, [cn * p.frame_z[0], cn * p.frame_z[1], cn * p.frame_z[2]]);
                let u_maj = if norm3(d_proj) > 1e-6 { unit3(d_proj) } else { p.frame_x };
                let u_min = unit3(cross3(p.frame_z, u_maj));
                let n_seg = 16usize;
                for k in 0..n_seg {
                    let t0 = std::f64::consts::TAU * (k as f64 / n_seg as f64);
                    let t1 = std::f64::consts::TAU * ((k + 1) as f64 / n_seg as f64);
                    let q0 = [
                        h.center_3d[0] + h.major_r * t0.cos() * u_maj[0] + h.minor_r * t0.sin() * u_min[0],
                        h.center_3d[1] + h.major_r * t0.cos() * u_maj[1] + h.minor_r * t0.sin() * u_min[1],
                        h.center_3d[2] + h.major_r * t0.cos() * u_maj[2] + h.minor_r * t0.sin() * u_min[2],
                    ];
                    let q1 = [
                        h.center_3d[0] + h.major_r * t1.cos() * u_maj[0] + h.minor_r * t1.sin() * u_min[0],
                        h.center_3d[1] + h.major_r * t1.cos() * u_maj[1] + h.minor_r * t1.sin() * u_min[1],
                        h.center_3d[2] + h.major_r * t1.cos() * u_maj[2] + h.minor_r * t1.sin() * u_min[2],
                    ];
                    segs.push(Seg2D {
                        a: proj(q0),
                        b: proj(q1),
                        layer: if facing { "VISIBLE" } else { "HIDDEN" }.to_string(),
                        linetype: if facing { LinetypeClass::Solid } else { LinetypeClass::Dashed },
                        visible: true,
                    });
                }
            }
        }
    }
    write_dxf_2d(&segs, &[])
}

const FIT_MM: f64 = 0.05;
const HALF: f64 = 0.55;

pub fn grade_fold(
    flat: &[u8],
    bends: &[BendSpec],
    task: &ReverseFoldTask,
    witness: &ReverseFoldWitness,
    limits: &Limits,
) -> Result<Verdict> {
    let mut notes = Vec::new();
    let ir = ingest_dxf_bytes("flat.dxf", flat, limits)?;
    if !ir.insunits_mm {
        return Ok(Verdict::zero("flat.dxf is not in millimetres"));
    }
    let on = |layer: &str| -> Vec<&Seg2D> { ir.segs.iter().filter(|s| s.layer == layer).collect() };
    let (bend_segs, outer, inner) = (on("BEND"), on("CUT_OUTER"), on("CUT_INNER"));
    let m = task.bend_count;
    if outer.len() > 40 * (m + 1) || inner.len() > 200_000 {
        return Ok(Verdict::zero(format!(
            "flat.dxf has {} lines on CUT_OUTER and {} on CUT_INNER, far too many",
            outer.len(),
            inner.len()
        )));
    }
    if bends.len() != m || bend_segs.len() != m {
        return Ok(Verdict::zero(format!(
            "{} bends in bends.json and {} bend lines, the part has {m}",
            bends.len(),
            bend_segs.len()
        )));
    }
    let rects = match extract_panel_rects(&outer) {
        Ok(r) => r,
        Err(e) => return Ok(Verdict::zero(e)),
    };
    if rects.len() != m + 1 {
        return Ok(Verdict::zero(format!("{} closed panels, the part has {}", rects.len(), m + 1)));
    }
    let table = bend_table_share(bends, &bend_segs, task, &mut notes);
    let rn = task.inner_radius_mm + task.k_factor * task.thickness_mm;
    let mut adjs = Vec::with_capacity(m);
    for (i, b) in bends.iter().enumerate() {
        let allowance = b.angle_deg.abs().to_radians() * rn;
        match match_bend_to_panels(i, b, allowance, &rects) {
            Ok(adj) => adjs.push(adj),
            Err(e) => return Ok(Verdict::zero(e)),
        }
    }
    if !verify_tree_topology(rects.len(), &adjs).0 {
        return Ok(Verdict::zero("the panels do not form one tree"));
    }
    let (clear, hit) =
        check_sweep_collision_free(&rects, &adjs, bends, task.thickness_mm, task.inner_radius_mm, task.k_factor, 0);
    if !clear {
        return Ok(Verdict::zero(hit.unwrap_or_else(|| "the part hits itself while folding".into())));
    }
    let (folded, maps) = fold_tree_with_maps(
        &rects,
        &adjs,
        bends,
        FoldParams {
            thickness: task.thickness_mm,
            inner_radius: task.inner_radius_mm,
            k_factor: task.k_factor,
            root_idx: 0,
        },
        None,
    );
    let (placed, xform) = best_pose(&folded, &witness.panels_3d, &PROPER);
    let (mirrored, _) = best_pose(&folded, &witness.panels_3d, &MIRROR);
    let matched = count(&placed);
    if count(&mirrored) > matched {
        return Ok(Verdict::zero("the part is folded as its mirror image"));
    }
    let panels = matched as f64 / witness.panels_3d.len().max(folded.len()) as f64;
    if matched < witness.panels_3d.len() {
        let away: Vec<String> = folded
            .iter()
            .zip(&placed)
            .filter(|(_, placed)| !**placed)
            .take(3)
            .map(|(p, _)| format!("{} x {}", plain(p.length), plain(p.width)))
            .collect();
        notes.push(format!(
            "{matched} of {} panels end in the right place, not the ones of {} mm",
            witness.panels_3d.len(),
            away.join(", ")
        ));
    }
    if panels < HALF {
        return Ok(Verdict::new(0.0, notes));
    }
    let holes = extract_inner_holes(&inner, &rects, &maps);
    let loose = loops_outside(&inner, &rects);
    let hole_share = hole_share(&holes, loose, witness, xform, &mut notes);
    Ok(Verdict::new(0.6 * panels + 0.25 * hole_share + 0.15 * table, notes))
}

fn bend_table_share(bends: &[BendSpec], lines: &[&Seg2D], task: &ReverseFoldTask, notes: &mut Vec<String>) -> f64 {
    let mut orders: Vec<usize> = bends.iter().map(|b| b.order).collect();
    orders.sort_unstable();
    let ordered = orders.iter().enumerate().all(|(i, o)| *o == i + 1);
    let mut used = vec![false; lines.len()];
    let mut bad = Vec::new();
    for (row, b) in bends.iter().enumerate() {
        let line = lines.iter().enumerate().position(|(i, s)| {
            let same = norm2(sub2(s.a, b.p1)) + norm2(sub2(s.b, b.p2));
            let swapped = norm2(sub2(s.a, b.p2)) + norm2(sub2(s.b, b.p1));
            !used[i] && same.min(swapped) <= 1e-2
        });
        if let Some(i) = line {
            used[i] = true;
        }
        let radius = (b.inner_radius_mm - task.inner_radius_mm).abs() <= 1e-3;
        let angle = b.angle_deg.abs() > 1e-3 && b.angle_deg.abs() < 175.0;
        let checks =
            [(line.is_some(), "p1 and p2 are on no BEND line"), (radius, "wrong radius"), (angle, "no real angle")];
        let faults: Vec<&str> = checks.iter().filter(|c| !c.0).map(|c| c.1).collect();
        if !faults.is_empty() {
            bad.push(format!("row {} of bends.json: {}", row + 1, faults.join(", ")));
        }
    }
    let good = bends.len() - bad.len();
    notes.extend(bad.into_iter().take(5));
    if !ordered {
        notes.push(format!("order in bends.json does not count from 1 to {}", bends.len()));
    }
    let share = good as f64 / bends.len().max(1) as f64;
    if ordered { share } else { 0.5 * share }
}

fn hole_share(
    holes: &[ExtractedHole],
    loose: usize,
    witness: &ReverseFoldWitness,
    (rot, from, to): RigidXform,
    notes: &mut Vec<String>,
) -> f64 {
    let wanted: Vec<&PiercingHole> = witness.panels_3d.iter().flat_map(|p| p.piercing_holes.iter()).collect();
    let total = wanted.len().max(holes.len() + loose);
    if total == 0 {
        return 1.0;
    }
    let mut used = vec![false; holes.len()];
    let mut missing = Vec::new();
    let mut good = 0;
    for w in &wanted {
        let hit = holes.iter().enumerate().position(|(i, h)| {
            !used[i]
                && norm3(sub3(apply_rigid(h.center_3d, rot, from, to), w.center_3d)) <= FIT_MM
                && (h.major_r - w.major_r).abs() <= 0.15
                && (h.minor_r - w.minor_r).abs() <= 0.15
        });
        if let Some(i) = hit {
            used[i] = true;
            good += 1;
        } else {
            let c = w.center_3d;
            missing.push(format!("{} mm at ({:.1}, {:.1}, {:.1})", plain(2.0 * w.major_r), c[0], c[1], c[2]));
        }
    }
    if good < total {
        let drawn = holes.len() + loose;
        let mut note = format!("{good} of {} holes are right, {drawn} drawn", wanted.len());
        if !missing.is_empty() {
            missing.truncate(3);
            note += &format!(", not the ones of {}", missing.join(", "));
        }
        notes.push(note);
    }
    good as f64 / total as f64
}

fn loops_outside(inner: &[&Seg2D], rects: &[Rect2D]) -> usize {
    inner.iter().filter(|s| !rects.iter().any(|r| point_in_rect2d(s.midpoint(), r))).count()
}

type Signs = [[[f64; 3]; 3]; 8];

const PROPER: Signs = [
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
    [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
];

const MIRROR: Signs = [
    [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]],
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
    [[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
];

fn corners(p: &FoldedPanel3D) -> Vec<[f64; 3]> {
    p.corners_top.into_iter().chain(p.corners_bot).collect()
}

fn count(placed: &[bool]) -> usize {
    placed.iter().filter(|p| **p).count()
}

fn best_pose(drawn: &[FoldedPanel3D], wanted: &[FoldedPanel3D], signs: &Signs) -> (Vec<bool>, RigidXform) {
    let goal: Vec<Vec<[f64; 3]>> = wanted.iter().map(corners).collect();
    let still = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut best = (vec![false; drawn.len()], (still, [0.0; 3], [0.0; 3]));
    let mut most = 0;
    for anchor in wanted {
        let to = frame_cols(anchor.frame_x, anchor.frame_y, anchor.frame_z);
        for p in drawn {
            let near = |a: f64, b: f64| (a - b).abs() <= 0.1;
            let same = near(p.length, anchor.length) && near(p.width, anchor.width);
            let turned = near(p.length, anchor.width) && near(p.width, anchor.length);
            if !same && !turned {
                continue;
            }
            let from = transpose3(frame_cols(p.frame_x, p.frame_y, p.frame_z));
            for s in signs {
                let rot = mat3_mul(mat3_mul(to, *s), from);
                let mut used = vec![false; goal.len()];
                let mut placed = vec![false; drawn.len()];
                for (q, placed) in drawn.iter().zip(&mut placed) {
                    let at: Vec<[f64; 3]> = corners(q)
                        .into_iter()
                        .map(|c| apply_rigid(c, rot, p.frame_origin, anchor.frame_origin))
                        .collect();
                    let hit = goal.iter().enumerate().position(|(i, g)| {
                        !used[i] && directed_hausdorff(&at, g) <= FIT_MM && directed_hausdorff(g, &at) <= FIT_MM
                    });
                    if let Some(i) = hit {
                        used[i] = true;
                        *placed = true;
                    }
                }
                let n = count(&placed);
                if n > most {
                    most = n;
                    best = (placed, (rot, p.frame_origin, anchor.frame_origin));
                }
                if n == goal.len() {
                    return best;
                }
            }
        }
    }
    best
}

type RigidXform = ([[f64; 3]; 3], [f64; 3], [f64; 3]);

fn mat3_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut c = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            c[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    c
}

fn frame_cols(fx: [f64; 3], fy: [f64; 3], fz: [f64; 3]) -> [[f64; 3]; 3] {
    [[fx[0], fy[0], fz[0]], [fx[1], fy[1], fz[1]], [fx[2], fy[2], fz[2]]]
}

fn transpose3(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [[m[0][0], m[1][0], m[2][0]], [m[0][1], m[1][1], m[2][1]], [m[0][2], m[1][2], m[2][2]]]
}

fn mat3_vec(m: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn apply_rigid(p: [f64; 3], rot: [[f64; 3]; 3], sub_c: [f64; 3], ref_c: [f64; 3]) -> [f64; 3] {
    let rel = sub3(p, sub_c);
    let r = mat3_vec(rot, rel);
    [r[0] + ref_c[0], r[1] + ref_c[1], r[2] + ref_c[2]]
}

fn extract_panel_rects(segs: &[&Seg2D]) -> std::result::Result<Vec<Rect2D>, String> {
    let valid: Vec<&Seg2D> = segs.iter().copied().filter(|s| s.length() > 1e-4).collect();
    let m = valid.len();
    if m == 0 {
        return Err("no valid CUT_OUTER segments".into());
    }

    let mut parent: Vec<usize> = (0..m).collect();
    let find = |p: &mut Vec<usize>, mut x: usize| -> usize {
        while p[x] != x {
            let nxt = p[x];
            p[x] = p[nxt];
            x = nxt;
        }
        x
    };
    for i in 0..m {
        for j in (i + 1)..m {
            let share = norm2(sub2(valid[i].a, valid[j].a)) < 0.05
                || norm2(sub2(valid[i].a, valid[j].b)) < 0.05
                || norm2(sub2(valid[i].b, valid[j].a)) < 0.05
                || norm2(sub2(valid[i].b, valid[j].b)) < 0.05;
            if share {
                let ra = find(&mut parent, i);
                let rb = find(&mut parent, j);
                if ra != rb {
                    parent[rb] = ra;
                }
            }
        }
    }

    let mut comps: HashMap<usize, Vec<&Seg2D>> = HashMap::new();
    for (i, &s) in valid.iter().enumerate() {
        comps.entry(find(&mut parent, i)).or_default().push(s);
    }

    let mut rects = Vec::with_capacity(comps.len());
    for comp in comps.values() {
        if comp.len() != 4 {
            return Err(format!("expected 4-edge rectangular panel loop, got {} segments", comp.len()));
        }
        let ordered = chain_closed_loop(comp)?;
        if ordered.len() != 4 {
            return Err("CUT_OUTER loop is not a closed 4-vertex polygon".into());
        }
        let mut pts = [ordered[0], ordered[1], ordered[2], ordered[3]];
        let mut area2 = 0.0;
        for k in 0..4 {
            let p0 = pts[k];
            let p1 = pts[(k + 1) % 4];
            area2 += p0[0] * p1[1] - p1[0] * p0[1];
        }
        if area2 < 0.0 {
            pts.reverse();
        }
        let edges = [
            make_edge(pts[0], pts[1]),
            make_edge(pts[1], pts[2]),
            make_edge(pts[2], pts[3]),
            make_edge(pts[3], pts[0]),
        ];
        if dot2(edges[0].dir, edges[1].dir).abs() > 0.02 || dot2(edges[1].dir, edges[2].dir).abs() > 0.02 {
            return Err("CUT_OUTER panel loop is not rectangular".into());
        }
        let center = [
            0.25 * (pts[0][0] + pts[1][0] + pts[2][0] + pts[3][0]),
            0.25 * (pts[0][1] + pts[1][1] + pts[2][1] + pts[3][1]),
        ];
        let axis_u = edges[0].dir;
        let axis_v = edges[1].dir;
        let len_u = edges[0].len;
        let len_v = edges[1].len;
        rects.push(Rect2D { corners: pts, edges, center, axis_u, axis_v, len_u, len_v });
    }
    Ok(rects)
}

fn chain_closed_loop(segs: &[&Seg2D]) -> std::result::Result<Vec<[f64; 2]>, String> {
    let mut used = vec![false; segs.len()];
    let mut verts = Vec::with_capacity(segs.len());
    used[0] = true;
    verts.push(segs[0].a);
    let mut cur = segs[0].b;
    for _ in 1..segs.len() {
        verts.push(cur);
        let mut found = None;
        for (i, s) in segs.iter().enumerate() {
            if used[i] {
                continue;
            }
            if norm2(sub2(s.a, cur)) < 0.05 {
                found = Some((i, s.b));
                break;
            }
            if norm2(sub2(s.b, cur)) < 0.05 {
                found = Some((i, s.a));
                break;
            }
        }
        match found {
            Some((i, nxt)) => {
                used[i] = true;
                cur = nxt;
            }
            None => return Err("open CUT_OUTER panel loop".into()),
        }
    }
    if norm2(sub2(cur, verts[0])) >= 0.05 {
        return Err("CUT_OUTER panel loop does not close".into());
    }
    Ok(verts)
}

fn match_bend_to_panels(
    bend_idx: usize,
    b: &BendSpec,
    ba: f64,
    rects: &[Rect2D],
) -> std::result::Result<TreeAdj, String> {
    let bd_raw = sub2(b.p2, b.p1);
    let b_len = norm2(bd_raw);
    if b_len < 1.0 {
        return Err(format!("bend {} too short ({b_len:.3} mm)", bend_idx + 1));
    }
    let bd = [bd_raw[0] / b_len, bd_raw[1] / b_len];
    let bp = [-bd[1], bd[0]];
    let bm = [0.5 * (b.p1[0] + b.p2[0]), 0.5 * (b.p1[1] + b.p2[1])];
    let bt0 = dot2(b.p1, bd).min(dot2(b.p2, bd));
    let bt1 = dot2(b.p1, bd).max(dot2(b.p2, bd));
    let search_max = (2.5 * ba).max(6.0);

    let mut side_pos: Option<(usize, Edge2D, f64)> = None;
    let mut side_neg: Option<(usize, Edge2D, f64)> = None;

    for (pi, rect) in rects.iter().enumerate() {
        for edge in &rect.edges {
            if dot2(edge.dir, bd).abs() < 0.998 {
                continue;
            }
            let to_bend = sub2(bm, edge.mid);
            let dist = dot2(to_bend, edge.out_normal);
            if dist <= 0.01 || dist > search_max {
                continue;
            }
            let et0 = dot2(edge.a, bd).min(dot2(edge.b, bd));
            let et1 = dot2(edge.a, bd).max(dot2(edge.b, bd));
            let ov = et1.min(bt1) - et0.max(bt0);
            if ov < 0.7 * b_len.min(edge.len) || ov < 0.5 {
                continue;
            }
            if dot2(edge.out_normal, bp) > 0.0 {
                if side_neg.as_ref().is_none_or(|(_, _, d)| dist < *d) {
                    side_neg = Some((pi, edge.clone(), dist));
                }
            } else if side_pos.as_ref().is_none_or(|(_, _, d)| dist < *d) {
                side_pos = Some((pi, edge.clone(), dist));
            }
        }
    }

    match (side_neg, side_pos) {
        (Some((pa, ea, da)), Some((pb, eb, db))) if pa != pb => Ok(TreeAdj {
            parent: pa,
            child: pb,
            bend_idx,
            parent_edge: ea,
            child_edge: eb,
            dist_parent: da,
            dist_child: db,
        }),
        _ => Err(format!("bend {} does not connect two distinct opposing panel edges", bend_idx + 1)),
    }
}

fn verify_tree_topology(node_count: usize, adjs: &[TreeAdj]) -> (bool, usize, usize) {
    if node_count == 0 || adjs.len() + 1 != node_count {
        return (false, 0, 0);
    }
    let mut g: Vec<Vec<usize>> = vec![Vec::new(); node_count];
    for a in adjs {
        g[a.parent].push(a.child);
        g[a.child].push(a.parent);
    }
    let mut visited = vec![false; node_count];
    let mut dist = vec![0usize; node_count];
    let mut q = VecDeque::new();
    visited[0] = true;
    q.push_back(0usize);
    let mut count = 0usize;
    let mut max_depth = 0usize;
    while let Some(u) = q.pop_front() {
        count += 1;
        max_depth = max_depth.max(dist[u]);
        for &v in &g[u] {
            if !visited[v] {
                visited[v] = true;
                dist[v] = dist[u] + 1;
                q.push_back(v);
            }
        }
    }
    let branch_count = g.iter().filter(|nbrs| nbrs.len() >= 3).count();
    (count == node_count, max_depth, branch_count)
}

#[derive(Clone, Debug)]
struct ExtractedHole {
    center_3d: [f64; 3],
    major_r: f64,
    minor_r: f64,
}

fn extract_inner_holes(inner_segs: &[&Seg2D], rects: &[Rect2D], maps: &[PanelMap2Dto3D]) -> Vec<ExtractedHole> {
    if inner_segs.is_empty() {
        return Vec::new();
    }
    let n = inner_segs.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let find = |p: &mut Vec<usize>, mut x: usize| -> usize {
        while p[x] != x {
            let nxt = p[x];
            p[x] = p[nxt];
            x = nxt;
        }
        x
    };
    let mut vertex_owner: HashMap<(i64, i64), usize> = HashMap::with_capacity(n * 2);
    let q = |pt: [f64; 2]| -> (i64, i64) { ((pt[0] * 100.0).round() as i64, (pt[1] * 100.0).round() as i64) };
    for (i, s) in inner_segs.iter().enumerate() {
        for pt in [s.a, s.b] {
            let k = q(pt);
            if let Some(&prev) = vertex_owner.get(&k) {
                let ra = find(&mut parent, i);
                let rb = find(&mut parent, prev);
                if ra != rb {
                    parent[rb] = ra;
                }
            } else {
                vertex_owner.insert(k, i);
            }
        }
    }

    let mut comps: HashMap<usize, Vec<[f64; 2]>> = HashMap::new();
    for (i, s) in inner_segs.iter().enumerate() {
        let root = find(&mut parent, i);
        let entry = comps.entry(root).or_default();
        entry.push(s.a);
    }

    let mut out = Vec::new();
    for pts in comps.values() {
        if pts.len() < 8 {
            continue;
        }
        let mut c = [0.0, 0.0];
        for p in pts {
            c[0] += p[0];
            c[1] += p[1];
        }
        c[0] /= pts.len() as f64;
        c[1] /= pts.len() as f64;

        let mut r_min = f64::INFINITY;
        let mut r_max = 0.0_f64;
        for p in pts {
            let d = norm2(sub2(*p, c));
            r_min = r_min.min(d);
            r_max = r_max.max(d);
        }

        if let Some(pi) = rects.iter().position(|r2| point_in_rect2d(c, r2)) {
            let c3 = maps[pi].map_pt(c, 0.0);
            out.push(ExtractedHole { center_3d: c3, major_r: r_max, minor_r: r_min });
        }
    }
    out
}

fn point_in_rect2d(p: [f64; 2], r: &Rect2D) -> bool {
    let rel = sub2(p, r.center);
    let lu = dot2(rel, r.axis_u).abs();
    let lv = dot2(rel, r.axis_v).abs();
    lu <= 0.5 * r.len_u + 0.05 && lv <= 0.5 * r.len_v + 0.05
}

fn directed_hausdorff(a: &[[f64; 3]], b: &[[f64; 3]]) -> f64 {
    a.iter().map(|p| b.iter().map(|q| norm3(sub3(*p, *q))).fold(f64::INFINITY, f64::min)).fold(0.0_f64, f64::max)
}

fn sub2(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn norm2(a: [f64; 2]) -> f64 {
    dot2(a, a).sqrt()
}
