use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::limits::Limits;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Model3DSummary {
    pub path: String,
    pub format: String,
    pub bytes: u64,
    pub blake3: String,
    pub solid_count: usize,
    pub assembly_occurrences: usize,
    pub face_or_tri_count: usize,
    pub cylindrical_faces: usize,
    pub planar_faces: usize,
    pub conical_faces: usize,
    pub toroidal_faces: usize,
    pub unique_radii_mm: Vec<f64>,
    pub bbox_min: [f64; 3],
    pub bbox_max: [f64; 3],
    pub extents_mm: [f64; 3],
    pub est_volume_mm3: Option<f64>,
    pub est_surface_area_mm2: Option<f64>,
    pub feature_edges_3d: usize,
}

#[derive(Clone, Debug)]
pub enum StepSurface {
    Plane { origin: [f64; 3], normal: [f64; 3] },
    Cylinder { origin: [f64; 3], axis: [f64; 3], radius: f64, z_min: f64, z_max: f64 },
}

#[derive(Clone, Debug)]
pub struct StepCircle {
    pub center: [f64; 3],
    pub normal: [f64; 3],
    pub ref_dir: [f64; 3],
    pub radius: f64,
}

#[derive(Clone, Debug)]
pub struct StepFace {
    pub surface: StepSurface,
    pub line_edges: Vec<([f64; 3], [f64; 3])>,
    pub circles: Vec<StepCircle>,
}

#[derive(Clone, Debug)]
pub struct Model3D {
    pub summary: Model3DSummary,
    pub edges_3d: Vec<([f64; 3], [f64; 3])>,
    pub tris: Vec<[[f64; 3]; 3]>,
    pub step_faces: Vec<StepFace>,
    pub step_circles: Vec<StepCircle>,
}

pub fn load_3d(path: &Path, limits: &Limits) -> Result<Model3D> {
    let bytes = std::fs::read(path)?;
    if bytes.len() as u64 > limits.max_file_bytes {
        return Err(Error::LimitExceeded {
            kind: "file_bytes",
            detail: format!("{} > {}", bytes.len(), limits.max_file_bytes),
        });
    }
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let name = path.display().to_string();
    if ext == "stl" { parse_stl(&name, &bytes, limits) } else { parse_step(&name, &bytes, limits) }
}

