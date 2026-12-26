use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Cursor;
use std::path::Path;
use std::rc::Rc;

use acadrust::entities::attribute_definition::{HorizontalAlignment, VerticalAlignment};
use acadrust::entities::raster_image::ClipMode;
use acadrust::entities::wipeout::WipeoutClipMode;
use acadrust::entities::{
    BoundaryEdge, Dimension, EntityCommon, EntityType, HatchStyleType, TextHorizontalAlignment, TextVerticalAlignment,
};
use acadrust::objects::{ObjectType, SortEntitiesTable};
use acadrust::types::{Color, Handle, Transparency, Vector3};
use acadrust::{CadDocument, DwgReader, DxfReader};
use rstar::{AABB, RTree, RTreeObject};
use serde::{Deserialize, Serialize};

use crate::cover::{Cover, Covers, Drawn, Loop, clip, strip};
use crate::error::{Error, Result};
use crate::limits::Limits;

fn default_one() -> f64 {
    1.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LinetypeClass {
    Solid,
    Dashed,
    DashDot,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Seg2D {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub layer: String,
    pub linetype: LinetypeClass,
    pub visible: bool,
}

impl Seg2D {
    pub fn length(&self) -> f64 {
        let dx = self.b[0] - self.a[0];
        let dy = self.b[1] - self.a[1];
        (dx * dx + dy * dy).sqrt()
    }

    pub fn midpoint(&self) -> [f64; 2] {
        [0.5 * (self.a[0] + self.b[0]), 0.5 * (self.a[1] + self.b[1])]
    }
}

#[derive(Clone, Debug)]
pub struct IndexedSeg {
    pub idx: usize,
    pub a: [f64; 2],
    pub b: [f64; 2],
}

impl RTreeObject for IndexedSeg {
    type Envelope = AABB<[f64; 2]>;
    fn envelope(&self) -> Self::Envelope {
        AABB::from_corners(
            [self.a[0].min(self.b[0]), self.a[1].min(self.b[1])],
            [self.a[0].max(self.b[0]), self.a[1].max(self.b[1])],
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextFact {
    pub text: String,
    pub anchor: [f64; 2],
    pub height: f64,
    pub layer: String,
    #[serde(default)]
    pub area: [f64; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttribFact {
    pub tag: String,
    pub value: String,
    pub anchor: [f64; 2],
    pub height: f64,
    pub layer: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DimFact {
    pub kind: String,
    pub measured: f64,
    pub raw_text: String,
    pub overridden: bool,
    pub layer: String,
    #[serde(default = "default_one")]
    pub dimlfac: f64,
    #[serde(default)]
    pub style_name: String,
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub text_at: [f64; 2],
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub label: Option<TextFact>,
    #[serde(default)]
    pub reach: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HatchFact {
    pub layer: String,
    pub pattern: String,
    pub is_solid: bool,
    pub loops: Vec<Vec<[f64; 2]>>,
    pub signed_area_even_odd: f64,
    pub abs_area: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ViewportFact {
    pub id: i16,
    pub center: [f64; 2],
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub view_height: f64,
    pub layer: String,
}

#[derive(Clone, Debug)]
pub struct SheetIR {
    pub name: String,
    pub insunits_mm: bool,
    pub insunits_code: i16,
    pub segs: Vec<Seg2D>,
    pub texts: Vec<TextFact>,
    pub attributes: Vec<AttribFact>,
    pub dims: Vec<DimFact>,
    pub hatches: Vec<HatchFact>,
    pub viewports: Vec<ViewportFact>,
    pub rtree: RTree<IndexedSeg>,
    pub entity_count: usize,
    pub rounds: Vec<Round>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub c: [f64; 2],
    pub r: f64,
    pub full: bool,
    pub linetype: LinetypeClass,
}

type Spot = [f64; 3];

#[derive(Clone, Copy, Debug)]
struct Affine {
    m: [Spot; 3],
    t: Spot,
}

fn cross(a: Spot, b: Spot) -> Spot {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: Spot) -> Option<Spot> {
    let long = v[0].hypot(v[1]).hypot(v[2]);
    (long.is_finite() && long > 1e-12).then(|| v.map(|c| c / long))
}

fn spot(v: &Vector3) -> Spot {
    [v.x, v.y, v.z]
}

impl Affine {
    fn identity() -> Self {
        Self::axes([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3])
    }

    fn axes(x: Spot, y: Spot, z: Spot, t: Spot) -> Self {
        Self { m: [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]], t }
    }

    fn plane(x: Spot, normal: Spot, t: Spot) -> Option<Self> {
        let n = unit(normal)?;
        let y = unit(cross(n, x))?;
        Some(Self::axes(cross(y, n), y, n, t))
    }

    fn object(normal: &Vector3, elevation: f64) -> Self {
        let n = unit(spot(normal)).unwrap_or([0.0, 0.0, 1.0]);
        let near = n[0].abs() < ARBITRARY && n[1].abs() < ARBITRARY;
        let x = cross(if near { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }, n);
        Self::plane(x, n, n.map(|c| c * elevation)).unwrap_or_else(Self::identity)
    }

    fn from_insert(at: Spot, base: Spot, scale: Spot, angle: f64, grid: [f64; 2]) -> Self {
        let (s, c) = angle.sin_cos();
        let turn = Self::axes([c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0], at);
        let grow =
            Self::axes([scale[0], 0.0, 0.0], [0.0, scale[1], 0.0], [0.0, 0.0, scale[2]], [grid[0], grid[1], 0.0]);
        let home = Self { t: base.map(|v| -v), ..Self::identity() };
        turn.compose(&grow).compose(&home)
    }

    fn turned(&self, at: [f64; 2], angle: f64) -> Self {
        self.compose(&Self::from_insert([at[0], at[1], 0.0], [0.0; 3], [1.0; 3], angle, [0.0; 2]))
    }

    fn compose(&self, child: &Self) -> Self {
        let m = self.m.map(|r| [0, 1, 2].map(|j| r[0] * child.m[0][j] + r[1] * child.m[1][j] + r[2] * child.m[2][j]));
        let t = [0, 1, 2].map(|i| {
            let r = self.m[i];
            r[0] * child.t[0] + r[1] * child.t[1] + r[2] * child.t[2] + self.t[i]
        });
        Self { m, t }
    }

    fn put(&self, p: Spot) -> [f64; 2] {
        [0, 1].map(|i| self.m[i][0] * p[0] + self.m[i][1] * p[1] + self.m[i][2] * p[2] + self.t[i])
    }

    fn apply(&self, p: [f64; 2]) -> [f64; 2] {
        self.put([p[0], p[1], 0.0])
    }

    fn linear_scale(&self) -> f64 {
        0.5 * (self.m[0][0].hypot(self.m[1][0]) + self.m[0][1].hypot(self.m[1][1]))
    }

    fn is_finite(&self) -> bool {
        self.m.iter().flatten().chain(&self.t).all(|v| v.is_finite())
    }
}

fn own_plane(entity: &EntityType) -> Option<Affine> {
    let (normal, elevation) = match entity {
        EntityType::Arc(e) => (&e.normal, e.center.z),
        EntityType::Circle(e) => (&e.normal, e.center.z),
        EntityType::LwPolyline(e) => (&e.normal, e.elevation),
        EntityType::Polyline2D(e) => (&e.normal, e.elevation),
        EntityType::Solid(e) => (&e.normal, e.first_corner.z),
        EntityType::Hatch(e) => (&e.normal, e.elevation),
        EntityType::Text(e) => (&e.normal, e.insertion_point.z),
        EntityType::Underlay(e) => (&e.normal, e.insertion_point.z),
        _ => return None,
    };
    Some(Affine::object(normal, elevation))
}

const ARBITRARY: f64 = 1.0 / 64.0;
const LEAST_INK: f64 = 0.15;
const OPAQUE: f64 = 0.5;
const THIN: f64 = 0.25;
const DENSE: f64 = 0.3;
const FAR: f64 = 1.0e5;
const NO_WIDTH: f64 = 10.0;
const FAINT: [&[u8]; 3] = [b"255", b"16777215", b"33554432"];

pub const AS_PRINTED: &str = "\
Drawings are read as they print on white paper. Whatever is on a layer that is off, frozen or set not to print, is \
white or nearly white, or is almost fully transparent does not count. Neither does what lies under a fill, a wipeout, \
a picture or a text mask drawn later, or what a clipped block cuts off. Colour 7 prints black.
";

#[derive(Clone, Copy)]
struct LayerLook {
    linetype: LinetypeClass,
    frozen: bool,
    shown: bool,
    ink: f64,
    solid: f64,
    weight: f64,
}

impl Default for LayerLook {
    fn default() -> Self {
        Self { linetype: LinetypeClass::Solid, frozen: false, shown: true, ink: 1.0, solid: 1.0, weight: THIN }
    }
}

#[derive(Clone)]
struct Look {
    layer: String,
    linetype: LinetypeClass,
    frozen: bool,
    shown: bool,
    ink: f64,
    solid: f64,
    weight: f64,
}

impl Look {
    fn paper() -> Self {
        Self {
            layer: String::new(),
            linetype: LinetypeClass::Solid,
            frozen: false,
            shown: true,
            ink: 1.0,
            solid: 1.0,
            weight: THIN,
        }
    }

    fn opaque(&self) -> bool {
        self.shown && !self.frozen && self.solid >= OPAQUE
    }

    fn visible(&self) -> bool {
        self.shown && !self.frozen && self.ink * self.solid >= LEAST_INK
    }
}

fn ink(color: Color) -> Option<f64> {
    match color {
        Color::Rgb { r, g, b } => Some(1.0 - f64::from(r.min(g).min(b)) / 255.0),
        Color::Index(255) => Some(0.0),
        Color::Index(_) => Some(1.0),
        Color::ByLayer | Color::ByBlock | Color::None => None,
    }
}

fn solid(t: Transparency) -> Option<f64> {
    t.explicit_alpha().map(|a| 1.0 - f64::from(a) / 255.0)
}

fn white_words(text: &str) -> bool {
    let code = |mark: &str| {
        text.split(mark).skip(1).filter_map(|t| t.split(';').next()?.trim().parse::<i64>().ok()).collect::<Vec<_>>()
    };
    let faint = |c: Color| ink(c).is_some_and(|v| v < LEAST_INK);
    code("\\C").contains(&255) || code("\\c").into_iter().any(|v| faint(Color::from_true_color_value(v as i32)))
}

struct LiftCtx<'a> {
    doc: &'a CadDocument,
    limits: &'a Limits,
    layers: HashMap<String, LayerLook>,
    dim_lfac_map: HashMap<String, f64>,
    segs: Vec<Seg2D>,
    texts: Vec<TextFact>,
    attributes: Vec<AttribFact>,
    dims: Vec<DimFact>,
    hatches: Vec<HatchFact>,
    viewports: Vec<ViewportFact>,
    entity_count: usize,
    rounds: Vec<Round>,
    hatch_seg_count: usize,
    visiting_blocks: Vec<String>,
    covers: Vec<Cover>,
    clips: Vec<Rc<Loop>>,
    order: HashMap<Handle, &'a SortEntitiesTable>,
    erase: Option<f64>,
}

impl<'a> LiftCtx<'a> {
    fn check_pt(&self, p: [f64; 2]) -> bool {
        p[0].is_finite()
            && p[1].is_finite()
            && p[0].abs() < self.limits.max_bbox_extent
            && p[1].abs() < self.limits.max_bbox_extent
    }

    fn check_entity_budget(&mut self) -> Result<()> {
        self.entity_count += 1;
        if self.entity_count > self.limits.max_entities_per_sheet {
            return Err(Error::LimitExceeded {
                kind: "entities",
                detail: format!("exceeded {}", self.limits.max_entities_per_sheet),
            });
        }
        Ok(())
    }

    fn check_seg_budget(&self) -> Result<()> {
        if self.segs.len() > self.limits.max_flat_prims_per_sheet {
            return Err(Error::LimitExceeded {
                kind: "flat_prims",
                detail: format!("exceeded {}", self.limits.max_flat_prims_per_sheet),
            });
        }
        Ok(())
    }

    fn look(&self, common: &EntityCommon, parent: &Look) -> Look {
        let up = common.layer.trim().to_ascii_uppercase();
        let floating = (up.is_empty() || up == "0") && !parent.layer.is_empty();
        let layer = if floating { parent.layer.clone() } else { up };
        let own = self.layers.get(&layer).copied().unwrap_or_default();
        let raw = common.linetype.trim();
        let linetype = if raw.eq_ignore_ascii_case("BYBLOCK") {
            parent.linetype
        } else if raw.is_empty() || raw.eq_ignore_ascii_case("BYLAYER") {
            own.linetype
        } else {
            classify_linetype(self.doc, raw)
        };
        let ink = if common.color == Color::ByBlock { parent.ink } else { ink(common.color).unwrap_or(own.ink) };
        let solid = if common.transparency == Transparency::ByBlock {
            parent.solid
        } else {
            solid(common.transparency).unwrap_or(own.solid)
        };
        Look {
            layer,
            linetype,
            frozen: own.frozen || parent.frozen || common.invisible,
            shown: own.shown,
            ink,
            solid,
            weight: common.line_weight.millimeters().unwrap_or(own.weight),
        }
    }

    fn push_seg(&mut self, a: [f64; 2], b: [f64; 2], layer: &str, lt: LinetypeClass) {
        if !self.check_pt(a) || !self.check_pt(b) {
            return;
        }
        if let Some(half) = self.erase {
            let over = self.drawn();
            self.cover(vec![strip(a, b, half)], false, false, over);
            return;
        }
        let parts = if self.clips.is_empty() { vec![(a, b)] } else { clip(a, b, &self.clips) };
        for (a, b) in parts {
            self.segs.push(Seg2D { a, b, layer: layer.to_string(), linetype: lt, visible: true });
        }
    }

    fn drawn(&self) -> Drawn {
        Drawn {
            segs: self.segs.len(),
            texts: self.texts.len(),
            attributes: self.attributes.len(),
            dims: self.dims.len(),
            hatches: self.hatches.len(),
        }
    }

    fn cover(&mut self, loops: Vec<Loop>, nested: bool, inked: bool, over: Drawn) {
        if over.segs > 0 {
            self.covers.push(Cover { loops, nested, inked, clips: self.clips.clone(), over });
        }
    }

    fn unclipped(&self, p: [f64; 2]) -> bool {
        self.clips.iter().all(|c| point_in_polygon(p, c))
    }

    fn stroke(&mut self, points: &[[f64; 3]], widths: &[[f64; 2]], closed: bool, xf: &Affine, look: &Look) {
        let n = points.len();
        if n < 2 {
            return;
        }
        let (over, scale) = (self.drawn(), xf.linear_scale());
        for i in 0..if closed { n } else { n - 1 } {
            let (p, q) = (points[i], points[(i + 1) % n]);
            if !p.iter().chain(&q).all(|v| v.is_finite()) {
                continue;
            }
            let mut parts = Vec::new();
            if p[2].abs() < 1e-6 {
                parts.push(([p[0], p[1]], [q[0], q[1]]));
            } else {
                let mut tmp = Vec::new();
                flatten_bulge([p[0], p[1]], [q[0], q[1]], p[2], &look.layer, look.linetype, &mut tmp);
                parts.extend(tmp.into_iter().map(|s| (s.a, s.b)));
            }
            let half = widths[i][0].max(widths[i][1]) * scale / 2.0;
            for (a, b) in parts {
                let (a, b) = (xf.apply(a), xf.apply(b));
                self.push_seg(a, b, &look.layer, look.linetype);
                if half > 1e-6 && half.is_finite() && self.check_pt(a) && self.check_pt(b) {
                    self.cover(vec![strip(a, b, half)], false, self.erase.is_none(), over);
                }
            }
        }
    }

    fn circle(&mut self, c: [f64; 2], r: f64, xf: &Affine, look: &Look) {
        if !r.is_finite() || r <= 1e-6 {
            return;
        }
        self.rounds.push(Round { c: xf.apply(c), r: r * xf.linear_scale(), full: true, linetype: look.linetype });
        let mut tmp = Vec::new();
        flatten_arc(c, r, 0.0, std::f64::consts::TAU, &look.layer, look.linetype, &mut tmp);
        for s in tmp {
            self.push_seg(xf.apply(s.a), xf.apply(s.b), &s.layer, s.linetype);
        }
    }

    fn sorted(&self, block: Handle, handles: Vec<Handle>) -> Vec<Handle> {
        let mut out = handles;
        if let Some(table) = self.order.get(&block).filter(|t| !t.is_empty()) {
            out.sort_by_key(|h| table.effective_sort_handle(*h).value());
        }
        out
    }

    fn filter(&self, common: &EntityCommon, xf: &Affine) -> Option<Loop> {
        let inside = |h: Handle, key: &str| match self.doc.objects.get(&h)? {
            ObjectType::Dictionary(d) => d.entries.iter().find(|e| e.0.eq_ignore_ascii_case(key)).map(|e| e.1),
            _ => None,
        };
        let h = inside(inside(common.xdictionary_handle?, "ACAD_FILTER")?, "SPATIAL")?;
        let ObjectType::SpatialFilter(f) = self.doc.objects.get(&h)? else { return None };
        let m = f.inverse_block_transform.m;
        let back = |p: [f64; 2]| [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][3]);
        let mut path: Loop = f.boundary_points.iter().map(|p| [p.x, p.y]).collect();
        if let [a, b] = path[..] {
            path = vec![a, [b[0], a[1]], b, [a[0], b[1]]];
        }
        let path: Loop = path.into_iter().map(|p| xf.put(back(p))).collect();
        (f.display_enabled && !path.is_empty()).then_some(path)
    }

    fn under(&mut self, name: &str, xf: &Affine, look: &Look, depth: usize) -> Result<()> {
        let up = name.trim().to_ascii_uppercase();
        let Some(br) = self.lookup_block(name).filter(|_| !up.is_empty()) else { return Ok(()) };
        if depth >= self.limits.max_insert_depth || self.visiting_blocks.contains(&up) {
            return Ok(());
        }
        let handles = self.sorted(br.handle, br.entity_handles.clone());
        let (over, first, rounds) = (self.drawn(), self.covers.len(), self.rounds.len());
        self.visiting_blocks.push(up);
        let result = handles
            .iter()
            .filter_map(|h| self.doc.get_entity(*h))
            .try_for_each(|e| self.lift_entity(e, xf, look, depth + 1, false));
        self.visiting_blocks.pop();
        for c in &mut self.covers[first..] {
            c.over = over;
        }
        self.segs.truncate(over.segs);
        self.texts.truncate(over.texts);
        self.attributes.truncate(over.attributes);
        self.dims.truncate(over.dims);
        self.hatches.truncate(over.hatches);
        self.rounds.truncate(rounds);
        result
    }

    fn picture(&mut self, frame: [Spot; 3], size: [f64; 2], path: &[[f64; 2]], inverted: bool, xf: &Affine) {
        let [o, u, v] = frame;
        let at = |p: [f64; 2]| {
            let (s, t) = (p[0] + 0.5, size[1] - p[1] - 0.5);
            xf.put([0, 1, 2].map(|i| o[i] + s * u[i] + t * v[i]))
        };
        let square = |a: [f64; 2], b: [f64; 2]| vec![at(a), at([b[0], a[1]]), at(b), at([a[0], b[1]])];
        let whole = square([-0.5, -0.5], [size[0] - 0.5, size[1] - 0.5]);
        let shown = match path {
            [] | [_] => whole.clone(),
            [a, b] => square(*a, *b),
            more => more.iter().map(|p| at(*p)).collect(),
        };
        let over = self.drawn();
        self.cover(if inverted { vec![whole, shown] } else { vec![shown] }, true, false, over);
    }

    fn cover_of(&mut self, entity: &EntityType, xf: &Affine, look: &Look) -> Result<()> {
        let over = self.drawn();
        let inked = look.visible();
        match entity {
            EntityType::Solid(q) => {
                let [a, b, c, d] = [&q.first_corner, &q.second_corner, &q.fourth_corner, &q.third_corner]
                    .map(|p| xf.apply([p.x, p.y]));
                self.cover(vec![vec![a, b, c, d]], false, inked, over);
            }
            EntityType::Hatch(h) => {
                let gap = |l: &acadrust::entities::HatchPatternLine| {
                    let (s, c) = l.angle.sin_cos();
                    (l.offset.y * c - l.offset.x * s).abs() * xf.linear_scale()
                };
                let full = h.is_solid || h.gradient_color.enabled || h.pattern.name.eq_ignore_ascii_case("SOLID");
                if full || h.pattern.lines.iter().any(|l| gap(l) < DENSE) {
                    let loops = self.hatch_loops(h, xf, &look.layer)?;
                    self.cover(loops, h.style != HatchStyleType::Ignore, inked, over);
                }
            }
            EntityType::Wipeout(w) => {
                let path: Vec<[f64; 2]> = w.clip_boundary_vertices.iter().map(|p| [p.x, p.y]).collect();
                let frame = [spot(&w.insertion_point), spot(&w.u_vector), spot(&w.v_vector)];
                let path = if w.clipping_enabled { &path[..] } else { &[] };
                self.picture(frame, [w.size.x, w.size.y], path, w.clip_mode == WipeoutClipMode::Inside, xf);
            }
            EntityType::RasterImage(w) => {
                let path: Vec<[f64; 2]> = w.clip_boundary.vertices.iter().map(|p| [p.x, p.y]).collect();
                let frame = [spot(&w.insertion_point), spot(&w.u_vector), spot(&w.v_vector)];
                let path = if w.clipping_enabled { &path[..] } else { &[] };
                self.picture(frame, [w.size.x, w.size.y], path, w.clip_boundary.clip_mode == ClipMode::Inside, xf);
            }
            EntityType::Ole2Frame(o) => {
                self.boxed([spot(&o.upper_left_corner), spot(&o.lower_right_corner)].into_iter(), xf);
            }
            EntityType::Underlay(u) => {
                let (s, c) = u.rotation.sin_cos();
                let at = |p: [f64; 2]| {
                    let (x, y) = (p[0] * u.x_scale, p[1] * u.y_scale);
                    xf.apply([u.insertion_point.x + c * x - s * y, u.insertion_point.y + s * x + c * y])
                };
                let mut path: Loop = u.clip_boundary_vertices.iter().map(|p| [p.x, p.y]).collect();
                if let [a, b] = path[..] {
                    path = square([a[0], a[1], b[0], b[1]]);
                }
                self.cover(vec![path.into_iter().map(at).collect()], false, false, over);
            }
            EntityType::MText(m) if m.background_fill_flags & 3 != 0 => {
                self.cover(vec![mask(m, xf)], false, false, over);
            }
            EntityType::MultiLeader(m) if m.context.background_mask_fill_on || m.context.background_fill_enabled => {
                let c = &m.context;
                let at = xf.put(spot(&c.text_location));
                let (w, h) = (c.text_width.max(c.text_height), c.text_boundary_height.max(c.text_height));
                let (w, h) = (w * xf.linear_scale(), h * xf.linear_scale());
                self.cover(vec![square([at[0], at[1] - h, at[0] + w, at[1]])], false, false, over);
            }
            _ if inked => {}
            EntityType::Ellipse(e) => {
                let (r, c) = (e.major_axis.length(), spot(&e.center));
                let corners = square([c[0] - r, c[1] - r, c[0] + r, c[1] + r]);
                self.cover(vec![corners.into_iter().map(|p| xf.put([p[0], p[1], c[2]])).collect()], false, false, over);
            }
            EntityType::Spline(e) => self.boxed(e.control_points.iter().chain(&e.fit_points).map(spot), xf),
            EntityType::Leader(e) => self.boxed(e.vertices.iter().map(spot), xf),
            EntityType::Polyline(e) => self.boxed(e.vertices.iter().map(|v| spot(&v.location)), xf),
            EntityType::MLine(e) => {
                if let Some((lo, hi)) = e.bounding_box() {
                    self.boxed([spot(&lo), spot(&hi)].into_iter(), xf);
                }
            }
            EntityType::Ray(e) => self.beam(spot(&e.base_point), spot(&e.direction), 0.0, xf, look),
            EntityType::XLine(e) => self.beam(spot(&e.base_point), spot(&e.direction), -FAR, xf, look),
            _ => {}
        }
        Ok(())
    }

    fn boxed(&mut self, points: impl Iterator<Item = Spot>, xf: &Affine) {
        let start = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let b = points
            .map(|p| xf.put(p))
            .fold(start, |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let over = self.drawn();
        if b.iter().all(|v| v.is_finite()) {
            self.cover(vec![square([b[0] - THIN, b[1] - THIN, b[2] + THIN, b[3] + THIN])], false, false, over);
        }
    }

    fn beam(&mut self, p: Spot, d: Spot, from: f64, xf: &Affine, look: &Look) {
        let d = unit(d).unwrap_or([0.0; 3]);
        let at = |t: f64| xf.put([0, 1, 2].map(|i| p[i] + t * d[i]));
        self.push_seg(at(from), at(FAR), &look.layer, look.linetype);
    }

    fn lookup_block<'b>(&'b self, name: &str) -> Option<&'b acadrust::tables::BlockRecord> {
        if let Some(br) = self.doc.block_records.get(name) {
            return Some(br);
        }
        self.doc.block_records.iter().find(|br| br.name.eq_ignore_ascii_case(name))
    }

    fn lift_entity(
        &mut self,
        entity: &EntityType,
        xf: &Affine,
        parent: &Look,
        depth: usize,
        allow_viewports: bool,
    ) -> Result<()> {
        self.check_entity_budget()?;
        let common = entity.as_entity().common();
        let look = self.look(common, parent);
        if look.frozen {
            return Ok(());
        }
        let own = own_plane(entity).map(|plane| xf.compose(&plane));
        let xf = own.as_ref().unwrap_or(xf);
        if !matches!(entity, EntityType::Insert(_)) {
            let pen = (look.weight / 2.0).max(THIN / 2.0);
            if look.opaque() {
                self.erase = (!look.visible()).then_some(pen);
                let result = self.cover_of(entity, xf, &look);
                self.erase = None;
                result?;
            }
            if !look.visible() {
                return self.unseen(entity, xf, &look, depth, pen);
            }
        }
        self.draw(entity, xf, &look, depth, allow_viewports)
    }

    fn unseen(&mut self, entity: &EntityType, xf: &Affine, look: &Look, depth: usize, pen: f64) -> Result<()> {
        match entity {
            EntityType::Line(_)
            | EntityType::LwPolyline(_)
            | EntityType::Polyline2D(_)
            | EntityType::Circle(_)
            | EntityType::Arc(_)
                if look.opaque() =>
            {
                self.erase = Some(pen);
                let result = self.draw(entity, xf, look, depth, false);
                self.erase = None;
                result
            }
            EntityType::Dimension(d) => self.under(&d.base().block_name, xf, look, depth),
            EntityType::Table(_) => self.draw(entity, xf, look, depth, false),
            _ => Ok(()),
        }
    }

    fn draw(
        &mut self,
        entity: &EntityType,
        xf: &Affine,
        look: &Look,
        depth: usize,
        allow_viewports: bool,
    ) -> Result<()> {
        let common = entity.as_entity().common();
        let (layer_up, linetype) = (look.layer.clone(), look.linetype);
        let rounds = self.rounds.len();

        match entity {
            EntityType::Line(l) => {
                let a = xf.put(spot(&l.start));
                let b = xf.put(spot(&l.end));
                self.push_seg(a, b, &layer_up, linetype);
            }
            EntityType::LwPolyline(pl) => {
                let points: Vec<_> = pl.vertices.iter().map(|v| [v.location.x, v.location.y, v.bulge]).collect();
                let wide = pl.constant_width;
                let widths: Vec<_> =
                    pl.vertices.iter().map(|v| [v.start_width.max(wide), v.end_width.max(wide)]).collect();
                self.stroke(&points, &widths, pl.is_closed, xf, look);
            }
            EntityType::Polyline2D(pl) => {
                let real = pl.vertices.iter().filter(|v| v.flags.bits() & 16 == 0);
                let points: Vec<_> = real.clone().map(|v| [v.location.x, v.location.y, v.bulge]).collect();
                let wide = pl.start_width.max(pl.end_width);
                let widths: Vec<_> = real.map(|v| [v.start_width.max(wide), v.end_width.max(wide)]).collect();
                self.stroke(&points, &widths, pl.flags.is_closed(), xf, look);
            }
            EntityType::Circle(c) => self.circle([c.center.x, c.center.y], c.radius, xf, look),
            EntityType::Arc(a) => {
                if a.radius.is_finite() && a.radius > 1e-6 {
                    self.rounds.push(Round {
                        c: xf.apply([a.center.x, a.center.y]),
                        r: a.radius * xf.linear_scale(),
                        full: false,
                        linetype,
                    });
                    let mut sweep = a.end_angle - a.start_angle;
                    if sweep <= 0.0 {
                        sweep += std::f64::consts::TAU;
                    }
                    let mut tmp = Vec::new();
                    flatten_arc(
                        [a.center.x, a.center.y],
                        a.radius,
                        a.start_angle,
                        sweep,
                        &layer_up,
                        linetype,
                        &mut tmp,
                    );
                    for s in tmp {
                        let p0 = xf.apply(s.a);
                        let p1 = xf.apply(s.b);
                        self.push_seg(p0, p1, &s.layer, s.linetype);
                    }
                }
            }
            EntityType::Text(t) => {
                let justified = !matches!(
                    (t.horizontal_alignment, t.vertical_alignment),
                    (TextHorizontalAlignment::Left, TextVerticalAlignment::Baseline)
                );
                let raw_pt = if justified { t.alignment_point.unwrap_or(t.insertion_point) } else { t.insertion_point };
                let pt = xf.apply([raw_pt.x, raw_pt.y]);
                if self.check_pt(pt) && self.unclipped(pt) {
                    self.texts.push(TextFact {
                        area: text_area(&t.value, &xf.turned([raw_pt.x, raw_pt.y], t.rotation), t.height, !justified),
                        text: t.value.trim().to_string(),
                        anchor: pt,
                        height: t.height * xf.linear_scale(),
                        layer: layer_up,
                    });
                }
            }
            EntityType::MText(m) => {
                let pt = xf.put(spot(&m.insertion_point));
                if self.check_pt(pt) && self.unclipped(pt) && !white_words(&m.value) {
                    self.texts.push(TextFact {
                        area: mtext_area(m, xf),
                        text: m.value.trim().to_string(),
                        anchor: pt,
                        height: m.height * xf.linear_scale(),
                        layer: layer_up,
                    });
                }
            }
            EntityType::AttributeEntity(att) => {
                self.lift_attrib(att, xf, look);
            }
            EntityType::Dimension(d) => {
                let at = |v: &Vector3| xf.put(spot(v));
                let own = xf.compose(&Affine::object(&d.base().normal, 0.0));
                let gap = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
                let Some((label, reach)) = self.dim_block(&d.base().block_name, xf, look) else {
                    return Ok(());
                };
                self.under(&d.base().block_name, xf, look, depth)?;
                let text_at = own.put(spot(&d.base().text_middle_point));
                if !self.unclipped(text_at) {
                    return Ok(());
                }
                let (kind, points, measured) = match &**d {
                    Dimension::Linear(x) => {
                        let (p, q) = (at(&x.first_point), at(&x.second_point));
                        let (s, c) = x.rotation.sin_cos();
                        let o = own.apply([0.0, 0.0]);
                        let u = own.apply([c, s]);
                        let u = [u[0] - o[0], u[1] - o[1]];
                        let n = u[0].hypot(u[1]).max(1e-12);
                        let m = ((q[0] - p[0]) * u[0] + (q[1] - p[1]) * u[1]) / n;
                        ("linear", vec![p, q], m.abs())
                    }
                    Dimension::Aligned(x) => {
                        let (p, q) = (at(&x.first_point), at(&x.second_point));
                        ("aligned", vec![p, q], gap(p, q))
                    }
                    Dimension::Radius(x) => {
                        let (p, q) = (at(&x.definition_point), at(&x.angle_vertex));
                        ("radius", vec![p, q], gap(p, q))
                    }
                    Dimension::Diameter(x) => {
                        let (p, q) = (at(&x.definition_point), at(&x.angle_vertex));
                        ("diameter", vec![p, q], gap(p, q))
                    }
                    Dimension::Angular2Ln(x) => {
                        let end = if x.definition_point == Default::default() {
                            &x.base.definition_point
                        } else {
                            &x.definition_point
                        };
                        let p = [&x.first_point, &x.second_point, &x.angle_vertex, end].map(at);
                        let angle = angle_between(p, own.put(spot(&x.dimension_arc)));
                        let stated = x.base.actual_measurement;
                        let other = 180.0 - angle;
                        let says = |v: f64| (stated - v).abs() < 0.1 || (stated.to_degrees() - v).abs() < 0.1;
                        ("angular", p.to_vec(), if says(other) && !says(angle) { other } else { angle })
                    }
                    Dimension::Angular3Pt(x) => {
                        let p = [&x.first_point, &x.second_point, &x.angle_vertex].map(at);
                        ("angular", p.to_vec(), x.measurement_degrees())
                    }
                    Dimension::Ordinate(x) => ("ordinate", vec![at(&x.feature_location)], x.measurement()),
                    Dimension::Arc(x) => {
                        let p = [&x.first_extension_point, &x.second_extension_point].map(at);
                        ("arc", p.to_vec(), x.measurement())
                    }
                    Dimension::LargeRadial(_) => ("radius", Vec::new(), 0.0),
                };
                let base = d.base();
                let raw = base.text.trim().to_string();
                let overridden = !raw.is_empty() && raw != "<>" && !raw.contains("<>");
                let style_up = base.style_name.trim().to_ascii_uppercase();
                let dimlfac =
                    own_lfac(common).unwrap_or_else(|| self.dim_lfac_map.get(&style_up).copied().unwrap_or(1.0));
                self.dims.push(DimFact {
                    kind: kind.to_string(),
                    measured,
                    raw_text: raw,
                    overridden,
                    layer: layer_up,
                    dimlfac,
                    style_name: base.style_name.clone(),
                    points,
                    text_at,
                    handle: format!("{:X}", common.handle.value()),
                    label,
                    reach,
                });
            }
            EntityType::Hatch(h) => {
                self.lift_hatch(h, xf, &layer_up)?;
            }
            EntityType::Viewport(vp) => {
                if allow_viewports && vp.id != 1 && vp.is_on() {
                    let scale = if vp.view_height.is_finite() && vp.view_height.abs() > 1e-10 {
                        vp.scale()
                    } else if vp.custom_scale.is_finite() && vp.custom_scale.abs() > 1e-12 {
                        vp.custom_scale
                    } else {
                        1.0
                    };
                    let center = [vp.center.x, vp.center.y];
                    if self.check_pt(center)
                        && vp.width.is_finite()
                        && vp.height.is_finite()
                        && vp.width > 0.0
                        && vp.height > 0.0
                        && scale.is_finite()
                    {
                        self.viewports.push(ViewportFact {
                            id: vp.id,
                            center,
                            width: vp.width,
                            height: vp.height,
                            scale,
                            view_height: vp.view_height,
                            layer: layer_up,
                        });
                    }
                }
            }
            EntityType::Table(t) => {
                let xf = xf.compose(&Affine::from_insert(spot(&t.insertion_point), [0.0; 3], [1.0; 3], 0.0, [0.0; 2]));
                self.under(&t.block_name, &xf, look, depth)?;
            }
            EntityType::Insert(ins) => {
                for att in &ins.attributes {
                    self.lift_attrib(att, xf, look);
                }

                let blk_up = ins.block_name.trim().to_ascii_uppercase();
                if blk_up.is_empty() {
                    return Ok(());
                }
                if self.visiting_blocks.iter().any(|b| b == &blk_up) {
                    return Err(Error::LimitExceeded {
                        kind: "insert_cycle",
                        detail: format!("cyclic block reference involving '{blk_up}'"),
                    });
                }
                if depth >= self.limits.max_insert_depth {
                    return Err(Error::LimitExceeded {
                        kind: "insert_depth",
                        detail: format!("block '{blk_up}' exceeded max_insert_depth {}", self.limits.max_insert_depth),
                    });
                }

                let Some(br) = self.lookup_block(&ins.block_name) else {
                    return Ok(());
                };
                let base_pt = spot(&br.base_point);
                let own = xf.compose(&Affine::object(&ins.normal, 0.0));
                let handles = self.sorted(br.handle, br.entity_handles.clone());
                if handles.is_empty() {
                    return Ok(());
                }

                let cols = usize::from(ins.column_count.max(1));
                let rows = usize::from(ins.row_count.max(1));
                if cols.saturating_mul(rows) > self.limits.max_entities_per_sheet {
                    return Err(Error::LimitExceeded {
                        kind: "minsert_array",
                        detail: format!(
                            "block '{blk_up}' array {cols}x{rows} exceeds {}",
                            self.limits.max_entities_per_sheet
                        ),
                    });
                }

                self.visiting_blocks.push(blk_up);
                let result = (|| -> Result<()> {
                    for r in 0..rows {
                        for c in 0..cols {
                            let child_xf = Affine::from_insert(
                                spot(&ins.insert_point),
                                base_pt,
                                [ins.x_scale(), ins.y_scale(), ins.z_scale()],
                                ins.rotation,
                                [c as f64 * ins.column_spacing, r as f64 * ins.row_spacing],
                            );
                            if !child_xf.is_finite() {
                                continue;
                            }
                            let combined = own.compose(&child_xf);
                            if !combined.is_finite() {
                                continue;
                            }
                            let path = self.filter(common, &combined);
                            let clips = self.clips.len();
                            self.clips.extend(path.map(Rc::new));
                            for h in &handles {
                                if let Some(child_ent) = self.doc.get_entity(*h) {
                                    self.lift_entity(child_ent, &combined, look, depth + 1, false)?;
                                }
                            }
                            self.clips.truncate(clips);
                        }
                    }
                    Ok(())
                })();
                self.visiting_blocks.pop();
                result?;
            }
            _ => {}
        }
        if self.erase.is_some() {
            self.rounds.truncate(rounds);
        }
        if self.covers.len() > self.limits.max_flat_prims_per_sheet {
            return Err(Error::LimitExceeded { kind: "covers", detail: "too many fills".into() });
        }
        self.check_seg_budget()
    }

    fn dim_block(&self, name: &str, xf: &Affine, parent: &Look) -> Option<(Option<TextFact>, Vec<[f64; 2]>)> {
        let mut label = None;
        let mut reach = Vec::new();
        let (mut lines, mut words) = ([0, 0], [0, 0]);
        let handles = self.lookup_block(name).map(|b| b.entity_handles.clone()).unwrap_or_default();
        for e in handles.iter().take(200).filter_map(|h| self.doc.get_entity(*h)) {
            let common = e.as_entity().common();
            let text = match e {
                EntityType::MText(m) => Some(&m.value),
                EntityType::Text(t) => Some(&t.value),
                _ => None,
            };
            let seen = self.look(common, parent).visible() && !text.is_some_and(|t| white_words(t));
            let count = match e {
                EntityType::Line(_) => &mut lines,
                _ if text.is_some() => &mut words,
                _ => continue,
            };
            count[usize::from(seen)] += 1;
            if !seen {
                continue;
            }
            match e {
                EntityType::Line(l) => reach.extend([xf.put(spot(&l.start)), xf.put(spot(&l.end))]),
                EntityType::MText(m) => {
                    label = Some(TextFact {
                        text: m.value.clone(),
                        anchor: xf.put(spot(&m.insertion_point)),
                        height: m.height * xf.linear_scale(),
                        layer: String::new(),
                        area: mtext_area(m, xf),
                    });
                }
                EntityType::Text(t) => {
                    let own = xf.compose(&Affine::object(&t.normal, t.insertion_point.z));
                    let at = [t.insertion_point.x, t.insertion_point.y];
                    label = Some(TextFact {
                        text: t.value.clone(),
                        anchor: own.apply(at),
                        height: t.height * own.linear_scale(),
                        layer: String::new(),
                        area: text_area(&t.value, &own.turned(at, t.rotation), t.height, true),
                    });
                }
                _ => {}
            }
        }
        if let Some(t) = &label {
            reach.extend([[t.area[0], t.area[1]], [t.area[2], t.area[3]]]);
        }
        let hidden = |n: [usize; 2]| n[0] > 0 && n[1] == 0;
        (!hidden(lines) && !hidden(words)).then_some((label, reach))
    }

    fn lift_attrib(&mut self, att: &acadrust::entities::AttributeEntity, xf: &Affine, parent: &Look) {
        let look = self.look(&att.common, parent);
        if att.flags.invisible || !look.visible() {
            return;
        }
        let layer_up = look.layer;
        let own = xf.compose(&Affine::object(&att.normal, 0.0));
        let (value, plane, raw_pt, raw_height) = if let Some(mtext) = att.embedded_mtext.as_deref() {
            (mtext.value.trim().to_string(), xf, spot(&mtext.insertion_point), mtext.height)
        } else {
            let justified = !matches!(
                (att.horizontal_alignment, att.vertical_alignment),
                (HorizontalAlignment::Left, VerticalAlignment::Baseline)
            );
            let p = if justified { att.alignment_point } else { att.insertion_point };
            (att.value.trim().to_string(), &own, spot(&p), att.height)
        };
        let anchor = plane.put(raw_pt);
        if !self.check_pt(anchor) || !self.unclipped(anchor) {
            return;
        }
        let height = raw_height * plane.linear_scale();
        self.attributes.push(AttribFact {
            tag: att.tag.trim().to_string(),
            value: value.clone(),
            anchor,
            height,
            layer: layer_up.clone(),
        });
        if !value.is_empty() {
            self.texts.push(TextFact {
                area: text_area(&att.value, &Affine { t: [anchor[0], anchor[1], 0.0], ..*plane }, raw_height, true),
                text: value,
                anchor,
                height,
                layer: layer_up,
            });
        }
    }

    fn hatch_loops(&mut self, h: &acadrust::entities::Hatch, xf: &Affine, layer_up: &str) -> Result<Vec<Loop>> {
        let mut loops: Vec<Vec<[f64; 2]>> = Vec::with_capacity(h.paths.len());
        for path in &h.paths {
            let mut poly: Vec<[f64; 2]> = Vec::new();
            for edge in &path.edges {
                match edge {
                    BoundaryEdge::Line(le) => {
                        push_loop_pt(&mut poly, xf.apply([le.start.x, le.start.y]));
                        push_loop_pt(&mut poly, xf.apply([le.end.x, le.end.y]));
                    }
                    BoundaryEdge::CircularArc(ca) => {
                        if ca.radius.is_finite() && ca.radius > 1e-9 {
                            let (start, sweep) = if ca.counter_clockwise {
                                let mut sw = ca.end_angle - ca.start_angle;
                                if sw <= 0.0 {
                                    sw += std::f64::consts::TAU;
                                }
                                (ca.start_angle, sw)
                            } else {
                                let mut sw = ca.start_angle - ca.end_angle;
                                if sw <= 0.0 {
                                    sw += std::f64::consts::TAU;
                                }
                                (ca.start_angle, -sw)
                            };
                            let steps = ((sweep.abs() * ca.radius / 0.5).ceil() as usize).clamp(8, 128);
                            for i in 0..=steps {
                                let ang = start + sweep * (i as f64 / steps as f64);
                                let p = [ca.center.x + ca.radius * ang.cos(), ca.center.y + ca.radius * ang.sin()];
                                push_loop_pt(&mut poly, xf.apply(p));
                            }
                        }
                    }
                    BoundaryEdge::EllipticArc(ea) => {
                        let mx = ea.major_axis_endpoint.x;
                        let my = ea.major_axis_endpoint.y;
                        let r_maj = (mx * mx + my * my).sqrt();
                        if r_maj.is_finite() && r_maj > 1e-9 {
                            let ux = mx / r_maj;
                            let uy = my / r_maj;
                            let vx = -uy * ea.minor_axis_ratio;
                            let vy = ux * ea.minor_axis_ratio;
                            let (start, sweep) = if ea.counter_clockwise {
                                let mut sw = ea.end_angle - ea.start_angle;
                                if sw <= 0.0 {
                                    sw += std::f64::consts::TAU;
                                }
                                (ea.start_angle, sw)
                            } else {
                                let mut sw = ea.start_angle - ea.end_angle;
                                if sw <= 0.0 {
                                    sw += std::f64::consts::TAU;
                                }
                                (ea.start_angle, -sw)
                            };
                            let steps = ((sweep.abs() * r_maj / 0.5).ceil() as usize).clamp(8, 128);
                            for i in 0..=steps {
                                let t = start + sweep * (i as f64 / steps as f64);
                                let ct = t.cos();
                                let st = t.sin();
                                let p = [
                                    ea.center.x + r_maj * (ct * ux + st * vx),
                                    ea.center.y + r_maj * (ct * uy + st * vy),
                                ];
                                push_loop_pt(&mut poly, xf.apply(p));
                            }
                        }
                    }
                    BoundaryEdge::Spline(sp) => {
                        if !sp.fit_points.is_empty() {
                            for fp in &sp.fit_points {
                                push_loop_pt(&mut poly, xf.apply([fp.x, fp.y]));
                            }
                        } else {
                            for cp in &sp.control_points {
                                push_loop_pt(&mut poly, xf.apply([cp.x, cp.y]));
                            }
                        }
                    }
                    BoundaryEdge::Polyline(pl) => {
                        let n = pl.vertices.len();
                        if n >= 2 {
                            let count = if pl.is_closed { n } else { n - 1 };
                            for i in 0..count {
                                let v0 = pl.vertices[i];
                                let v1 = pl.vertices[(i + 1) % n];
                                if v0.z.abs() < 1e-6 {
                                    push_loop_pt(&mut poly, xf.apply([v0.x, v0.y]));
                                    push_loop_pt(&mut poly, xf.apply([v1.x, v1.y]));
                                } else {
                                    let mut tmp = Vec::new();
                                    flatten_bulge(
                                        [v0.x, v0.y],
                                        [v1.x, v1.y],
                                        v0.z,
                                        layer_up,
                                        LinetypeClass::Solid,
                                        &mut tmp,
                                    );
                                    for s in tmp {
                                        push_loop_pt(&mut poly, xf.apply(s.a));
                                        push_loop_pt(&mut poly, xf.apply(s.b));
                                    }
                                }
                            }
                        }
                    }
                }
                self.hatch_seg_count = self.hatch_seg_count.saturating_add(poly.len());
                if self.hatch_seg_count > self.limits.max_hatch_segments {
                    return Err(Error::LimitExceeded {
                        kind: "hatch_segments",
                        detail: format!("exceeded {}", self.limits.max_hatch_segments),
                    });
                }
            }
            if poly.len() >= 2
                && let (Some(&first), Some(&last)) = (poly.first(), poly.last())
                && (first[0] - last[0]).abs() < 1e-9
                && (first[1] - last[1]).abs() < 1e-9
            {
                poly.pop();
            }
            if poly.len() >= 3 && poly.iter().all(|p| self.check_pt(*p)) {
                loops.push(poly);
            }
        }
        Ok(loops)
    }

    fn lift_hatch(&mut self, h: &acadrust::entities::Hatch, xf: &Affine, layer_up: &str) -> Result<()> {
        let loops = self.hatch_loops(h, xf, layer_up)?;
        let seen = self.clips.is_empty() || loops.iter().flatten().any(|p| self.unclipped(*p));
        if !loops.is_empty() && seen {
            let (signed_even_odd, abs_area) = even_odd_hatch_area(&loops);
            self.hatches.push(HatchFact {
                layer: layer_up.to_string(),
                pattern: h.pattern.name.clone(),
                is_solid: h.is_solid || h.pattern.name.eq_ignore_ascii_case("SOLID"),
                loops,
                signed_area_even_odd: signed_even_odd,
                abs_area,
            });
        }
        Ok(())
    }
}

fn angle_between([a, b, c, d]: [[f64; 2]; 4], arc: [f64; 2]) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let cross = |p: [f64; 2], q: [f64; 2]| p[0] * q[1] - p[1] * q[0];
    let k = cross(u, v);
    if k.abs() < 1e-9 {
        return 0.0;
    }
    let t = cross([c[0] - a[0], c[1] - a[1]], v) / k;
    let to = [arc[0] - a[0] - t * u[0], arc[1] - a[1] - t * u[1]];
    let side = (cross(to, v) / k).signum() * (cross(u, to) / k).signum();
    k.abs().atan2(side * (u[0] * v[0] + u[1] * v[1])).to_degrees()
}

fn square(b: [f64; 4]) -> Loop {
    vec![[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

fn spread(b: [f64; 4], xf: &Affine) -> [f64; 4] {
    let start = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    square(b)
        .into_iter()
        .map(|p| xf.apply(p))
        .fold(start, |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

fn shrunk(b: [f64; 4]) -> [f64; 4] {
    let (w, h) = (0.2 * (b[2] - b[0]), 0.2 * (b[3] - b[1]));
    [b[0] + w, b[1] + h, b[2] - w, b[3] - h]
}

fn spoken(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        match c {
            '{' | '}' => {}
            '\\' => match rest.next() {
                Some('P' | 'N' | 'X') => out.push('\n'),
                Some('~') => out.push(' '),
                Some('S') => out.extend(rest.by_ref().take_while(|c| *c != ';').filter(|c| *c != '^')),
                Some('A' | 'C' | 'c' | 'F' | 'f' | 'H' | 'W' | 'Q' | 'T' | 'p') => {
                    let _ = rest.by_ref().find(|c| *c == ';');
                }
                Some(c @ ('\\' | '{' | '}')) => out.push(c),
                _ => {}
            },
            c => out.push(c),
        }
    }
    out
}

fn paragraph(m: &acadrust::entities::MText, w: f64, h: f64, edge: f64) -> [f64; 4] {
    let place = m.attachment_point as i32;
    let (col, row) = ((place - 1).rem_euclid(3), (place - 1).div_euclid(3));
    let shift = [f64::from(1 - col) * w / 2.0, f64::from(row - 1) * h / 2.0];
    let (x, y) = (w / 2.0 + edge, h / 2.0 + edge);
    [shift[0] - x, shift[1] - y, shift[0] + x, shift[1] + y]
}

fn text_plane(m: &acadrust::entities::MText, xf: &Affine) -> Affine {
    let (s, c) = m.rotation.sin_cos();
    let x = m.dwg_x_direction.as_ref().map_or([c, s, 0.0], spot);
    let at = spot(&m.insertion_point);
    xf.compose(&Affine::plane(x, spot(&m.normal), at).unwrap_or(Affine { t: at, ..Affine::identity() }))
}

fn mask(m: &acadrust::entities::MText, xf: &Affine) -> Loop {
    let text = spoken(&crate::text::normal(&m.value));
    let given = m.rectangle_width > 0.0 && m.rectangle_width != NO_WIDTH;
    let w = if given { m.rectangle_width } else { text_width(&text, m.height) * 0.8 };
    let h = m.height * (1.0 + 1.67 * (text.lines().count().max(1) as f64 - 1.0));
    let edge = (m.background_scale - 1.0).clamp(0.0, 4.0) * m.height;
    let plane = text_plane(m, xf);
    square(paragraph(m, w, h, edge)).into_iter().map(|p| plane.apply(p)).collect()
}

fn text_width(text: &str, height: f64) -> f64 {
    text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64 * height * 0.75
}

fn text_area(text: &str, plane: &Affine, height: f64, from_left: bool) -> [f64; 4] {
    let w = text_width(crate::text::normal(text).trim(), height);
    let from = if from_left { [0.0, 0.0] } else { [-w / 2.0, -height / 2.0] };
    spread([from[0], from[1], from[0] + w, from[1] + height], plane)
}

fn mtext_area(m: &acadrust::entities::MText, xf: &Affine) -> [f64; 4] {
    let text = spoken(&crate::text::normal(&m.value));
    let rows = text.lines().count().max(1) as f64;
    let area = paragraph(m, text_width(&text, m.height), m.height * (1.0 + 1.5 * (rows - 1.0)), 0.0);
    spread(area, &text_plane(m, xf))
}

fn own_lfac(common: &acadrust::entities::EntityCommon) -> Option<f64> {
    let record = common.extended_data.get_record("ACAD")?;
    let mut found = None;
    let mut wanted = false;
    for v in &record.values {
        match v {
            acadrust::xdata::XDataValue::Integer16(code) => wanted = *code == 144,
            acadrust::xdata::XDataValue::Real(x) if wanted => {
                found = Some(*x);
                wanted = false;
            }
            _ => {}
        }
    }
    found.filter(|x| x.is_finite() && *x > 0.0)
}

fn push_loop_pt(poly: &mut Vec<[f64; 2]>, p: [f64; 2]) {
    if !p[0].is_finite() || !p[1].is_finite() {
        return;
    }
    if let Some(&last) = poly.last()
        && (last[0] - p[0]).abs() < 1e-9
        && (last[1] - p[1]).abs() < 1e-9
    {
        return;
    }
    poly.push(p);
}

pub fn signed_polygon_area(loop_pts: &[[f64; 2]]) -> f64 {
    let n = loop_pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..n {
        let a = loop_pts[i];
        let b = loop_pts[(i + 1) % n];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    0.5 * sum
}

pub fn point_in_polygon(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let cond_y = (a[1] > p[1]) != (b[1] > p[1]);
        if cond_y {
            let orient = orient2d_sign(a, b, p);
            let crosses_right = if b[1] > a[1] { orient > 0.0 } else { orient < 0.0 };
            if crosses_right {
                inside = !inside;
            }
        }
    }
    inside
}

fn even_odd_hatch_area(loops: &[Vec<[f64; 2]>]) -> (f64, f64) {
    let areas: Vec<f64> = loops.iter().map(|l| signed_polygon_area(l)).collect();
    let mut signed_even_odd = 0.0;
    for i in 0..loops.len() {
        let mag = areas[i].abs();
        if mag <= 1e-12 {
            continue;
        }
        let sample = loops[i][0];
        let mut depth = 0usize;
        for (j, other) in loops.iter().enumerate() {
            if i == j {
                continue;
            }
            if areas[j].abs() > mag && point_in_polygon(sample, other) {
                depth += 1;
            }
        }
        if depth.is_multiple_of(2) {
            signed_even_odd += mag;
        } else {
            signed_even_odd -= mag;
        }
    }
    (signed_even_odd, signed_even_odd.abs())
}

pub fn read_capped(path: &Path, limits: &Limits) -> Result<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(Error::InvalidGeometry(format!("{} is not a plain file", path.display())));
    }
    if meta.len() > limits.max_file_bytes {
        return Err(Error::LimitExceeded {
            kind: "file_bytes",
            detail: format!("{} > {}", meta.len(), limits.max_file_bytes),
        });
    }
    Ok(std::fs::read(path)?)
}

pub fn ingest_dxf_path(path: &Path, limits: &Limits) -> Result<SheetIR> {
    ingest_dxf_bytes(&path.display().to_string(), &read_capped(path, limits)?, limits)
}

fn settled(bytes: &[u8]) -> Vec<u8> {
    let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    let word = |l: &[u8]| std::str::from_utf8(l).map(|t| t.trim().to_string()).unwrap_or_default();
    let faint = |code: u32, v: i64| match code {
        62 => v.abs() == 255,
        420 => ink(Color::from_true_color_value(v as i32)).is_some_and(|i| i < LEAST_INK),
        _ => solid(Transparency::from_alpha_value(v as u32)).is_some_and(|s| s < LEAST_INK),
    };
    let mut given: [Vec<(usize, u32, bool)>; 2] = [Vec::new(), Vec::new()];
    let mut change: Vec<(usize, &'static [u8])> = Vec::new();
    for i in (0..=lines.len()).step_by(2) {
        let code = lines.get(i).filter(|l| l.len() < 12).and_then(|l| word(l).parse::<u32>().ok());
        if code == Some(0) || i + 1 >= lines.len() {
            for list in &mut given {
                if list.len() > 1 && list.iter().any(|g| g.2) {
                    change.extend(
                        list.iter().map(|g| (g.0, FAINT[usize::from(g.1 == 420) + 2 * usize::from(g.1 == 440)])),
                    );
                }
                list.clear();
            }
        } else if let Some(c @ (62 | 420 | 440)) = code
            && let Ok(v) = word(lines[i + 1]).parse::<i64>()
        {
            given[usize::from(c == 440)].push((i + 1, c, faint(c, v)));
        }
    }
    if change.is_empty() {
        return bytes.to_vec();
    }
    for (i, v) in change {
        lines[i] = v;
    }
    lines.join(&b'\n')
}

pub fn parse_doc(bytes: &[u8], limits: &Limits) -> Result<CadDocument> {
    if bytes.len() as u64 > limits.max_file_bytes {
        return Err(Error::LimitExceeded {
            kind: "file_bytes",
            detail: format!("{} > {}", bytes.len(), limits.max_file_bytes),
        });
    }
    let read = std::panic::catch_unwind(|| {
        if bytes.starts_with(b"AC10") {
            DwgReader::from_stream(Cursor::new(bytes.to_vec())).read().map_err(|e| Error::CadParse(e.to_string()))
        } else {
            DxfReader::from_reader(Cursor::new(settled(bytes)))
                .map_err(|e| Error::CadParse(e.to_string()))?
                .read()
                .map_err(|e| Error::CadParse(e.to_string()))
        }
    });
    read.unwrap_or_else(|_| Err(Error::CadParse("the reader stopped on this file".into())))
}

pub fn ingest_dxf_bytes(name: &str, bytes: &[u8], limits: &Limits) -> Result<SheetIR> {
    lift_doc(name, &parse_doc(bytes, limits)?, limits)
}

fn classify_linetype(doc: &CadDocument, name: &str) -> LinetypeClass {
    let up = name.trim().to_ascii_uppercase();
    if up.is_empty() || up == "CONTINUOUS" {
        return LinetypeClass::Solid;
    }
    if let Some(lt) = doc.line_types.iter().find(|l| l.name.eq_ignore_ascii_case(&up)) {
        let has_gap = lt.elements.iter().any(|e| e.length < 0.0);
        if !has_gap {
            return LinetypeClass::Solid;
        }
        let mut positive: Vec<i64> =
            lt.elements.iter().filter(|e| e.length > 0.0).map(|e| (e.length * 100.0).round() as i64).collect();
        let has_dot = lt.elements.iter().any(|e| e.length == 0.0);
        positive.sort_unstable();
        positive.dedup();
        return if has_dot || positive.len() > 1 { LinetypeClass::DashDot } else { LinetypeClass::Dashed };
    }
    if up.contains("CENTER") || up.contains("DASHDOT") {
        LinetypeClass::DashDot
    } else if up.contains("HIDDEN") || up.contains("DASH") {
        LinetypeClass::Dashed
    } else {
        LinetypeClass::Solid
    }
}

fn lift_doc(name: &str, doc: &CadDocument, limits: &Limits) -> Result<SheetIR> {
    let mut layers: HashMap<String, LayerLook> = HashMap::new();
    for layer in doc.layers.iter() {
        let name = layer.name.trim().to_ascii_uppercase();
        let look = LayerLook {
            linetype: classify_linetype(doc, &layer.line_type),
            frozen: layer.flags.frozen,
            shown: !layer.flags.off && layer.is_plottable && name != "DEFPOINTS",
            ink: ink(layer.color).unwrap_or(1.0),
            solid: solid(layer.transparency).unwrap_or(1.0),
            weight: layer.line_weight.millimeters().unwrap_or(THIN),
        };
        layers.insert(name, look);
    }

    let mut dim_lfac_map: HashMap<String, f64> = HashMap::new();
    for ds in doc.dim_styles.iter() {
        let lfac = if ds.dimlfac.is_finite() && ds.dimlfac.abs() > 1e-12 { ds.dimlfac } else { 1.0 };
        dim_lfac_map.insert(ds.name.trim().to_ascii_uppercase(), lfac);
    }

    let order = doc
        .objects
        .values()
        .filter_map(|o| match o {
            ObjectType::SortEntitiesTable(t) => Some((t.block_owner_handle, t)),
            _ => None,
        })
        .collect();

    let mut ctx = LiftCtx {
        doc,
        limits,
        layers,
        dim_lfac_map,
        segs: Vec::new(),
        texts: Vec::new(),
        attributes: Vec::new(),
        dims: Vec::new(),
        hatches: Vec::new(),
        viewports: Vec::new(),
        entity_count: 0,
        rounds: Vec::new(),
        hatch_seg_count: 0,
        visiting_blocks: Vec::new(),
        covers: Vec::new(),
        clips: Vec::new(),
        order,
        erase: None,
    };

    let identity = Affine::identity();
    let paper = Look::paper();
    let has_model_space = doc.block_records.get("*Model_Space").is_some_and(|br| !br.entity_handles.is_empty());

    if has_model_space {
        let space = doc.block_records.get("*Model_Space").map_or(Handle::NULL, |b| b.handle);
        let handles = doc.model_space_entities().map(|e| e.as_entity().common().handle).collect();
        for entity in ctx.sorted(space, handles).into_iter().filter_map(|h| doc.get_entity(h)) {
            ctx.lift_entity(entity, &identity, &paper, 0, true)?;
        }
        for br in doc.block_records.iter() {
            if br.is_paper_space() {
                for h in &br.entity_handles {
                    if let Some(ent) = doc.get_entity(*h)
                        && matches!(ent, EntityType::Viewport(_))
                    {
                        ctx.lift_entity(ent, &identity, &paper, 0, true)?;
                    }
                }
            }
        }
    } else {
        for entity in doc.entities() {
            ctx.lift_entity(entity, &identity, &paper, 0, true)?;
        }
    }

    let insunits_code = doc.header.insertion_units;
    let insunits_mm = insunits_code == 4;

    let covers = Covers::new(std::mem::take(&mut ctx.covers));
    let corners = |b: [f64; 4]| square(b);
    let texts = ctx.texts.into_iter().enumerate();
    let texts = texts.filter(|(i, t)| !covers.hides(&corners(shrunk(t.area)), |d| *i < d.texts)).map(|t| t.1).collect();
    let attributes = ctx.attributes.into_iter().enumerate();
    let attributes =
        attributes.filter(|(i, t)| !covers.hides(&[t.anchor], |d| *i < d.attributes)).map(|t| t.1).collect();
    let label = |d: &DimFact| d.label.as_ref().map_or(vec![d.text_at], |l| corners(shrunk(l.area)));
    let dims = ctx.dims.into_iter().enumerate();
    let dims = dims.filter(|(i, t)| !covers.hides(&label(t), |d| *i < d.dims)).map(|t| t.1).collect();
    let hatches = ctx.hatches.into_iter().enumerate();
    let hatches = hatches.filter(|(i, t)| !covers.hides(&t.loops.concat(), |d| *i < d.hatches)).map(|t| t.1).collect();
    ctx.segs = covers.segs(ctx.segs)?;

    let indexed: Vec<IndexedSeg> =
        ctx.segs.iter().enumerate().map(|(idx, s)| IndexedSeg { idx, a: s.a, b: s.b }).collect();
    let rtree = RTree::bulk_load(indexed);

    Ok(SheetIR {
        name: name.to_string(),
        insunits_mm,
        insunits_code,
        segs: ctx.segs,
        texts,
        attributes,
        dims,
        hatches,
        viewports: ctx.viewports,
        rtree,
        entity_count: ctx.entity_count,
        rounds: ctx.rounds,
    })
}

fn flatten_arc(
    center: [f64; 2],
    radius: f64,
    start_rad: f64,
    sweep_rad: f64,
    layer: &str,
    lt: LinetypeClass,
    out: &mut Vec<Seg2D>,
) {
    let chord = 2.0 * (1.0 - (0.01 / radius).min(0.5)).acos();
    let steps = ((sweep_rad.abs() / chord).ceil() as usize).clamp(16, 720);
    let mut prev = [center[0] + radius * start_rad.cos(), center[1] + radius * start_rad.sin()];
    for i in 1..=steps {
        let ang = start_rad + sweep_rad * (i as f64 / steps as f64);
        let cur = [center[0] + radius * ang.cos(), center[1] + radius * ang.sin()];
        out.push(Seg2D { a: prev, b: cur, layer: layer.to_string(), linetype: lt, visible: true });
        prev = cur;
    }
}

fn flatten_bulge(a: [f64; 2], b: [f64; 2], bulge: f64, layer: &str, lt: LinetypeClass, out: &mut Vec<Seg2D>) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let chord = (dx * dx + dy * dy).sqrt();
    if chord < 1e-9 {
        return;
    }
    let sweep = 4.0 * bulge.atan();
    let radius = chord / (2.0 * (sweep / 2.0).sin().abs());
    let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
    let offset = chord * (1.0 - bulge * bulge) / (4.0 * bulge);
    let ux = dx / chord;
    let uy = dy / chord;
    let center = [mid[0] - uy * offset, mid[1] + ux * offset];
    let start = (a[1] - center[1]).atan2(a[0] - center[0]);
    flatten_arc(center, radius, start, sweep, layer, lt, out);
}

pub fn orient2d_sign(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    robust::orient2d(
        robust::Coord { x: a[0], y: a[1] },
        robust::Coord { x: b[0], y: b[1] },
        robust::Coord { x: c[0], y: c[1] },
    )
}

pub fn pt_to_seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-18 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    let px = a[0] + t * dx;
    let py = a[1] + t * dy;
    ((p[0] - px).powi(2) + (p[1] - py).powi(2)).sqrt()
}

pub fn write_dxf_2d(segs: &[Seg2D], texts: &[TextFact]) -> String {
    let mut out = String::with_capacity(segs.len() * 80 + 1024);
    out.push_str(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n9\n$MEASUREMENT\n70\n1\n0\nENDSEC\n",
    );
    out.push_str("0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n3\n");
    out.push_str("0\nLTYPE\n2\nCONTINUOUS\n70\n0\n3\nSolid\n72\n65\n73\n0\n40\n0.0\n");
    out.push_str("0\nLTYPE\n2\nDASHED\n70\n0\n3\nDashed\n72\n65\n73\n2\n40\n6.0\n49\n4.0\n74\n0\n49\n-2.0\n74\n0\n");
    out.push_str("0\nLTYPE\n2\nCENTER\n70\n0\n3\nCenter\n72\n65\n73\n4\n40\n12.0\n49\n7.0\n74\n0\n49\n-2.0\n74\n0\n49\n1.0\n74\n0\n49\n-2.0\n74\n0\n");
    out.push_str("0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");

    for s in segs {
        let lt = match s.linetype {
            LinetypeClass::Solid => "CONTINUOUS",
            LinetypeClass::Dashed => "DASHED",
            LinetypeClass::DashDot => "CENTER",
        };
        let _ = writeln!(
            out,
            "0\nLINE\n8\n{}\n6\n{}\n10\n{:.6}\n20\n{:.6}\n30\n0.0\n11\n{:.6}\n21\n{:.6}\n31\n0.0",
            s.layer, lt, s.a[0], s.a[1], s.b[0], s.b[1]
        );
    }
    for t in texts {
        let _ = writeln!(
            out,
            "0\nTEXT\n8\n{}\n10\n{:.6}\n20\n{:.6}\n30\n0.0\n40\n{:.3}\n1\n{}",
            t.layer, t.anchor[0], t.anchor[1], t.height, t.text
        );
    }
    out.push_str("0\nENDSEC\n0\nEOF\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dxf_wrap(tables: &str, blocks: &str, entities: &str) -> Vec<u8> {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1027\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
             0\nSECTION\n2\nTABLES\n{tables}0\nENDSEC\n\
             0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
             0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        )
        .into_bytes()
    }

    #[test]
    fn cyclic_block_bomb_rejected_cleanly() {
        let blocks = "\
0\nBLOCK\n8\n0\n2\nBLK_A\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nINSERT\n8\n0\n2\nBLK_B\n10\n10.0\n20\n0.0\n30\n0.0\n\
0\nENDBLK\n\
0\nBLOCK\n8\n0\n2\nBLK_B\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nINSERT\n8\n0\n2\nBLK_A\n10\n10.0\n20\n0.0\n30\n0.0\n\
0\nENDBLK\n";
        let entities = "0\nINSERT\n8\n0\n2\nBLK_A\n10\n0.0\n20\n0.0\n30\n0.0\n";
        let bytes = dxf_wrap("", blocks, entities);
        let res = ingest_dxf_bytes("bomb.dxf", &bytes, &Limits::default());
        assert!(matches!(res, Err(Error::LimitExceeded { kind: "insert_cycle" | "insert_depth", .. })));
    }

    #[test]
    fn deep_block_recursion_respects_max_insert_depth() {
        let mut blocks = String::new();
        for i in 0..18usize {
            let _ = write!(blocks, "0\nBLOCK\n8\n0\n2\nLVL_{i}\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n");
            if i + 1 < 18 {
                let _ = write!(blocks, "0\nINSERT\n8\n0\n2\nLVL_{}\n10\n1.0\n20\n0.0\n30\n0.0\n", i + 1);
            } else {
                blocks.push_str("0\nLINE\n8\nVISIBLE\n10\n0.0\n20\n0.0\n30\n0.0\n11\n5.0\n21\n0.0\n31\n0.0\n");
            }
            blocks.push_str("0\nENDBLK\n");
        }
        let entities = "0\nINSERT\n8\n0\n2\nLVL_0\n10\n0.0\n20\n0.0\n30\n0.0\n";
        let bytes = dxf_wrap("", &blocks, entities);
        let res = ingest_dxf_bytes("deep.dxf", &bytes, &Limits::default());
        assert!(matches!(res, Err(Error::LimitExceeded { kind: "insert_depth", .. })));
    }

    #[test]
    fn justified_text_uses_alignment_point_anchor() -> Result<()> {
        let entities = "\
0\nTEXT\n8\nANNO\n10\n0.0\n20\n0.0\n30\n0.0\n40\n3.5\n1\nCENTERED\n72\n1\n11\n50.0\n21\n25.0\n31\n0.0\n73\n0\n";
        let bytes = dxf_wrap("", "", entities);
        let ir = ingest_dxf_bytes("text.dxf", &bytes, &Limits::default())?;
        assert_eq!(ir.texts.len(), 1);
        assert_eq!(ir.texts[0].text, "CENTERED");
        assert!((ir.texts[0].anchor[0] - 50.0).abs() < 1e-6);
        assert!((ir.texts[0].anchor[1] - 25.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn fake_hidden_continuous_linetype_classified_as_solid() -> Result<()> {
        let tables = "\
0\nTABLE\n2\nLTYPE\n70\n1\n\
0\nLTYPE\n2\nHIDDEN\n70\n0\n3\nSpoof solid\n72\n65\n73\n1\n40\n10.0\n49\n10.0\n74\n0\n\
0\nENDTAB\n";
        let entities = "\
0\nLINE\n8\nHIDDEN\n6\nHIDDEN\n10\n0.0\n20\n0.0\n30\n0.0\n11\n20.0\n21\n0.0\n31\n0.0\n";
        let bytes = dxf_wrap(tables, "", entities);
        let ir = ingest_dxf_bytes("fake_hidden.dxf", &bytes, &Limits::default())?;
        assert_eq!(ir.segs.len(), 1);
        assert_eq!(ir.segs[0].linetype, LinetypeClass::Solid);
        Ok(())
    }

    #[test]
    fn insert_flattens_geometry_and_extracts_justified_attrib() -> Result<()> {
        let blocks = "\
0\nBLOCK\n8\n0\n2\nTITLE\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n\
0\nLINE\n8\n0\n10\n0.0\n20\n0.0\n30\n0.0\n11\n10.0\n21\n0.0\n31\n0.0\n\
0\nENDBLK\n";
        let entities = "\
0\nINSERT\n8\nFRAME\n66\n1\n2\nTITLE\n10\n100.0\n20\n50.0\n30\n0.0\n\
0\nATTRIB\n8\nFRAME\n10\n0.0\n20\n0.0\n30\n0.0\n40\n3.0\n1\nPN-42\n2\nPART_NO\n70\n0\n72\n1\n11\n105.0\n21\n55.0\n31\n0.0\n74\n0\n\
0\nSEQEND\n8\nFRAME\n";
        let bytes = dxf_wrap("", blocks, entities);
        let ir = ingest_dxf_bytes("insert_attrib.dxf", &bytes, &Limits::default())?;
        assert_eq!(ir.segs.len(), 1);
        assert!((ir.segs[0].a[0] - 100.0).abs() < 1e-6);
        assert!((ir.segs[0].b[0] - 110.0).abs() < 1e-6);
        assert_eq!(ir.segs[0].layer, "FRAME");
        assert_eq!(ir.attributes.len(), 1);
        assert_eq!(ir.attributes[0].tag, "PART_NO");
        assert_eq!(ir.attributes[0].value, "PN-42");
        assert!((ir.attributes[0].anchor[0] - 105.0).abs() < 1e-6);
        assert!((ir.attributes[0].anchor[1] - 55.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn viewport_skips_sheet_id1_and_off_viewports() -> Result<()> {
        let entities = "\
0\nVIEWPORT\n8\nVPORTS\n69\n1\n68\n1\n90\n32768\n10\n100.0\n20\n100.0\n30\n0.0\n40\n297.0\n41\n210.0\n45\n210.0\n\
0\nVIEWPORT\n8\nVPORTS\n69\n2\n68\n0\n90\n131072\n10\n50.0\n20\n50.0\n30\n0.0\n40\n80.0\n41\n60.0\n45\n120.0\n\
0\nVIEWPORT\n8\nVPORTS\n69\n3\n68\n2\n90\n32768\n10\n150.0\n20\n120.0\n30\n0.0\n40\n100.0\n41\n80.0\n45\n160.0\n";
        let bytes = dxf_wrap("", "", entities);
        let ir = ingest_dxf_bytes("vports.dxf", &bytes, &Limits::default())?;
        assert_eq!(ir.viewports.len(), 1);
        assert_eq!(ir.viewports[0].id, 3);
        assert!((ir.viewports[0].center[0] - 150.0).abs() < 1e-6);
        assert!((ir.viewports[0].scale - 0.5).abs() < 1e-6);
        Ok(())
    }
}
