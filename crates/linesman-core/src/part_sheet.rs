use crate::draw::{CENTER, DIMS, FRAME, HIDDEN, Measure, OUTLINE, Pt, Sheet, TEXT, polar};
use crate::iso286;
use crate::part::{Curve, DimPlan, Kind, PartPlan, Side, arrange};
use crate::text::plain;

pub const FRAME_BOX: [f64; 4] = [20.0, 10.0, 410.0, 287.0];
pub const TITLE_BOX: [f64; 4] = [230.0, 10.0, 410.0, 50.0];
const HEIGHT: f64 = 2.5;
const WIDE: f64 = 0.85;
const AIR: f64 = 0.8;
const REACH: f64 = 25.0;
const LANE: f64 = 3.0;

type Area = [f64; 4];

pub fn hit(a: Area, b: Area) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}

pub fn within(a: Area, b: Area, tol: f64) -> bool {
    a[0] >= b[0] - tol && a[1] >= b[1] - tol && a[2] <= b[2] + tol && a[3] <= b[3] + tol
}

pub fn seg_hits(a: Pt, b: Pt, area: Area) -> bool {
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for i in 0..2 {
        let d = b[i] - a[i];
        if d.abs() < 1e-12 {
            if a[i] <= area[i] || a[i] >= area[i + 2] {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((area[i] - a[i]) / d, (area[i + 2] - a[i]) / d);
        lo = lo.max(t0.min(t1));
        hi = hi.min(t0.max(t1));
    }
    lo < hi
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub id: String,
    pub text_at: Pt,
}

#[derive(Clone, Debug)]
pub struct Drafted {
    pub sheet: Sheet,
    pub views: Vec<(Side, Pt)>,
    pub dims: Vec<Placed>,
}

pub fn wording(d: &DimPlan) -> (String, String) {
    let times = if d.times > 1 { format!("{}x ", d.times) } else { String::new() };
    let mark = match d.kind {
        Kind::Diameter => "%%c",
        Kind::Radius => "R",
        _ => "",
    };
    let unit = if d.kind == Kind::Angular { "%%d" } else { "" };
    let mut fit = String::new();
    if let Some(f) = &d.fit {
        match iso286::limits(f, d.value).filter(|_| d.deviations) {
            Some((up, low)) => {
                let sign = |v: f64| if v > 0.0 { format!("+{}", plain(v)) } else { plain(v) };
                fit = format!(" {}/{}", sign(up), sign(low));
            }
            None => fit.clone_from(f),
        }
    }
    let of = |value: &str| format!("{times}{mark}{value}{unit}{fit}");
    (of("<>"), of(&plain(d.value)))
}

struct Desk {
    solid: Vec<(Pt, Pt)>,
    taken: Vec<Area>,
    lanes: Vec<Area>,
}

impl Desk {
    fn free(&self, area: Area) -> bool {
        let wide = [area[0] - AIR, area[1] - AIR, area[2] + AIR, area[3] + AIR];
        within(wide, FRAME_BOX, 0.0)
            && !hit(wide, TITLE_BOX)
            && !self.taken.iter().any(|t| hit(wide, *t))
            && !self.solid.iter().any(|(a, b)| seg_hits(*a, *b, wide))
    }

    fn put(&mut self, spots: impl Iterator<Item = Pt>, text: &str, reach: impl Fn(Pt) -> Vec<Pt>) -> Option<Pt> {
        let w = crate::text::normal(text).chars().count() as f64 * HEIGHT * WIDE;
        let around = |c: Pt| [c[0] - w / 2.0, c[1] - HEIGHT / 2.0, c[0] + w / 2.0, c[1] + HEIGHT / 2.0];
        let clear = |c: Pt| {
            let mut all = around(c);
            for p in reach(c) {
                all = [all[0].min(p[0]), all[1].min(p[1]), all[2].max(p[0]), all[3].max(p[1])];
            }
            within(all, FRAME_BOX, 0.0) && !hit(all, TITLE_BOX)
        };
        let at = spots.into_iter().find(|c| self.free(around(*c)) && clear(*c))?;
        self.taken.push(around(at));
        Some(at)
    }
}

fn ring(c: Pt, from: f64, to: f64, first: f64) -> impl Iterator<Item = Pt> {
    let steps = ((to - from) / 3.0) as usize;
    (0..=steps).flat_map(move |i| {
        (0..24).map(move |k| {
            let turn = f64::from((k + 1) / 2) * 15.0 * if k % 2 == 0 { 1.0 } else { -1.0 };
            polar(c, from + 3.0 * i as f64, first + turn)
        })
    })
}

pub fn draft(plan: &PartPlan) -> Option<Drafted> {
    let s = plan.scale;
    let sizes: Vec<(Side, f64, f64)> = plan.views.iter().map(|v| (v.side, v.w, v.h)).collect();
    let spots = arrange(&sizes, s)?;
    let mut sheet = Sheet { ents: Vec::new(), lfac: 1.0 / s, text_height: HEIGHT };
    let f = FRAME_BOX;
    sheet.rect(f[0], f[1], f[2] - f[0], f[3] - f[1], FRAME);
    let t = TITLE_BOX;
    sheet.rect(t[0], t[1], t[2] - t[0], t[3] - t[1], FRAME);
    for (i, (name, value)) in plan.title().iter().enumerate() {
        sheet.text(
            [t[0] + 5.0, t[3] - 11.0 - 11.0 * i as f64],
            3.5,
            &format!("{}: {value}", name.to_uppercase()),
            TEXT,
        );
    }
    let mut desk = Desk { solid: Vec::new(), taken: Vec::new(), lanes: Vec::new() };
    for (v, at) in plan.views.iter().zip(&spots) {
        let on = |p: Pt| [at[0] + s * p[0], at[1] + s * p[1]];
        for (curves, layer) in [(&v.outline, OUTLINE), (&v.hidden, HIDDEN), (&v.center, CENTER)] {
            for c in curves {
                match *c {
                    Curve::Line(a, b) => sheet.line(on(a), on(b), layer),
                    Curve::Arc { c, r, from, to } if to - from >= 360.0 => sheet.circle(on(c), r * s, layer),
                    Curve::Arc { c, r, from, to } => {
                        sheet.ents.push(crate::draw::Ent::Arc { c: on(c), r: r * s, from, to, layer });
                    }
                }
                if layer != CENTER {
                    desk.solid.extend(c.points(s).windows(2).map(|w| (on(w[0]), on(w[1]))));
                }
            }
        }
        if !v.hatch.is_empty() {
            let loops = v.hatch.iter().map(|l| l.iter().map(|p| on(*p)).collect()).collect();
            sheet.ents.push(crate::draw::Ent::Hatch { loops });
        }
        if v.side == Side::Front && !v.hatch.is_empty() {
            let mid = at[0] + s * v.w / 2.0;
            let spots = (0..20).map(|k| [mid, at[1] - 6.0 - 3.0 * f64::from(k)]);
            let c = desk.put(spots, "A-A ", |_| Vec::new())?;
            sheet.text([c[0] - 3.0, c[1] - HEIGHT / 2.0], HEIGHT, "A-A", TEXT);
        }
    }
    let mut dims = Vec::new();
    let mut order: Vec<&DimPlan> = plan.dims.iter().collect();
    order.sort_by_key(|d| {
        let marked = plan.finish.iter().any(|f| f.0 == d.id);
        (!marked, matches!(d.kind, Kind::Diameter | Kind::Radius))
    });
    for d in order {
        let n = plan.views.iter().position(|v| v.side == d.side)?;
        let (v, at) = (&plan.views[n], spots[n]);
        let on = |p: Pt| [at[0] + s * p[0], at[1] + s * p[1]];
        let (x0, y0, x1, y1) = (at[0], at[1], at[0] + s * v.w, at[1] + s * v.h);
        let (text, shown) = wording(d);
        let (measure, place) = match d.measure {
            Measure::Across { p1, p2, vertical } => {
                let (a, b) = (on(p1), on(p2));
                let half = crate::text::normal(&shown).chars().count() as f64 * HEIGHT * WIDE / 2.0;
                let mut list = Vec::new();
                for k in 0..40 {
                    let out = 6.0 + 3.5 * f64::from(k);
                    for along in 0..9 {
                        let slide = f64::from((along + 1) / 2) * 5.0 * if along % 2 == 0 { 1.0 } else { -1.0 };
                        if vertical {
                            let y = (a[1] + b[1]) / 2.0 + slide;
                            list.extend([[x1 + out + half, y], [x0 - out - half, y]]);
                        } else {
                            let x = (a[0] + b[0]) / 2.0 + slide;
                            list.extend([[x, y1 + out], [x, y0 - out]]);
                        }
                    }
                }
                let reach = move |t: Pt| if vertical { vec![a, b, [t[0], a[1]]] } else { vec![a, b, [a[0], t[1]]] };
                let lane = move |t: Pt| {
                    let i = usize::from(vertical);
                    let (lo, hi) = (a[i].min(b[i]).min(t[i]), a[i].max(b[i]).max(t[i]));
                    let w = LANE / 2.0;
                    if vertical { [t[0] - w, lo, t[0] + w, hi] } else { [lo, t[1] - w, hi, t[1] + w] }
                };
                let lanes = desk.lanes.clone();
                let open = list.into_iter().filter(|t| !lanes.iter().any(|l| hit(*l, lane(*t))));
                let place = desk.put(open, &shown, reach)?;
                desk.lanes.push(lane(place));
                (Measure::Across { p1: a, p2: b, vertical }, place)
            }
            Measure::Diameter { c, r, angle } => {
                let (c, r) = (on(c), r * s);
                let place = desk.put(ring(c, r + 8.0, r + 130.0, angle), &shown, |_| Vec::new())?;
                (Measure::Diameter { c, r, angle }, place)
            }
            Measure::Radius { c, r, angle } => {
                let (c, r) = (on(c), r * s);
                let place = desk.put(ring(c, r + 8.0, r + 130.0, angle), &shown, |_| Vec::new())?;
                (Measure::Radius { c, r, angle }, place)
            }
            Measure::Angle { v, p1, p2 } => {
                let v = on(v);
                let place = desk.put(ring(v, 20.0, 130.0, 90.0), &shown, |_| Vec::new())?;
                (Measure::Angle { v, p1: on(p1), p2: on(p2) }, place)
            }
        };
        sheet.dim(measure, &text, &shown, place);
        dims.push(Placed { id: d.id.clone(), text_at: place });
        for (_, ra) in plan.finish.iter().filter(|f| f.0 == d.id) {
            let mark = format!("Ra {}", plain(*ra));
            let c = desk.put(ring(place, 4.0, REACH, 270.0), &mark, |_| Vec::new())?;
            let w = mark.chars().count() as f64 * HEIGHT * WIDE;
            sheet.text([c[0] - w / 2.0, c[1] - HEIGHT / 2.0], HEIGHT, &mark, DIMS);
        }
    }
    let views = plan.views.iter().zip(spots).map(|(v, at)| (v.side, at)).collect();
    Some(Drafted { sheet, views, dims })
}