pub fn parse_step(name: &str, bytes: &[u8], limits: &Limits) -> Result<Model3D> {
    let hash = blake3::hash(bytes).to_hex().to_string();
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("ISO-10303-21") {
        return Err(Error::StepParse("missing ISO-10303-21 header".into()));
    }

    let mut points: HashMap<u32, [f64; 3]> = HashMap::new();
    let mut dirs: HashMap<u32, [f64; 3]> = HashMap::new();
    let mut placements: HashMap<u32, (u32, Option<u32>, Option<u32>)> = HashMap::new();
    let mut vertex_to_pt: HashMap<u32, u32> = HashMap::new();
    let mut edge_curves: HashMap<u32, (u32, u32, Option<u32>)> = HashMap::new();
    let mut edge_curve_list: Vec<(u32, u32)> = Vec::new();
    let mut oriented_edges: HashMap<u32, u32> = HashMap::new();
    let mut edge_loops: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut face_bounds: HashMap<u32, u32> = HashMap::new();
    let mut advanced_faces: Vec<(Vec<u32>, u32)> = Vec::new();
    let mut planes_raw: HashMap<u32, u32> = HashMap::new();
    let mut cyls_raw: HashMap<u32, (u32, f64)> = HashMap::new();
    let mut circles_raw: HashMap<u32, (u32, f64)> = HashMap::new();
    let mut radii_set: Vec<i64> = Vec::new();

    let mut solid_count = 0usize;
    let mut assembly_occurrences = 0usize;
    let mut face_count = 0usize;
    let mut cyl_count = 0usize;
    let mut plane_count = 0usize;
    let mut cone_count = 0usize;
    let mut torus_count = 0usize;
    let mut entity_count = 0usize;

    let mut cp_bmin = [f64::INFINITY; 3];
    let mut cp_bmax = [f64::NEG_INFINITY; 3];

    let max_pts = 450_000usize;
    let max_topo = 300_000usize;
    let max_faces = 120_000usize;

    let mut in_data = false;
    let mut stmt = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "DATA;" {
            in_data = true;
            continue;
        }
        if !in_data {
            continue;
        }
        if trimmed == "ENDSEC;" {
            break;
        }
        if trimmed.is_empty() || trimmed.starts_with("/*") {
            continue;
        }
        stmt.push_str(trimmed);
        if !trimmed.ends_with(';') {
            continue;
        }
        entity_count += 1;
        if entity_count > limits.max_step_entities {
            return Err(Error::LimitExceeded {
                kind: "step_entities",
                detail: format!("exceeded {}", limits.max_step_entities),
            });
        }

        if let Some((id, kind, args)) = split_step_entity(&stmt) {
            match kind {
                "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" => solid_count += 1,
                "NEXT_ASSEMBLY_USAGE_OCCURRENCE" => assembly_occurrences += 1,
                "ADVANCED_FACE" => {
                    face_count += 1;
                    if advanced_faces.len() < max_faces {
                        let refs = extract_ref_ids(args);
                        if refs.len() >= 2 {
                            let surf = refs[refs.len() - 1];
                            let bounds = refs[..refs.len() - 1].to_vec();
                            advanced_faces.push((bounds, surf));
                        }
                    }
                }
                "FACE_OUTER_BOUND" | "FACE_BOUND" => {
                    if face_bounds.len() < max_topo
                        && let Some(loop_id) = first_ref_id(args)
                    {
                        face_bounds.insert(id, loop_id);
                    }
                }
                "EDGE_LOOP" => {
                    if edge_loops.len() < max_topo {
                        let refs = extract_ref_ids(args);
                        if !refs.is_empty() {
                            edge_loops.insert(id, refs);
                        }
                    }
                }
                "ORIENTED_EDGE" => {
                    if oriented_edges.len() < max_topo
                        && let Some(ec_id) = first_ref_id(args)
                    {
                        oriented_edges.insert(id, ec_id);
                    }
                }
                "PLANE" => {
                    plane_count += 1;
                    if planes_raw.len() < max_faces
                        && let Some(pl_id) = first_ref_id(args)
                    {
                        planes_raw.insert(id, pl_id);
                    }
                }
                "CYLINDRICAL_SURFACE" => {
                    cyl_count += 1;
                    if let Some(r) = last_f64(args)
                        && r.is_finite()
                        && r > 0.01
                        && r < 1.0e6
                    {
                        radii_set.push((r * 100.0).round() as i64);
                        if cyls_raw.len() < max_faces
                            && let Some(pl_id) = first_ref_id(args)
                        {
                            cyls_raw.insert(id, (pl_id, r));
                        }
                    }
                }
                "CONICAL_SURFACE" => cone_count += 1,
                "TOROIDAL_SURFACE" => torus_count += 1,
                "CIRCLE" => {
                    if let Some(r) = last_f64(args)
                        && r.is_finite()
                        && r > 0.01
                        && r < 1.0e6
                    {
                        radii_set.push((r * 100.0).round() as i64);
                        if circles_raw.len() < max_topo
                            && let Some(pl_id) = first_ref_id(args)
                        {
                            circles_raw.insert(id, (pl_id, r));
                        }
                    }
                }
                "DIRECTION" => {
                    if dirs.len() < max_pts
                        && let Some(d) = parse_triple_f64(args)
                        && d.iter().all(|v| v.is_finite())
                    {
                        dirs.insert(id, unit3(d));
                    }
                }
                "AXIS2_PLACEMENT_3D" => {
                    if placements.len() < max_topo {
                        let refs = extract_ref_ids(args);
                        if !refs.is_empty() {
                            placements.insert(id, (refs[0], refs.get(1).copied(), refs.get(2).copied()));
                        }
                    }
                }
                "CARTESIAN_POINT" => {
                    if let Some(p) = parse_triple_f64(args)
                        && p.iter().all(|v| v.is_finite() && v.abs() < limits.max_bbox_extent)
                    {
                        for k in 0..3 {
                            cp_bmin[k] = cp_bmin[k].min(p[k]);
                            cp_bmax[k] = cp_bmax[k].max(p[k]);
                        }
                        if points.len() < max_pts {
                            points.insert(id, p);
                        }
                    }
                }
                "VERTEX_POINT" => {
                    if let Some(ref_id) = first_ref_id(args)
                        && vertex_to_pt.len() < max_pts
                    {
                        vertex_to_pt.insert(id, ref_id);
                    }
                }
                "EDGE_CURVE" if edge_curve_list.len() < max_topo => {
                    let refs = extract_ref_ids(args);
                    if refs.len() >= 2 {
                        edge_curve_list.push((refs[0], refs[1]));
                        edge_curves.insert(id, (refs[0], refs[1], refs.get(2).copied()));
                    }
                }
                _ => {}
            }
        }
        stmt.clear();
    }

    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for &pt_id in vertex_to_pt.values() {
        if let Some(&p) = points.get(&pt_id) {
            for k in 0..3 {
                bmin[k] = bmin[k].min(p[k]);
                bmax[k] = bmax[k].max(p[k]);
            }
        }
    }
    if !bmin[0].is_finite() {
        bmin = cp_bmin;
        bmax = cp_bmax;
    }
    if !bmin[0].is_finite() {
        bmin = [0.0; 3];
        bmax = [0.0; 3];
    }

    let resolve_placement = |pl_id: u32| -> Option<([f64; 3], [f64; 3], [f64; 3])> {
        let &(pt_id, axis_id, ref_id) = placements.get(&pl_id)?;
        let origin = *points.get(&pt_id)?;
        let axis = axis_id.and_then(|d| dirs.get(&d).copied()).unwrap_or([0.0, 0.0, 1.0]);
        let ref_d = ref_id.and_then(|d| dirs.get(&d).copied()).unwrap_or_else(|| {
            let helper = if axis[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
            unit3(cross3(helper, axis))
        });
        Some((origin, unit3(axis), unit3(ref_d)))
    };

    let resolve_circle = |cid: u32| -> Option<StepCircle> {
        let &(pl_id, radius) = circles_raw.get(&cid)?;
        let (center, normal, ref_dir) = resolve_placement(pl_id)?;
        Some(StepCircle { center, normal, ref_dir, radius })
    };

    let mut edges_3d = Vec::new();
    for (v1, v2) in edge_curve_list {
        if let (Some(&p1_id), Some(&p2_id)) = (vertex_to_pt.get(&v1), vertex_to_pt.get(&v2))
            && let (Some(&a), Some(&b)) = (points.get(&p1_id), points.get(&p2_id))
        {
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let dz = b[2] - a[2];
            if dx * dx + dy * dy + dz * dz > 1e-6 {
                edges_3d.push((a, b));
            }
        }
    }

    let step_circles: Vec<StepCircle> = circles_raw.keys().filter_map(|&cid| resolve_circle(cid)).collect();

    let mut step_faces = Vec::new();
    for (bounds, surf_id) in advanced_faces {
        let mut line_edges = Vec::new();
        let mut circles = Vec::new();
        let mut loop_pts: Vec<[f64; 3]> = Vec::new();

        for b_id in bounds {
            let Some(&loop_id) = face_bounds.get(&b_id) else { continue };
            let Some(oe_ids) = edge_loops.get(&loop_id) else { continue };
            for &oe_id in oe_ids {
                let Some(&ec_id) = oriented_edges.get(&oe_id) else { continue };
                let Some(&(v1, v2, curve_opt)) = edge_curves.get(&ec_id) else { continue };
                if let (Some(&p1_id), Some(&p2_id)) = (vertex_to_pt.get(&v1), vertex_to_pt.get(&v2))
                    && let (Some(&a), Some(&b)) = (points.get(&p1_id), points.get(&p2_id))
                {
                    loop_pts.push(a);
                    loop_pts.push(b);
                    if let Some(cid) = curve_opt
                        && let Some(circ) = resolve_circle(cid)
                    {
                        circles.push(circ);
                        continue;
                    }
                    let d2 = dot3(sub3(b, a), sub3(b, a));
                    if d2 > 1e-8 {
                        line_edges.push((a, b));
                    }
                }
            }
        }

        if let Some(&pl_id) = planes_raw.get(&surf_id) {
            if let Some((origin, normal, _)) = resolve_placement(pl_id) {
                step_faces.push(StepFace { surface: StepSurface::Plane { origin, normal }, line_edges, circles });
            }
        } else if let Some(&(pl_id, radius)) = cyls_raw.get(&surf_id)
            && let Some((origin, axis, _)) = resolve_placement(pl_id)
        {
            let mut z_min = f64::INFINITY;
            let mut z_max = f64::NEG_INFINITY;
            for p in &loop_pts {
                let z = dot3(sub3(*p, origin), axis);
                z_min = z_min.min(z);
                z_max = z_max.max(z);
            }
            for c in &circles {
                let z = dot3(sub3(c.center, origin), axis);
                z_min = z_min.min(z);
                z_max = z_max.max(z);
            }
            if z_min.is_finite() && z_max > z_min + 1e-4 {
                step_faces.push(StepFace {
                    surface: StepSurface::Cylinder { origin, axis, radius, z_min, z_max },
                    line_edges,
                    circles,
                });
            }
        }
    }

    radii_set.sort_unstable();
    radii_set.dedup();
    let unique_radii_mm: Vec<f64> = radii_set.into_iter().take(64).map(|r| r as f64 / 100.0).collect();

    let extents = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];
    let summary = Model3DSummary {
        path: name.to_string(),
        format: "STEP".to_string(),
        bytes: bytes.len() as u64,
        blake3: hash,
        solid_count: solid_count.max(usize::from(face_count > 0)),
        assembly_occurrences,
        face_or_tri_count: face_count,
        cylindrical_faces: cyl_count,
        planar_faces: plane_count,
        conical_faces: cone_count,
        toroidal_faces: torus_count,
        unique_radii_mm,
        bbox_min: bmin,
        bbox_max: bmax,
        extents_mm: extents,
        est_volume_mm3: None,
        est_surface_area_mm2: None,
        feature_edges_3d: edges_3d.len(),
    };
    Ok(Model3D { summary, edges_3d, tris: Vec::new(), step_faces, step_circles })
}

