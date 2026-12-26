use std::path::Path;

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};

use crate::compare::curve_mismatch;
use crate::dxf_ir::{AS_PRINTED, LinetypeClass, Seg2D, ingest_dxf_bytes, write_dxf_2d};
use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::step_ir::{Model3D, load_3d, plane_basis, project_edges_2d, slice_oblique_plane, unit3};
use crate::verdict::Verdict;

pub const TOL_MM: f64 = 0.25;
pub const FULL_AT: f64 = 0.02;
pub const ZERO_AT: f64 = 0.25;
const MESH_SIZE: f64 = 200.0;
const MIN_LENGTH: f64 = 400.0 * TOL_MM;
const MIN_LINES: usize = 8;
const VIEW_LINES: usize = 3_000;

type Line = ([f64; 2], [f64; 2]);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Source {
    pub source: String,
    pub license: String,
    pub path: String,
    #[serde(default)]
    pub url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CutTask {
    pub task_id: String,
    pub plane_origin: [f64; 3],
    pub plane_normal: [f64; 3],
    pub plane_u: [f64; 3],
    pub plane_v: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct Cut {
    pub task: CutTask,
    pub views: String,
    pub section: Vec<Line>,
}

pub fn sources(corpus: &Path) -> Result<Vec<Source>> {
    let mut list: Vec<Source> = serde_json::from_slice(&std::fs::read(corpus.join("PROVENANCE.json"))?)?;
    list.retain(|s| Path::new(&s.path).components().all(|c| matches!(c, std::path::Component::Normal(_))));
    list.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(list)
}

pub fn gen_cut(id: &str, seed: u64, model_path: &Path, limits: &Limits) -> Result<Cut> {
    let wide = Limits { max_file_bytes: 256 * 1024 * 1024, ..limits.clone() };
    cut_model(id, seed, &load_3d(model_path, &wide)?)
}

pub fn cut_model(id: &str, seed: u64, model: &Model3D) -> Result<Cut> {
    let mut grown;
    let largest = model.summary.extents_mm.iter().fold(0.0_f64, |m, e| m.max(*e));
    let model = if model.step_faces.is_empty() && largest > 0.0 && largest < MESH_SIZE {
        grown = model.clone();
        grow(&mut grown, MESH_SIZE / largest);
        &grown
    } else {
        model
    };
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let (lo, hi) = (model.summary.bbox_min, model.summary.bbox_max);
    for _ in 0..16 {
        let normal = unit3([0, 1, 2].map(|_| {
            let v: f64 = rng.gen_range(0.3..1.0);
            if rng.gen_bool(0.5) { v } else { -v }
        }));
        let origin = [0, 1, 2].map(|i| {
            let shift: f64 = rng.gen_range(-0.15..0.15);
            round4(0.5 * (lo[i] + hi[i]) + shift * (hi[i] - lo[i]))
        });
        let normal = normal.map(|v| (v * 1e6).round() / 1e6);
        let section = slice_oblique_plane(model, origin, unit3(normal));
        let length: f64 = section.iter().map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum();
        if section.len() < MIN_LINES || length < MIN_LENGTH {
            continue;
        }
        let (u, v, n) = plane_basis(normal);
        let task = CutTask { task_id: id.to_string(), plane_origin: origin, plane_normal: n, plane_u: u, plane_v: v };
        return Ok(Cut { task, views: three_views(model), section });
    }
    Err(Error::InvalidGeometry("no plane cuts this model".into()))
}

fn grow(model: &mut Model3D, by: f64) {
    let up = |p: &mut [f64; 3]| p.iter_mut().for_each(|v| *v *= by);
    model.tris.iter_mut().flatten().for_each(up);
    for (a, b) in &mut model.edges_3d {
        up(a);
        up(b);
    }
    let s = &mut model.summary;
    [&mut s.bbox_min, &mut s.bbox_max, &mut s.extents_mm].into_iter().for_each(up);
}

fn round4(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn three_views(model: &Model3D) -> String {
    let e = model.summary.extents_mm;
    let gap = e[0].max(e[1]).max(e[2]).max(50.0) * 1.35;
    let views = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, gap]),
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0]),
        ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [gap, gap]),
    ];
    let mut segs = Vec::new();
    for (u, v, at) in views {
        for (a, b) in project_edges_2d(&model.edges_3d, u, v, VIEW_LINES) {
            segs.push(line(([a[0] + at[0], a[1] + at[1]], [b[0] + at[0], b[1] + at[1]]), "VISIBLE"));
        }
    }
    write_dxf_2d(&segs, &[])
}

fn line((a, b): Line, layer: &str) -> Seg2D {
    Seg2D { a, b, layer: layer.into(), linetype: LinetypeClass::Solid, visible: true }
}

pub fn section_dxf(section: &[Line]) -> String {
    let segs: Vec<Seg2D> = section.iter().map(|&l| line(l, "SECTION")).collect();
    write_dxf_2d(&segs, &[])
}

pub fn write_cut_task(cut: &Cut, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let t = &cut.task;
    let v = |p: [f64; 3]| format!("[{:.6}, {:.6}, {:.6}]", p[0], p[1], p[2]);
    let md = format!(
        "# Real part, skew cut {}\n\nviews.dxf shows the front, top and left view of one real part. Draw the section \
         that a plane cuts through it.\n\n- plane origin (mm): {}\n- plane normal: {}\n- U axis in the plane: {}\n\
         - V axis in the plane: {}\n\nWrite section.dxf in millimetres ($INSUNITS = 4), with the plane origin at \
         (0, 0), U along X and V along Y. Only the outline of the cut belongs in the file.\n\n## Scoring\n\nThe drawn \
         and the true outline are compared both ways at {TOL_MM} mm: the share of the true outline that is missing, and \
         the share of the drawn lines that lie elsewhere. The larger share counts. Up to {FULL_AT} is a full score, \
         {ZERO_AT} or more is zero, and it falls in a straight line between them. Lines drawn twice count once.\n\n{AS_PRINTED}",
        t.task_id,
        v(t.plane_origin),
        v(t.plane_normal),
        v(t.plane_u),
        v(t.plane_v),
    );
    std::fs::write(out.join("TASK.md"), md)?;
    std::fs::write(out.join("task.json"), serde_json::to_string_pretty(t)?)?;
    std::fs::write(out.join("views.dxf"), &cut.views)?;
    Ok(())
}

pub fn grade_cut(section: &[u8], truth: &[Line], limits: &Limits) -> Result<Verdict> {
    let sheet = ingest_dxf_bytes("section.dxf", section, limits)?;
    if !sheet.insunits_mm {
        return Ok(Verdict::zero("section.dxf is not in millimetres"));
    }
    let wanted: Vec<Seg2D> = truth.iter().map(|&l| line(l, "SECTION")).collect();
    let sides = curve_mismatch(&sheet.segs, &wanted, TOL_MM);
    let off = sides[0].share.max(sides[1].share);
    let score = if off <= FULL_AT { 1.0 } else { (ZERO_AT - off) / (ZERO_AT - FULL_AT) };
    let what = ["of the true outline is not drawn", "of the drawn lines are not on the true outline"];
    let notes = sides
        .iter()
        .zip(what)
        .filter(|(o, _)| o.share > FULL_AT)
        .map(|(o, what)| {
            let place = o.at.map_or(String::new(), |p| format!(", for example near ({:.1}, {:.1})", p[0], p[1]));
            format!("{:.1}% {what}{place}", 100.0 * o.share)
        })
        .collect();
    Ok(Verdict::new(score, notes))
}