pub fn parse_stl(name: &str, bytes: &[u8], limits: &Limits) -> Result<Model3D> {
    let hash = blake3::hash(bytes).to_hex().to_string();
    if bytes.len() < 84 {
        return Err(Error::StlParse("STL too small".into()));
    }
    let tri_count_bin = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    let expected_bin = 84usize.saturating_add(tri_count_bin.saturating_mul(50));
    let is_binary = expected_bin == bytes.len();

    let mut tris = Vec::new();
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    let mut signed_vol6 = 0.0f64;
    let mut area = 0.0f64;

    if is_binary {
        if tri_count_bin > limits.max_step_entities {
            return Err(Error::LimitExceeded { kind: "stl_tris", detail: format!("{tri_count_bin}") });
        }
        tris.reserve(tri_count_bin.min(400_000));
        for i in 0..tri_count_bin {
            let off = 84 + i * 50;
            let v0 = read_vec3_f32(&bytes[off + 12..off + 24]);
            let v1 = read_vec3_f32(&bytes[off + 24..off + 36]);
            let v2 = read_vec3_f32(&bytes[off + 36..off + 48]);
            for v in [v0, v1, v2] {
                for k in 0..3 {
                    bmin[k] = bmin[k].min(v[k]);
                    bmax[k] = bmax[k].max(v[k]);
                }
            }
            signed_vol6 += dot3(v0, cross3(v1, v2));
            let e1 = sub3(v1, v0);
            let e2 = sub3(v2, v0);
            area += 0.5 * norm3(cross3(e1, e2));
            if tris.len() < 400_000 {
                tris.push([v0, v1, v2]);
            }
        }
    } else {
        let text = String::from_utf8_lossy(bytes);
        let mut verts = Vec::with_capacity(3);
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("vertex ") {
                let mut nums = rest.split_whitespace().filter_map(|s| s.parse::<f64>().ok());
                if let (Some(x), Some(y), Some(z)) = (nums.next(), nums.next(), nums.next()) {
                    verts.push([x, y, z]);
                    if verts.len() == 3 {
                        let tri = [verts[0], verts[1], verts[2]];
                        verts.clear();
                        for v in tri {
                            for k in 0..3 {
                                bmin[k] = bmin[k].min(v[k]);
                                bmax[k] = bmax[k].max(v[k]);
                            }
                        }
                        signed_vol6 += dot3(tri[0], cross3(tri[1], tri[2]));
                        area += 0.5 * norm3(cross3(sub3(tri[1], tri[0]), sub3(tri[2], tri[0])));
                        if tris.len() < 400_000 {
                            tris.push(tri);
                        }
                    }
                }
            }
        }
    }

    if !bmin[0].is_finite() {
        bmin = [0.0; 3];
        bmax = [0.0; 3];
    }

    let (edges_3d, shells) = extract_stl_features(&tris);
    let extents = [bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]];

    let summary = Model3DSummary {
        path: name.to_string(),
        format: "STL".to_string(),
        bytes: bytes.len() as u64,
        blake3: hash,
        solid_count: shells,
        assembly_occurrences: shells,
        face_or_tri_count: if is_binary { tri_count_bin } else { tris.len() },
        cylindrical_faces: 0,
        planar_faces: 0,
        conical_faces: 0,
        toroidal_faces: 0,
        unique_radii_mm: Vec::new(),
        bbox_min: bmin,
        bbox_max: bmax,
        extents_mm: extents,
        est_volume_mm3: Some((signed_vol6.abs() / 6.0 * 100.0).round() / 100.0),
        est_surface_area_mm2: Some((area * 100.0).round() / 100.0),
        feature_edges_3d: edges_3d.len(),
    };
    Ok(Model3D { summary, edges_3d, tris, step_faces: Vec::new(), step_circles: Vec::new() })
}

pub fn plane_basis(plane_normal: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let n = unit3(plane_normal);
    let helper = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let u = unit3(cross3(helper, n));
    let v = cross3(n, u);
    (u, v, n)
}

pub fn slice_oblique_plane(
    model: &Model3D,
    plane_origin: [f64; 3],
    plane_normal: [f64; 3],
) -> Vec<([f64; 2], [f64; 2])> {
    let (u, v, n) = plane_basis(plane_normal);
    let proj2 = |p: [f64; 3]| -> [f64; 2] {
        let rel = sub3(p, plane_origin);
        [dot3(rel, u), dot3(rel, v)]
    };

    if !model.tris.is_empty() {
        let mut segs = Vec::new();
        for tri in &model.tris {
            let d = [
                dot3(sub3(tri[0], plane_origin), n),
                dot3(sub3(tri[1], plane_origin), n),
                dot3(sub3(tri[2], plane_origin), n),
            ];
            let mut hits = Vec::with_capacity(2);
            for &(i, j) in &[(0usize, 1usize), (1, 2), (2, 0)] {
                if (d[i] > 0.0 && d[j] <= 0.0) || (d[i] <= 0.0 && d[j] > 0.0) {
                    let t = d[i] / (d[i] - d[j]);
                    let p = [
                        tri[i][0] + t * (tri[j][0] - tri[i][0]),
                        tri[i][1] + t * (tri[j][1] - tri[i][1]),
                        tri[i][2] + t * (tri[j][2] - tri[i][2]),
                    ];
                    hits.push(proj2(p));
                }
            }
            if hits.len() == 2 {
                let dx = hits[1][0] - hits[0][0];
                let dy = hits[1][1] - hits[0][1];
                if dx * dx + dy * dy > 1e-6 {
                    segs.push((hits[0], hits[1]));
                }
            }
        }
        return segs;
    }

    let mut segs = Vec::new();
    for face in &model.step_faces {
        match face.surface {
            StepSurface::Plane { normal: f_norm, .. } => {
                let line_dir = cross3(f_norm, n);
                if norm3(line_dir) < 1e-5 {
                    continue;
                }
                let l_unit = unit3(line_dir);
                let mut hits_3d: Vec<[f64; 3]> = Vec::new();

                for &(a, b) in &face.line_edges {
                    let da = dot3(sub3(a, plane_origin), n);
                    let db = dot3(sub3(b, plane_origin), n);
                    if da.abs() <= 1e-6 {
                        hits_3d.push(a);
                    }
                    if db.abs() <= 1e-6 {
                        hits_3d.push(b);
                    }
                    if (da > 1e-6 && db < -1e-6) || (da < -1e-6 && db > 1e-6) {
                        let t = da / (da - db);
                        hits_3d.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])]);
                    }
                }
                for circ in &face.circles {
                    intersect_circle_plane(circ, plane_origin, n, &mut hits_3d);
                }

                hits_3d.sort_by(|a, b| {
                    dot3(sub3(*a, plane_origin), l_unit).total_cmp(&dot3(sub3(*b, plane_origin), l_unit))
                });
                let mut unique: Vec<[f64; 3]> = Vec::with_capacity(hits_3d.len());
                for p in hits_3d {
                    if unique.last().is_none_or(|prev| norm3(sub3(p, *prev)) > 1e-3) {
                        unique.push(p);
                    }
                }
                for &[a3, b3] in unique.as_chunks::<2>().0 {
                    let p0 = proj2(a3);
                    let p1 = proj2(b3);
                    let dx = p1[0] - p0[0];
                    let dy = p1[1] - p0[1];
                    if dx * dx + dy * dy > 1e-6 {
                        segs.push((p0, p1));
                    }
                }
            }
            StepSurface::Cylinder { origin: cyl_o, axis: cyl_a, radius, z_min, z_max } => {
                slice_cylinder_face(cyl_o, cyl_a, radius, z_min, z_max, plane_origin, n, &proj2, &mut segs);
            }
        }
    }

    if segs.is_empty() {
        let mut pts_3d: Vec<[f64; 3]> = Vec::new();
        for &(a, b) in &model.edges_3d {
            let da = dot3(sub3(a, plane_origin), n);
            let db = dot3(sub3(b, plane_origin), n);
            if (da > 0.0 && db <= 0.0) || (da <= 0.0 && db > 0.0) {
                let t = da / (da - db);
                pts_3d.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])]);
            }
        }
        for circ in &model.step_circles {
            let mut ch = Vec::with_capacity(2);
            intersect_circle_plane(circ, plane_origin, n, &mut ch);
            if ch.len() == 2 {
                let p0 = proj2(ch[0]);
                let p1 = proj2(ch[1]);
                if (p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) > 1e-6 {
                    segs.push((p0, p1));
                }
            } else {
                pts_3d.extend(ch);
            }
        }
        if pts_3d.len() >= 2 {
            let mut p2s: Vec<[f64; 2]> = pts_3d.into_iter().map(proj2).collect();
            p2s.sort_by(|a, b| a[0].total_cmp(&b[0]).then_with(|| a[1].total_cmp(&b[1])));
            let mut uniq: Vec<[f64; 2]> = Vec::with_capacity(p2s.len());
            for p in p2s {
                if uniq.last().is_none_or(|prev| (p[0] - prev[0]).powi(2) + (p[1] - prev[1]).powi(2) > 1e-6) {
                    uniq.push(p);
                }
            }
            for &[pa, pb] in uniq.as_chunks::<2>().0 {
                segs.push((pa, pb));
            }
        }
    }

    segs
}

fn intersect_circle_plane(circ: &StepCircle, plane_origin: [f64; 3], plane_normal: [f64; 3], out: &mut Vec<[f64; 3]>) {
    let e1 = circ.ref_dir;
    let e2 = unit3(cross3(circ.normal, e1));
    let a = circ.radius * dot3(e1, plane_normal);
    let b = circ.radius * dot3(e2, plane_normal);
    let amp = (a * a + b * b).sqrt();
    if amp < 1e-6 {
        return;
    }
    let rhs = -dot3(sub3(circ.center, plane_origin), plane_normal);
    let ratio = rhs / amp;
    if ratio.abs() > 1.0 + 1e-6 {
        return;
    }
    let phi = b.atan2(a);
    let clamped = ratio.clamp(-1.0, 1.0);
    let dtheta = clamped.acos();
    let angles: &[f64] = if dtheta.abs() < 1e-4 { &[phi] } else { &[phi + dtheta, phi - dtheta] };
    for &th in angles {
        let ct = th.cos();
        let st = th.sin();
        out.push([
            circ.center[0] + circ.radius * (ct * e1[0] + st * e2[0]),
            circ.center[1] + circ.radius * (ct * e1[1] + st * e2[1]),
            circ.center[2] + circ.radius * (ct * e1[2] + st * e2[2]),
        ]);
    }
}

#[allow(clippy::too_many_arguments)]
fn slice_cylinder_face(
    cyl_o: [f64; 3],
    cyl_a: [f64; 3],
    radius: f64,
    z_min: f64,
    z_max: f64,
    plane_origin: [f64; 3],
    n: [f64; 3],
    proj2: &impl Fn([f64; 3]) -> [f64; 2],
    segs: &mut Vec<([f64; 2], [f64; 2])>,
) {
    let denom = dot3(cyl_a, n);
    let helper = if cyl_a[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let e1 = unit3(cross3(helper, cyl_a));
    let e2 = unit3(cross3(cyl_a, e1));

    if denom.abs() > 1e-5 {
        let n_steps = 24usize;
        let mut pts: Vec<Option<[f64; 3]>> = Vec::with_capacity(n_steps + 1);
        for i in 0..=n_steps {
            let th = std::f64::consts::TAU * (i as f64 / n_steps as f64);
            let ct = th.cos();
            let st = th.sin();
            let base = [
                cyl_o[0] + radius * (ct * e1[0] + st * e2[0]),
                cyl_o[1] + radius * (ct * e1[1] + st * e2[1]),
                cyl_o[2] + radius * (ct * e1[2] + st * e2[2]),
            ];
            let z = dot3(sub3(plane_origin, base), n) / denom;
            if z >= z_min - 1e-3 && z <= z_max + 1e-3 {
                pts.push(Some([base[0] + z * cyl_a[0], base[1] + z * cyl_a[1], base[2] + z * cyl_a[2]]));
            } else {
                pts.push(None);
            }
        }
        for w in pts.windows(2) {
            if let (Some(a), Some(b)) = (w[0], w[1]) {
                let p0 = proj2(a);
                let p1 = proj2(b);
                if (p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) > 1e-6 {
                    segs.push((p0, p1));
                }
            }
        }
    } else {
        let n_proj = unit3(sub3(n, [denom * cyl_a[0], denom * cyl_a[1], denom * cyl_a[2]]));
        let c_dist = dot3(sub3(plane_origin, cyl_o), n_proj);
        if c_dist.abs() < radius - 1e-4 {
            let h = (radius * radius - c_dist * c_dist).sqrt();
            let perp = unit3(cross3(cyl_a, n_proj));
            for sign in [-1.0_f64, 1.0_f64] {
                let base = [
                    cyl_o[0] + c_dist * n_proj[0] + sign * h * perp[0],
                    cyl_o[1] + c_dist * n_proj[1] + sign * h * perp[1],
                    cyl_o[2] + c_dist * n_proj[2] + sign * h * perp[2],
                ];
                let p0 = proj2([base[0] + z_min * cyl_a[0], base[1] + z_min * cyl_a[1], base[2] + z_min * cyl_a[2]]);
                let p1 = proj2([base[0] + z_max * cyl_a[0], base[1] + z_max * cyl_a[1], base[2] + z_max * cyl_a[2]]);
                if (p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) > 1e-6 {
                    segs.push((p0, p1));
                }
            }
        }
    }
}

pub fn project_edges_2d(
    edges: &[([f64; 3], [f64; 3])],
    u: [f64; 3],
    v: [f64; 3],
    max_edges: usize,
) -> Vec<([f64; 2], [f64; 2])> {
    let mut out = Vec::with_capacity(edges.len().min(max_edges));
    for &(a, b) in edges.iter().take(max_edges) {
        let pa = [dot3(a, u), dot3(a, v)];
        let pb = [dot3(b, u), dot3(b, v)];
        let dx = pb[0] - pa[0];
        let dy = pb[1] - pa[1];
        if dx * dx + dy * dy > 1e-4 {
            out.push((pa, pb));
        }
    }
    out
}

type Edge3D = ([f64; 3], [f64; 3]);
type EdgeNormalRec = ([f64; 3], [f64; 3], Vec<[f64; 3]>);

fn extract_stl_features(tris: &[[[f64; 3]; 3]]) -> (Vec<Edge3D>, usize) {
    type Key = ([i64; 3], [i64; 3]);
    let q = |p: [f64; 3]| -> [i64; 3] {
        [(p[0] * 1000.0).round() as i64, (p[1] * 1000.0).round() as i64, (p[2] * 1000.0).round() as i64]
    };
    let mut edge_normals: HashMap<Key, EdgeNormalRec> = HashMap::new();
    let mut vert_id: HashMap<[i64; 3], usize> = HashMap::new();
    let mut parent: Vec<usize> = Vec::new();

    let find = |parent: &mut Vec<usize>, mut x: usize| -> usize {
        while parent[x] != x {
            let p = parent[x];
            parent[x] = parent[p];
            x = p;
        }
        x
    };

    for tri in tris {
        let n = unit3(cross3(sub3(tri[1], tri[0]), sub3(tri[2], tri[0])));
        let qs = [q(tri[0]), q(tri[1]), q(tri[2])];
        let mut ids = [0usize; 3];
        for k in 0..3 {
            ids[k] = *vert_id.entry(qs[k]).or_insert_with(|| {
                let id = parent.len();
                parent.push(id);
                id
            });
        }
        let r0 = find(&mut parent, ids[0]);
        let r1 = find(&mut parent, ids[1]);
        let r2 = find(&mut parent, ids[2]);
        parent[r1] = r0;
        parent[r2] = r0;

        for &(i, j) in &[(0usize, 1usize), (1, 2), (2, 0)] {
            let key = if qs[i] <= qs[j] { (qs[i], qs[j]) } else { (qs[j], qs[i]) };
            let entry = edge_normals.entry(key).or_insert_with(|| (tri[i], tri[j], Vec::with_capacity(2)));
            if entry.2.len() < 4 {
                entry.2.push(n);
            }
        }
    }

    let mut roots: HashSet<usize> = HashSet::new();
    for i in 0..parent.len() {
        roots.insert(find(&mut parent, i));
    }

    let cos_thresh = 28.0_f64.to_radians().cos();
    let mut features = Vec::new();
    for (_k, (a, b, ns)) in edge_normals {
        if ns.len() == 1 || (ns.len() >= 2 && dot3(ns[0], ns[1]) < cos_thresh) {
            features.push((a, b));
        }
    }
    (features, roots.len().max(usize::from(!tris.is_empty())))
}

fn split_step_entity(stmt: &str) -> Option<(u32, &str, &str)> {
    let rest = stmt.strip_prefix('#')?;
    let eq = rest.find('=')?;
    let id = rest[..eq].trim().parse::<u32>().ok()?;
    let rhs = rest[eq + 1..].trim();
    let open = rhs.find('(')?;
    let kind = rhs[..open].trim();
    let close = rhs.rfind(')')?;
    if close <= open {
        return None;
    }
    Some((id, kind, &rhs[open + 1..close]))
}

fn parse_triple_f64(args: &str) -> Option<[f64; 3]> {
    let open = args.find('(')?;
    let close = args[open + 1..].find(')')? + open + 1;
    let inner = &args[open + 1..close];
    let mut it = inner.split(',').filter_map(|s| s.trim().parse::<f64>().ok());
    Some([it.next()?, it.next()?, it.next()?])
}

fn last_f64(args: &str) -> Option<f64> {
    args.rsplit(',').next()?.trim().parse::<f64>().ok()
}

fn first_ref_id(args: &str) -> Option<u32> {
    extract_ref_ids(args).into_iter().next()
}

fn extract_ref_ids(args: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let bytes = args.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i > start
                && let Ok(v) = args[start..i].parse::<u32>()
            {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn read_vec3_f32(slice: &[u8]) -> [f64; 3] {
    [
        f64::from(f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])),
        f64::from(f32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]])),
        f64::from(f32::from_le_bytes([slice[8], slice[9], slice[10], slice[11]])),
    ]
}

pub fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn norm3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

pub fn unit3(a: [f64; 3]) -> [f64; 3] {
    let n = norm3(a);
    if n > 1e-12 { [a[0] / n, a[1] / n, a[2] / n] } else { [0.0, 0.0, 1.0] }
}
