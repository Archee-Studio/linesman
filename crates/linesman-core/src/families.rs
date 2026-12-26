use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::{Map, Value, json};

use crate::draw::{Measure, Pt, polar};
use crate::part::{Curve, DimPlan, Inputs, Kind, PartPlan, Side, ViewPlan, scale_for, scale_name};
use crate::text::plain;

pub const FAMILIES: [&str; 9] =
    ["plate", "shaft", "flange", "bushing", "gear-blank", "bracket", "pulley", "lever", "cover"];

const KEYS: [(f64, f64, f64, f64); 10] = [
    (8.0, 2.0, 1.2, 1.0),
    (10.0, 3.0, 1.8, 1.4),
    (12.0, 4.0, 2.5, 1.8),
    (17.0, 5.0, 3.0, 2.3),
    (22.0, 6.0, 3.5, 2.8),
    (30.0, 8.0, 4.0, 3.3),
    (38.0, 10.0, 5.0, 3.3),
    (44.0, 12.0, 5.0, 3.3),
    (50.0, 14.0, 5.5, 3.8),
    (58.0, 16.0, 6.0, 4.3),
];
const KEY_LENGTHS: [f64; 15] =
    [14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 28.0, 32.0, 36.0, 40.0, 45.0, 50.0, 56.0, 63.0, 70.0];
const GROOVES: [(f64, f64, f64); 4] = [(20.0, 19.0, 1.3), (25.0, 23.9, 1.3), (30.0, 28.6, 1.6), (35.0, 33.0, 1.6)];
const FLANGES: [(f64, f64, usize, &str); 11] = [
    (90.0, 65.0, 4, "M8"),
    (100.0, 75.0, 4, "M8"),
    (110.0, 80.0, 4, "M10"),
    (120.0, 90.0, 6, "M10"),
    (130.0, 100.0, 6, "M10"),
    (140.0, 105.0, 6, "M12"),
    (150.0, 110.0, 8, "M12"),
    (180.0, 140.0, 8, "M16"),
    (200.0, 160.0, 8, "M16"),
    (250.0, 210.0, 8, "M20"),
    (300.0, 250.0, 8, "M20"),
];
const SERIES: [f64; 10] = [18.0, 20.0, 22.0, 25.0, 28.0, 30.0, 32.0, 35.0, 38.0, 40.0];

fn medium(bolt: &str) -> f64 {
    match bolt {
        "M5" => 5.5,
        "M6" => 6.6,
        "M8" => 9.0,
        "M10" => 11.0,
        "M12" => 13.5,
        "M14" => 15.5,
        "M16" => 17.5,
        "M18" => 20.0,
        "M20" => 22.0,
        "M24" => 26.0,
        _ => 0.0,
    }
}

fn key(d: f64) -> (f64, f64, f64) {
    KEYS.iter().find(|k| d <= k.0).map_or((18.0, 7.0, 4.4), |k| (k.1, k.2, k.3))
}

struct Draw(ChaCha8Rng);

impl Draw {
    fn of<T: Copy>(&mut self, list: &[T]) -> T {
        let i = self.0.gen_range(0..list.len());
        list[i]
    }

    fn tens(&mut self, from: i32, to: i32, more: &[f64]) -> f64 {
        let mut list: Vec<f64> = (from..=to).step_by(10).map(f64::from).collect();
        list.extend(more);
        self.of(&list)
    }
}

pub fn sample(family: &str, seed: u64, calc: bool) -> Value {
    let mut r = Draw(ChaCha8Rng::seed_from_u64(seed));
    let steel = ["S235", "C45", "AlMg3"];
    let mut v = match family {
        "plate" => {
            let width = r.tens(80, 200, &[300.0, 320.0, 340.0, 360.0]);
            let thickness = r.of(&[6.0, 8.0, 10.0, 12.0, 15.0]);
            let most = (width * 0.8).min(155.0 - thickness).max(70.0);
            let bolt = r.of(&["M6", "M8", "M10"]);
            let bore: f64 = r.of(&[20.0, 25.0, 30.0, 35.0]);
            let mut v = json!({
                "part": "Mounting plate", "material": r.of(&steel), "width": width,
                "height": r.tens(70, most as i32, &[]), "thickness": thickness, "bore": bore, "bore_fit": "H7",
                "inset": 10.0, "roughness": {"bore": 1.6},
            });
            if calc {
                v["bolt"] = bolt.into()
            } else {
                v["hole"] = medium(bolt).into()
            }
            v
        }
        "shaft" => shaft_inputs(&mut r, calc),
        "flange" => {
            let (od, pcd, holes, bolt) = r.of(&FLANGES);
            let bores: Vec<f64> =
                [16.0, 20.0, 25.0, 30.0, 35.0, 40.0].into_iter().filter(|b| b + 24.0 <= pcd - medium(bolt)).collect();
            let bore = r.of(&bores);
            let mut v = json!({
                "part": "Flange", "material": r.of(&["S235JR", "C45", "EN-GJL-250"]), "od": od, "pcd": pcd,
                "holes": holes, "bore": bore, "bore_fit": "H7", "spigot": bore + 16.0,
                "thickness": r.of(&[10.0, 12.0, 14.0, 16.0]), "spigot_length": r.of(&[8.0, 11.0, 13.0, 15.0]),
                "roughness": {"bore": 1.6},
            });
            if calc {
                v["bolt"] = bolt.into()
            } else {
                v["hole"] = medium(bolt).into()
            }
            v
        }
        "bushing" => {
            let bore = r.of(&[20.0, 25.0, 30.0, 35.0, 40.0, 50.0]);
            let wall = r.of(&[5.0, 6.0, 8.0, 10.0]);
            let mut v = json!({
                "part": "Bushing", "material": r.of(&["CuSn8", "C45", "16MnCr5"]), "bore_fit": r.of(&["H7", "F7"]),
                "od_fit": r.of(&["p6", "s6"]), "length": r.of(&[25.0, 30.0, 40.0, 50.0, 60.0, 70.0]),
                "chamfer": r.of(&[0.5, 1.0, 1.5]), "roughness": {"bore": 1.6, "od": 3.2},
            });
            if calc {
                v["shaft"] = bore.into();
                v["wall"] = wall.into();
            } else {
                v["bore"] = bore.into();
                v["od"] = (bore + 2.0 * wall).into();
            }
            v
        }
        "gear-blank" => {
            let module = r.of(&[2.0, 2.5, 3.0, 4.0]);
            let most = ((160.0 / module) as i32 - 2).min(78);
            let teeth = r.0.gen_range(20..=most);
            let root = module * (f64::from(teeth) - 2.5);
            let hub = |b: f64| (b * 18.0 / 50.0).ceil() * 5.0;
            let bores: Vec<f64> = [12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0]
                .into_iter()
                .filter(|b| hub(*b) <= root - 4.0 * module)
                .collect();
            let bore = r.of(&bores);
            let width: f64 = module * r.of(&[8.0, 10.0, 12.0]);
            json!({
                "part": "Spur gear blank", "material": r.of(&["C45", "16MnCr5", "42CrMo4"]), "module": module,
                "teeth": teeth, "face_width": width.round(), "bore": bore, "bore_fit": "H7", "hub": hub(bore),
                "hub_extension": r.of(&[8.0, 10.0, 12.0]), "roughness": {"bore": 1.6},
            })
        }
        "bracket" => {
            let height: f64 = r.of(&[45.0, 50.0]);
            let (bolt, pin) = (r.of(&["M6", "M8", "M10"]), r.of(&["M6", "M8"]));
            let mut v = json!({
                "part": "L-bracket", "material": r.of(&["S235JR", "DC01", "AlMg3"]),
                "length": r.tens(70, 110, &[160.0, 200.0, 240.0, 280.0, 320.0]), "width": r.of(&[40.0, 45.0, 50.0]),
                "height": height, "thickness": r.of(&[4.0, 5.0, 6.0, 8.0]), "radius": r.of(&[4.0, 6.0, 8.0]),
                "hole_edge": r.of(&[12.0, 15.0]), "leg_hole_height": height - 15.0, "roughness": {"leg_hole": 3.2},
            });
            if calc {
                v["bolt"] = bolt.into();
                v["pin_bolt"] = pin.into();
                v["leg_fit"] = "H9".into();
            } else {
                v["hole"] = medium(bolt).into();
                v["leg_hole"] = medium(pin).into();
            }
            v
        }
        "pulley" => {
            let bore: f64 = r.of(&[20.0, 25.0, 30.0, 35.0, 40.0]);
            let wall = r.of(&[8.0, 10.0, 12.0]);
            let mut v = json!({
                "part": "Pulley", "material": r.of(&["EN-GJL-250", "C45", "AlMg3"]), "bore_fit": r.of(&["H7", "H8"]),
                "od": r.of(&[100.0, 125.0, 160.0]), "width": r.of(&[20.0, 25.0, 30.0, 40.0]),
                "groove_angle": r.of(&[34.0, 38.0]), "groove_depth": r.of(&[9.0, 11.0, 14.0]),
                "keyway": r.0.gen_bool(0.5), "roughness": {"bore": 1.6, "groove_flank": 3.2},
            });
            if calc {
                v["shaft"] = bore.into();
                v["hub_wall"] = wall.into();
            } else {
                v["bore"] = bore.into();
                v["hub"] = (bore + 2.0 * wall).into();
            }
            v
        }
        "lever" => {
            let sizes = [12.0, 16.0, 20.0, 25.0, 30.0];
            let big = r.of(&sizes);
            let small = r.of(&sizes.into_iter().filter(|d| *d <= big).collect::<Vec<f64>>());
            let names = if calc { ["shaft_big", "shaft_small"] } else { ["bore_big", "bore_small"] };
            let mut v = json!({
                "part": "Lever", "material": r.of(&["C45", "S235", "42CrMo4"]), "bore_big_fit": r.of(&["H7", "H8"]),
                "bore_small_fit": r.of(&["H7", "H8"]), "wall_big": r.of(&[4.0, 5.0, 6.0, 8.0]),
                "wall_small": r.of(&[4.0, 5.0, 6.0, 8.0]),
                "distance": r.of(&[60.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 280.0, 320.0]),
                "thickness": r.of(&[8.0, 10.0, 12.0, 16.0]), "roughness": {"bore_big": 1.6, "bore_small": 3.2},
            });
            v[names[0]] = big.into();
            v[names[1]] = small.into();
            v
        }
        _ => {
            let (bolt, slot) = (r.of(&["M6", "M8", "M10"]), r.of(&["M6", "M8", "M10"]));
            let length = r.of(&[20.0, 25.0, 30.0]);
            let width = r.tens(150, 220, &[280.0, 300.0, 320.0, 340.0]);
            let least = length + medium(slot) + 10.0;
            let most = width - 60.0 - length - medium(slot);
            let pitches: Vec<f64> =
                [50.0, 60.0, 80.0, 100.0].into_iter().filter(|p| *p >= least && *p <= most).collect();
            let pitch = if pitches.is_empty() { least.ceil() } else { r.of(&pitches) };
            json!({
                "part": "Cover", "material": r.of(&["S235", "AlMg3", "C45"]), "width": width,
                "height": r.tens(60, 90, &[]), "thickness": r.of(&[4.0, 6.0, 8.0, 10.0]), "bolt": bolt,
                "slot_bolt": slot, "slot_length": length, "slot_pitch": pitch, "inset": 10.0,
                "roughness": {"hole": 6.3},
            })
        }
    };
    if calc {
        v["calc"] = true.into();
    }
    v
}

fn shaft_inputs(r: &mut Draw, calc: bool) -> Value {
    let first = r.of(&[20.0, 25.0, 30.0, 35.0]);
    let roles: &[&str] = match r.of(&[3, 4, 5]) {
        3 => &["key", "shoulder", "bearing"],
        4 => &["key", "bearing", "shoulder", "bearing"],
        _ => &["key", "bearing", "shoulder", "bearing", "end"],
    };
    let mut steps = Vec::new();
    for role in roles {
        let (more, lengths, fit): (f64, &[f64], Value) = match *role {
            "key" => (0.0, &[40.0, 45.0, 50.0, 60.0], r.of(&["k6", "m6"]).into()),
            "bearing" => (5.0, &[20.0, 25.0, 30.0, 40.0], r.of(&["k6", "m6", "js6"]).into()),
            "shoulder" => (10.0, &[12.0, 15.0, 22.0, 35.0], Value::Null),
            _ => (0.0, &[23.0, 28.0, 32.0], "js6".into()),
        };
        let mut s = json!({"role": role, "length": r.of(lengths), "fit": fit});
        if calc {
            s["delta"] = more.into()
        } else {
            s["diameter"] = (first + more).into()
        }
        steps.push(s);
    }
    let long = steps[0]["length"].as_f64().unwrap_or(40.0) - 8.0;
    let length = KEY_LENGTHS.iter().copied().filter(|l| *l <= long).fold(14.0, f64::max);
    let (b, t1, _) = key(first);
    let mut rough = Map::new();
    for (i, role) in roles.iter().enumerate().filter(|(_, r)| **r == "bearing") {
        let _ = role;
        rough.insert(format!("d{}", i + 1), 0.8.into());
    }
    let mut v = json!({
        "part": "Stepped shaft", "material": r.of(&["C45", "42CrMo4", "34CrNiMo6"]), "steps": steps,
        "roughness": rough,
    });
    if calc {
        let need: f64 = first - 1.5;
        let torque = 40.0 * std::f64::consts::PI * need.powi(3) / 16_000.0;
        v["torque"] = ((torque * 10.0).round() / 10.0).into();
        v["tau"] = 40.0.into();
        v["series"] = json!(SERIES);
        v["keyway"] = json!({"length": length, "start": 4.0});
    } else {
        v["keyway"] = json!({"width": b, "t1": t1, "length": length, "start": 4.0});
    }
    if roles.len() == 5
        && r.0.gen_bool(0.6)
        && let Some(g) = GROOVES.iter().find(|g| (g.0 - first).abs() < 0.1)
    {
        v["groove"] = json!({"d2": g.1, "m": g.2, "step": 5});
    }
    v
}

fn loops(points: &[Pt]) -> Vec<Curve> {
    let n = points.len();
    (0..n).map(|i| Curve::Line(points[i], points[(i + 1) % n])).collect()
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> [Pt; 4] {
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn line(a: Pt, b: Pt) -> Curve {
    Curve::Line(a, b)
}

fn cross(c: Pt, w: f64, h: f64) -> [Curve; 2] {
    [line([c[0] - w, c[1]], [c[0] + w, c[1]]), line([c[0], c[1] - h], [c[0], c[1] + h])]
}

fn notched(c: Pt, d: f64, width: f64, depth: f64) -> Vec<Curve> {
    let (r, half) = (d / 2.0, width / 2.0);
    let side = (half / r).asin().to_degrees();
    let y = (r * r - half * half).sqrt();
    vec![
        Curve::Arc { c, r, from: 90.0 + side, to: 450.0 - side },
        line([c[0] - half, c[1] + y], [c[0] - half, c[1] + depth]),
        line([c[0] - half, c[1] + depth], [c[0] + half, c[1] + depth]),
        line([c[0] + half, c[1] + depth], [c[0] + half, c[1] + y]),
    ]
}

struct Dims(Vec<DimPlan>);

impl Dims {
    fn add(&mut self, id: &str, kind: Kind, value: f64, side: Side, measure: Measure) -> &mut DimPlan {
        self.0.push(DimPlan {
            id: id.to_string(),
            kind,
            value: (value * 1000.0).round() / 1000.0,
            alt: Vec::new(),
            side,
            fit: None,
            deviations: false,
            times: 1,
            measure,
            also: Vec::new(),
        });
        let last = self.0.len() - 1;
        &mut self.0[last]
    }

    fn wide(&mut self, id: &str, side: Side, a: Pt, b: Pt) -> &mut DimPlan {
        let value = (a[0] - b[0]).abs();
        self.add(id, Kind::Linear, value, side, Measure::Across { p1: a, p2: b, vertical: false })
    }

    fn high(&mut self, id: &str, side: Side, a: Pt, b: Pt) -> &mut DimPlan {
        let value = (a[1] - b[1]).abs();
        self.add(id, Kind::Linear, value, side, Measure::Across { p1: a, p2: b, vertical: true })
    }

    fn across(&mut self, id: &str, side: Side, x: f64, mid: f64, d: f64) -> &mut DimPlan {
        let measure = Measure::Across { p1: [x, mid - d / 2.0], p2: [x, mid + d / 2.0], vertical: true };
        self.add(id, Kind::Diameter, d, side, measure)
    }

    fn round(&mut self, id: &str, side: Side, c: Pt, d: f64, angle: f64) -> &mut DimPlan {
        self.add(id, Kind::Diameter, d, side, Measure::Diameter { c, r: d / 2.0, angle })
    }

    fn radius(&mut self, id: &str, side: Side, c: Pt, r: f64, angle: f64) -> &mut DimPlan {
        self.add(id, Kind::Radius, r, side, Measure::Radius { c, r, angle })
    }
}

impl DimPlan {
    fn fit(&mut self, fit: &str, deviations: bool) {
        self.fit = Some(fit.to_string());
        self.deviations = deviations;
    }
}

struct Built {
    views: Vec<ViewPlan>,
    dims: Vec<DimPlan>,
    ask: String,
}

pub fn plan(family: &str, inputs: &Value) -> Option<PartPlan> {
    let i = Inputs(inputs);
    let (name, built) = match family {
        "plate" => ("plate", plate(&i)),
        "shaft" => ("shaft", shaft(&i)?),
        "flange" => ("flange", flange(&i)),
        "bushing" => ("bushing", bushing(&i)),
        "gear-blank" => ("gear-blank", gear_blank(&i)),
        "bracket" => ("bracket", bracket(&i)),
        "pulley" => ("pulley", pulley(&i)),
        "lever" => ("lever", lever(&i)),
        "cover" => ("cover", cover(&i)),
        _ => return None,
    };
    let sizes: Vec<(Side, f64, f64)> = built.views.iter().map(|v| (v.side, v.w, v.h)).collect();
    if sizes.iter().any(|s| !(s.1 > 0.0 && s.2 > 0.0)) {
        return None;
    }
    let scale = scale_for(&sizes);
    let part = i.word("part");
    let material = i.word("material");
    let request = format!(
        "Draw an A3 detail sheet of the {} at {} in first-angle projection. {} Dimension every feature. Fill the \
         title block with part ({part}), material ({material}) and scale.",
        part.to_lowercase(),
        scale_name(scale),
        built.ask,
    );
    let finish = i
        .finish()
        .into_iter()
        .map(|(k, v)| (if k == "groove_flank" { "groove_depth".to_string() } else { k }, v))
        .collect();
    Some(PartPlan { family: name, part, material, scale, views: built.views, dims: built.dims, finish, request })
}

fn shown_fit(i: &Inputs<'_>) -> &'static str {
    if i.calc() { "with its limit deviations" } else { "with its designation" }
}

fn four(w: f64, h: f64, inset: f64) -> [Pt; 4] {
    [[inset, inset], [w - inset, inset], [w - inset, h - inset], [inset, h - inset]]
}

fn hole_or_bolt(i: &Inputs<'_>, hole: &str, bolt: &str) -> (f64, String) {
    if i.0[bolt].is_string() {
        let b = i.word(bolt);
        (medium(&b), format!("for {b} bolts, medium clearance to ISO 273"))
    } else {
        (i.num(hole), format!("{} mm in diameter", plain(i.num(hole))))
    }
}

fn plate(i: &Inputs<'_>) -> Built {
    let (w, h, t, bore, inset) = (i.num("width"), i.num("height"), i.num("thickness"), i.num("bore"), i.num("inset"));
    let (hole, hole_text) = hole_or_bolt(i, "hole", "bolt");
    let c = [w / 2.0, h / 2.0];
    let mut front = ViewPlan::new(Side::Front, w, h);
    front.outline.extend(loops(&rect(0.0, 0.0, w, h)));
    front.outline.push(Curve::circle(c, bore / 2.0));
    front.center.extend(cross(c, bore / 2.0 + 3.0, bore / 2.0 + 3.0));
    for p in four(w, h, inset) {
        front.outline.push(Curve::circle(p, hole / 2.0));
        front.center.extend(cross(p, hole / 2.0 + 3.0, hole / 2.0 + 3.0));
    }
    let mut top = ViewPlan::new(Side::Top, w, t);
    top.outline.extend(loops(&rect(0.0, 0.0, w, t)));
    for x in [c[0] - bore / 2.0, c[0] + bore / 2.0] {
        top.hidden.push(line([x, 0.0], [x, t]));
    }
    for x in [inset, w - inset] {
        top.extra.push(line([x - hole / 2.0, 0.0], [x - hole / 2.0, t]));
        top.extra.push(line([x + hole / 2.0, 0.0], [x + hole / 2.0, t]));
    }
    let mut d = Dims(Vec::new());
    let p = four(w, h, inset);
    d.wide("width", Side::Front, [0.0, h], [w, h]);
    d.high("height", Side::Front, [0.0, 0.0], [0.0, h]);
    d.high("thickness", Side::Top, [w, 0.0], [w, t]);
    d.round("bore", Side::Front, c, bore, 45.0).fit(&i.word("bore_fit"), i.calc());
    d.round("hole", Side::Front, p[2], hole, 45.0).times = 4;
    d.wide("pitch_x", Side::Front, p[0], p[1]).alt = vec![inset];
    d.high("pitch_y", Side::Front, p[0], p[3]).alt = vec![inset];
    let ask = format!(
        "Show a front and a top view, hidden edges dashed. The plate is {} x {} mm and {} mm thick, with a central \
         through bore {} {}, the fit shown {}, and four through holes {hole_text}, centred {} mm in from the edges. \
         The bore surface is Ra 1.6.",
        plain(w),
        plain(h),
        plain(t),
        plain(bore),
        i.word("bore_fit"),
        shown_fit(i),
        plain(inset),
    );
    Built { views: vec![front, top], dims: d.0, ask }
}

fn cover(i: &Inputs<'_>) -> Built {
    let (w, h, t, inset) = (i.num("width"), i.num("height"), i.num("thickness"), i.num("inset"));
    let (hole, slot_w) = (medium(&i.word("bolt")), medium(&i.word("slot_bolt")));
    let (length, pitch) = (i.num("slot_length"), i.num("slot_pitch"));
    let c = [w / 2.0, h / 2.0];
    let mut front = ViewPlan::new(Side::Front, w, h);
    front.outline.extend(loops(&rect(0.0, 0.0, w, h)));
    let p = four(w, h, inset);
    for p in p {
        front.outline.push(Curve::circle(p, hole / 2.0));
        front.center.extend(cross(p, hole / 2.0 + 3.0, hole / 2.0 + 3.0));
    }
    let r = slot_w / 2.0;
    let mut top = ViewPlan::new(Side::Top, w, t);
    top.outline.extend(loops(&rect(0.0, 0.0, w, t)));
    for s in [-1.0, 1.0] {
        let x = c[0] + s * pitch / 2.0;
        let (a, b) = (x - length / 2.0, x + length / 2.0);
        front.outline.extend([
            line([a, c[1] - r], [b, c[1] - r]),
            line([a, c[1] + r], [b, c[1] + r]),
            Curve::Arc { c: [a, c[1]], r, from: 90.0, to: 270.0 },
            Curve::Arc { c: [b, c[1]], r, from: 270.0, to: 450.0 },
        ]);
        front.center.extend(cross([x, c[1]], length / 2.0 + r + 3.0, r + 3.0));
        for x in [a - r, b + r] {
            top.hidden.push(line([x, 0.0], [x, t]));
        }
    }
    for x in [inset, w - inset] {
        for e in [-hole / 2.0, hole / 2.0] {
            top.hidden.push(line([x + e, 0.0], [x + e, t]));
        }
    }
    let mut d = Dims(Vec::new());
    let left = c[0] - pitch / 2.0;
    d.wide("width", Side::Front, [0.0, h], [w, h]);
    d.high("height", Side::Front, [0.0, 0.0], [0.0, h]);
    d.high("thickness", Side::Top, [w, 0.0], [w, t]);
    d.round("hole", Side::Front, p[2], hole, 45.0).times = 4;
    d.wide("pitch_x", Side::Front, p[0], p[1]).alt = vec![inset];
    d.high("pitch_y", Side::Front, p[0], p[3]).alt = vec![inset];
    d.high("slot_width", Side::Front, [left, c[1] - r], [left, c[1] + r]);
    d.wide("slot_length", Side::Front, [left - length / 2.0, c[1] - r], [left + length / 2.0, c[1] - r]);
    d.wide("slot_pitch", Side::Front, [left, c[1]], [c[0] + pitch / 2.0, c[1]]);
    let ask = format!(
        "Show a front and a top view, hidden edges dashed. The cover is {} x {} mm and {} mm thick, with four through \
         holes for {} bolts, medium clearance to ISO 273, centred {} mm in from the edges, their surface Ra 6.3. Two \
         through slots as wide as the medium clearance hole for an {} bolt lie along the horizontal centre line, {} \
         mm apart from middle to middle and evenly about the centre; each is {} mm long between the centres of its \
         round ends.",
        plain(w),
        plain(h),
        plain(t),
        i.word("bolt"),
        plain(inset),
        i.word("slot_bolt"),
        plain(pitch),
        plain(length),
    );
    Built { views: vec![front, top], dims: d.0, ask }
}

fn section_ends(v: &mut ViewPlan, x: [f64; 2], mid: f64, bore: f64) {
    for x in x {
        v.extra.push(line([x, mid - bore / 2.0], [x, mid + bore / 2.0]));
    }
}

fn stepped(t: f64, w: f64, od: f64, hub: f64, bore: f64) -> (Vec<Curve>, Vec<Pt>) {
    let c = od / 2.0;
    let outer = vec![
        [0.0, 0.0],
        [t, 0.0],
        [t, c - hub / 2.0],
        [w, c - hub / 2.0],
        [w, c + hub / 2.0],
        [t, c + hub / 2.0],
        [t, od],
        [0.0, od],
    ];
    let b = bore / 2.0;
    let mut lines = loops(&outer);
    lines.retain(|l| !matches!(l, Curve::Line(p, q) if p[0] == q[0] && (p[1] - c) * (q[1] - c) < 0.0));
    lines.extend([
        line([0.0, 0.0], [0.0, c - b]),
        line([0.0, c + b], [0.0, od]),
        line([w, c - hub / 2.0], [w, c - b]),
        line([w, c + b], [w, c + hub / 2.0]),
        line([0.0, c - b], [w, c - b]),
        line([0.0, c + b], [w, c + b]),
    ]);
    (lines, outer)
}

fn flange(i: &Inputs<'_>) -> Built {
    let (od, pcd, bore, spigot) = (i.num("od"), i.num("pcd"), i.num("bore"), i.num("spigot"));
    let (t, long) = (i.num("thickness"), i.num("spigot_length"));
    let n = i.num("holes") as usize;
    let (hole, hole_text) = hole_or_bolt(i, "hole", "bolt");
    let (w, c) = (t + long, od / 2.0);
    let mut front = ViewPlan::new(Side::Front, w, od);
    let (lines, outer) = stepped(t, w, od, spigot, bore);
    front.outline = lines;
    front.hatch = vec![outer, rect(0.0, c - bore / 2.0, w, bore).to_vec()];
    front.center.push(line([0.0, c], [w, c]));
    front.extra.push(line([t, c - spigot / 2.0], [t, c + spigot / 2.0]));
    section_ends(&mut front, [0.0, w], c, bore);
    for s in [-1.0, 1.0] {
        let y = c + s * pcd / 2.0;
        front.outline.push(line([0.0, y - hole / 2.0], [t, y - hole / 2.0]));
        front.outline.push(line([0.0, y + hole / 2.0], [t, y + hole / 2.0]));
        front.center.push(line([0.0, y], [t, y]));
        front.hatch.push(rect(0.0, y - hole / 2.0, t, hole).to_vec());
    }
    let mut left = ViewPlan::new(Side::Left, od, od);
    let m = [c, c];
    for d in [od, spigot, bore] {
        left.outline.push(Curve::circle(m, d / 2.0));
    }
    left.center.push(Curve::circle(m, pcd / 2.0));
    left.center.extend(cross(m, c, c));
    let start = if n == 4 { 45.0 } else { 90.0 };
    for k in 0..n {
        let p = polar(m, pcd / 2.0, start + 360.0 * k as f64 / n as f64);
        left.outline.push(Curve::circle(p, hole / 2.0));
    }
    let mut d = Dims(Vec::new());
    d.across("od", Side::Front, t / 2.0, c, od);
    let y = c + pcd / 2.0;
    let measure = Measure::Across { p1: [t / 2.0, y - pcd], p2: [t / 2.0, y], vertical: true };
    d.add("pcd", Kind::Diameter, pcd, Side::Front, measure);
    d.across("hole", Side::Front, t / 2.0, y, hole).times = n;
    d.across("bore", Side::Front, w / 2.0, c, bore).fit(&i.word("bore_fit"), i.calc());
    d.across("spigot", Side::Front, t + long / 2.0, c, spigot);
    d.wide("thickness", Side::Front, [0.0, od], [t, od]);
    d.wide("spigot_length", Side::Front, [t, c - spigot / 2.0], [w, c - spigot / 2.0]);
    let ask = format!(
        "Show a front view as the full section A-A, labelled A-A, and a left view of the face with the spigot towards \
         the viewer. The flange is {} mm in outside diameter and {} mm thick, its face at the left of the front view; \
         the spigot is {} mm in diameter and stands {} mm out to the right. The through bore is {} {}, the fit shown \
         {}, surface Ra 1.6. {n} through holes {hole_text} are evenly spaced on a {} mm pitch circle, the first at {} \
         degrees from the horizontal in the left view; the section passes through the axes of two opposite holes.",
        plain(od),
        plain(t),
        plain(spigot),
        plain(long),
        plain(bore),
        i.word("bore_fit"),
        shown_fit(i),
        plain(pcd),
        plain(start),
    );
    Built { views: vec![front, left], dims: d.0, ask }
}

fn bushing(i: &Inputs<'_>) -> Built {
    let (bore, od) =
        if i.calc() { (i.num("shaft"), i.num("shaft") + 2.0 * i.num("wall")) } else { (i.num("bore"), i.num("od")) };
    let (w, k) = (i.num("length"), i.num("chamfer"));
    let (c, b) = (od / 2.0, bore / 2.0);
    let outer = vec![[k, 0.0], [w - k, 0.0], [w, k], [w, od - k], [w - k, od], [k, od], [0.0, od - k], [0.0, k]];
    let inner = vec![
        [0.0, c - b - k],
        [k, c - b],
        [w - k, c - b],
        [w, c - b - k],
        [w, c + b + k],
        [w - k, c + b],
        [k, c + b],
        [0.0, c + b + k],
    ];
    let mut front = ViewPlan::new(Side::Front, w, od);
    let split = |l: &Curve| matches!(l, Curve::Line(p, q) if p[0] == q[0] && (p[1] - c) * (q[1] - c) < 0.0);
    front.outline = loops(&outer).into_iter().chain(loops(&inner)).filter(|l| !split(l)).collect();
    for x in [0.0, w] {
        front.outline.push(line([x, k], [x, c - b - k]));
        front.outline.push(line([x, c + b + k], [x, od - k]));
        front.extra.push(line([x, c - b - k], [x, c + b + k]));
    }
    for x in [k, w - k] {
        front.extra.push(line([x, c - b], [x, c + b]));
    }
    front.hatch = vec![outer, inner];
    front.center.push(line([0.0, c], [w, c]));
    let mut left = ViewPlan::new(Side::Left, od, od);
    left.outline.extend([Curve::circle([c, c], c), Curve::circle([c, c], b)]);
    left.extra.extend([Curve::circle([c, c], c - k), Curve::circle([c, c], b + k)]);
    left.center.extend(cross([c, c], c, c));
    let mut d = Dims(Vec::new());
    d.round("od", Side::Left, [c, c], od, 45.0).fit(&i.word("od_fit"), false);
    d.round("bore", Side::Left, [c, c], bore, 135.0).fit(&i.word("bore_fit"), i.calc());
    d.wide("length", Side::Front, [0.0, k], [w, k]);
    d.wide("chamfer", Side::Front, [0.0, od - k], [k, od]);
    let sizes = if i.calc() {
        format!(
            "The bore takes a shaft of {} mm and has the fit {}; the wall is {} mm thick",
            plain(bore),
            i.word("bore_fit"),
            plain(i.num("wall"))
        )
    } else {
        format!("The bore is {} {} and the outside diameter {} mm", plain(bore), i.word("bore_fit"), plain(od))
    };
    let ask = format!(
        "Show a front view as the full section A-A, labelled A-A, and a left view of the end face. {sizes}. The \
         outside has the press fit {}. The bushing is {} mm long, with chamfers of {} mm x 45 degrees on all four \
         edges. Show the bore fit {} and the outside fit with its designation. The bore surface is Ra 1.6, the \
         outside Ra 3.2.",
        i.word("od_fit"),
        plain(w),
        plain(k),
        shown_fit(i),
    );
    Built { views: vec![front, left], dims: d.0, ask }
}

fn gear_blank(i: &Inputs<'_>) -> Built {
    let (m, z, t, more) = (i.num("module"), i.num("teeth"), i.num("face_width"), i.num("hub_extension"));
    let (tip, hub, bore) = (m * (z + 2.0), i.num("hub"), i.num("bore"));
    let (kb, _, kt) = key(bore);
    let (w, c) = (t + more, tip / 2.0);
    let mut front = ViewPlan::new(Side::Front, w, tip);
    let (lines, outer) = stepped(t, w, tip, hub, bore);
    front.outline = lines;
    front.hatch = vec![outer, rect(0.0, c - bore / 2.0, w, bore).to_vec()];
    front.center.push(line([0.0, c], [w, c]));
    front.extra.push(line([t, c - hub / 2.0], [t, c + hub / 2.0]));
    section_ends(&mut front, [0.0, w], c, bore);
    for y in [c - kb / 2.0, c + kb / 2.0] {
        front.extra.push(line([0.0, y], [w, y]));
    }
    let mut left = ViewPlan::new(Side::Left, tip, tip);
    left.outline.extend([Curve::circle([c, c], c), Curve::circle([c, c], hub / 2.0)]);
    left.outline.extend(notched([c, c], bore, kb, bore / 2.0 + kt));
    left.center.extend(cross([c, c], c, c));
    let mut d = Dims(Vec::new());
    d.across("tip", Side::Front, t / 2.0, c, tip);
    d.across("hub", Side::Front, t + more / 2.0, c, hub);
    d.across("bore", Side::Front, w / 2.0, c, bore).fit(&i.word("bore_fit"), i.calc());
    let floor = c + bore / 2.0 + kt;
    d.wide("keyway_width", Side::Left, [c - kb / 2.0, floor], [c + kb / 2.0, floor]);
    d.high("keyway_depth", Side::Left, [c, c - bore / 2.0], [c + kb / 2.0, floor]);
    d.wide("face_width", Side::Front, [0.0, tip], [t, tip]);
    d.wide("length", Side::Front, [0.0, 0.0], [w, c - hub / 2.0]);
    let keyway = if i.calc() {
        "the keyway that DIN 6885 gives for its diameter".to_string()
    } else {
        format!("a keyway {} mm wide and {} mm deep in the hub (DIN 6885)", plain(kb), plain(kt))
    };
    let ask = format!(
        "Show a front view as the full section A-A, labelled A-A, cut along the axis clear of the keyway, and a left \
         view of the end face with the hub towards the viewer and the keyway at the top. Module {}, {} teeth: the \
         blank is turned to the tip diameter m(z + 2). The rim is {} mm wide, at the left of the front view; the hub, \
         {} mm in diameter, stands {} mm out to the right. The bore is {} {}, the fit shown {}, surface Ra 1.6, with \
         {keyway}. Dimension the keyway depth in the left view as bore plus hub depth.",
        plain(m),
        plain(z),
        plain(t),
        plain(hub),
        plain(more),
        plain(bore),
        i.word("bore_fit"),
        shown_fit(i),
    );
    Built { views: vec![front, left], dims: d.0, ask }
}

fn pulley(i: &Inputs<'_>) -> Built {
    let (bore, hub) = if i.calc() {
        (i.num("shaft"), i.num("shaft") + 2.0 * i.num("hub_wall"))
    } else {
        (i.num("bore"), i.num("hub"))
    };
    let (od, w, angle, depth) = (i.num("od"), i.num("width"), i.num("groove_angle"), i.num("groove_depth"));
    let (half, c, mid) = (depth * (angle / 2.0).to_radians().tan(), od / 2.0, w / 2.0);
    let b = bore / 2.0;
    let outer = vec![
        [0.0, 0.0],
        [mid - half, 0.0],
        [mid, depth],
        [mid + half, 0.0],
        [w, 0.0],
        [w, od],
        [mid + half, od],
        [mid, od - depth],
        [mid - half, od],
        [0.0, od],
    ];
    let mut front = ViewPlan::new(Side::Front, w, od);
    front.outline = loops(&outer);
    front.outline.retain(|l| !matches!(l, Curve::Line(p, q) if p[0] == q[0]));
    for x in [0.0, w] {
        front.outline.push(line([x, 0.0], [x, c - b]));
        front.outline.push(line([x, c + b], [x, od]));
    }
    front.outline.extend([line([0.0, c - b], [w, c - b]), line([0.0, c + b], [w, c + b])]);
    section_ends(&mut front, [0.0, w], c, bore);
    for y in [c - hub / 2.0, c + hub / 2.0] {
        front.extra.push(line([0.0, y], [w, y]));
    }
    front.extra.extend([line([mid - half, 0.0], [mid + half, 0.0]), line([mid - half, od], [mid + half, od])]);
    front.hatch = vec![outer, rect(0.0, c - b, w, bore).to_vec()];
    front.center.push(line([0.0, c], [w, c]));
    let mut left = ViewPlan::new(Side::Left, od, od);
    left.outline.extend([Curve::circle([c, c], c), Curve::circle([c, c], hub / 2.0)]);
    left.extra.push(Curve::circle([c, c], c - depth));
    left.center.extend(cross([c, c], c, c));
    let (kb, kt) = (bore / 4.0, bore / 12.0);
    if i.yes("keyway") {
        left.outline.extend(notched([c, c], bore, kb, b + kt));
        left.extra.push(Curve::circle([c, c], b));
        front.extra.extend([line([0.0, c + b + kt], [w, c + b + kt]), line([0.0, c - b - kt], [w, c - b - kt])]);
    } else {
        left.outline.push(Curve::circle([c, c], b));
    }
    let mut d = Dims(Vec::new());
    d.round("od", Side::Left, [c, c], od, 30.0);
    d.across("bore", Side::Front, w * 0.25, c, bore).fit(&i.word("bore_fit"), i.calc());
    d.round("hub", Side::Left, [c, c], hub, 330.0);
    d.wide("width", Side::Front, [0.0, od], [w, od]);
    let tip = [mid, od - depth];
    d.add(
        "groove_angle",
        Kind::Angular,
        angle,
        Side::Front,
        Measure::Angle { v: tip, p1: [mid + half, od], p2: [mid - half, od] },
    );
    d.high("groove_depth", Side::Front, tip, [mid + half, od]);
    let key_text = if i.yes("keyway") {
        format!(
            " The bore has a keyway at the top of the left view, {} mm wide and {} mm deep in the hub.",
            plain(kb),
            plain(kt)
        )
    } else {
        String::new()
    };
    let bore_text = if i.calc() {
        format!("The bore takes a shaft of {} mm; the hub wall is {} mm thick", plain(bore), plain(i.num("hub_wall")))
    } else {
        format!("The bore is {} mm and the hub {} mm in diameter", plain(bore), plain(hub))
    };
    let ask = format!(
        "Show a front view as the full section A-A, labelled A-A, and a left view of the end face with the hub circle. \
         The rim is {} mm in diameter and {} mm wide, and the pulley is solid. {bore_text}, bore fit {}, shown {}. One \
         sharp V-groove is centred on the rim, {} degrees between its flanks and {} mm deep to its point.{key_text} \
         The bore surface is Ra 1.6; mark the groove flank Ra 3.2 beside the groove depth.",
        plain(od),
        plain(w),
        i.word("bore_fit"),
        shown_fit(i),
        plain(angle),
        plain(depth),
    );
    Built { views: vec![front, left], dims: d.0, ask }
}

fn lever(i: &Inputs<'_>) -> Built {
    let names = if i.calc() { ["shaft_big", "shaft_small"] } else { ["bore_big", "bore_small"] };
    let (b1, b2) = (i.num(names[0]), i.num(names[1]));
    let (r1, r2) = (b1 / 2.0 + i.num("wall_big"), b2 / 2.0 + i.num("wall_small"));
    let (dist, t) = (i.num("distance"), i.num("thickness"));
    let (w, high) = (dist + r1 + r2, 2.0 * r1.max(r2));
    let (c1, c2) = ([r1, high / 2.0], [w - r2, high / 2.0]);
    let tilt = ((r1 - r2) / dist).asin().to_degrees();
    let mut front = ViewPlan::new(Side::Front, w, high);
    let up = 90.0 - tilt;
    front.outline.extend([
        Curve::Arc { c: c1, r: r1, from: up, to: 360.0 - up },
        Curve::Arc { c: c2, r: r2, from: -up, to: up },
        line(polar(c1, r1, up), polar(c2, r2, up)),
        line(polar(c1, r1, -up), polar(c2, r2, -up)),
        Curve::circle(c1, b1 / 2.0),
        Curve::circle(c2, b2 / 2.0),
    ]);
    front.extra.extend([Curve::circle(c1, r1), Curve::circle(c2, r2)]);
    front.center.extend(cross(c1, r1, r1).into_iter().chain(cross(c2, r2, r2)));
    let mut top = ViewPlan::new(Side::Top, w, t);
    top.outline.extend(loops(&rect(0.0, 0.0, w, t)));
    top.center.push(line([0.0, t / 2.0], [w, t / 2.0]));
    for (c, b) in [(c1, b1), (c2, b2)] {
        for x in [c[0] - b / 2.0, c[0] + b / 2.0] {
            top.extra.push(line([x, 0.0], [x, t]));
        }
    }
    let mut d = Dims(Vec::new());
    d.round("bore_big", Side::Front, c1, b1, 270.0).fit(&i.word("bore_big_fit"), i.calc());
    d.round("bore_small", Side::Front, c2, b2, 270.0).fit(&i.word("bore_small_fit"), i.calc());
    d.radius("radius_big", Side::Front, c1, r1, 150.0);
    d.radius("radius_small", Side::Front, c2, r2, 30.0);
    d.wide("distance", Side::Front, c1, c2);
    d.high("thickness", Side::Top, [0.0, 0.0], [0.0, t]);
    let ends = if i.calc() {
        format!(
            "The big boss, at the left, takes a shaft of {} mm and has a wall of {} mm; the small one takes {} mm and \
             has a wall of {} mm",
            plain(b1),
            plain(i.num("wall_big")),
            plain(b2),
            plain(i.num("wall_small")),
        )
    } else {
        format!(
            "The big boss, at the left, has a bore of {} mm and a radius of {} mm; the small one {} mm and {} mm",
            plain(b1),
            plain(r1),
            plain(b2),
            plain(r2),
        )
    };
    let ask = format!(
        "Show a front view of the two bosses joined by a web tangent to both, and a top view. {ends}. The bosses are {} \
         mm apart, centre to centre, on a horizontal line, and everything is {} mm thick. Show the bore fits {} (big) \
         and {} (small) {}. The big bore is Ra 1.6, the small one Ra 3.2.",
        plain(dist),
        plain(t),
        i.word("bore_big_fit"),
        i.word("bore_small_fit"),
        if i.calc() { "with their limit deviations" } else { "with their designations" },
    );
    Built { views: vec![front, top], dims: d.0, ask }
}

fn bracket(i: &Inputs<'_>) -> Built {
    let (a, w, h, t, r) = (i.num("length"), i.num("width"), i.num("height"), i.num("thickness"), i.num("radius"));
    let (hole, hole_text) = hole_or_bolt(i, "hole", "bolt");
    let (leg, _) = hole_or_bolt(i, "leg_hole", "pin_bolt");
    let (edge, up, pitch, out) = (i.num("hole_edge"), i.num("leg_hole_height"), w - 20.0, r + t);
    let mut front = ViewPlan::new(Side::Front, a, h);
    front.outline.extend([
        line([0.0, h], [0.0, out]),
        Curve::Arc { c: [out, out], r: out, from: 180.0, to: 270.0 },
        line([out, 0.0], [a, 0.0]),
        line([a, 0.0], [a, t]),
        line([a, t], [out, t]),
        Curve::Arc { c: [out, out], r, from: 180.0, to: 270.0 },
        line([t, out], [t, h]),
        line([t, h], [0.0, h]),
    ]);
    let x = a - edge;
    for e in [-hole / 2.0, hole / 2.0] {
        front.hidden.push(line([x + e, 0.0], [x + e, t]));
    }
    for e in [-leg / 2.0, leg / 2.0] {
        front.hidden.push(line([0.0, up + e], [t, up + e]));
    }
    front.extra.extend([line([0.0, out], [t, out]), line([out, 0.0], [out, t])]);
    front.center.extend([line([x, 0.0], [x, t]), line([0.0, up], [t, up])]);
    let mut top = ViewPlan::new(Side::Top, a, w);
    top.outline.extend(loops(&rect(0.0, 0.0, a, w)));
    top.outline.push(line([t, 0.0], [t, w]));
    top.extra.push(line([out, 0.0], [out, w]));
    for e in [-leg / 2.0, leg / 2.0] {
        top.extra.push(line([0.0, w / 2.0 + e], [t, w / 2.0 + e]));
    }
    let holes = [[x, w / 2.0 - pitch / 2.0], [x, w / 2.0 + pitch / 2.0]];
    for p in holes {
        top.outline.push(Curve::circle(p, hole / 2.0));
        top.center.push(line([p[0] - hole / 2.0 - 2.0, p[1]], [p[0] + hole / 2.0 + 2.0, p[1]]));
    }
    top.center.push(line([x, 0.0], [x, w]));
    let mut left = ViewPlan::new(Side::Left, w, h);
    left.outline.extend(loops(&rect(0.0, 0.0, w, h)));
    let p = [w / 2.0, up];
    left.outline.push(Curve::circle(p, leg / 2.0));
    left.center.extend(cross(p, w / 2.0, leg / 2.0 + 3.0));
    left.extra.extend([line([0.0, out], [w, out]), line([0.0, t], [w, t])]);
    for q in holes {
        for e in [-hole / 2.0, hole / 2.0] {
            left.extra.push(line([q[1] + e, 0.0], [q[1] + e, t]));
        }
    }
    let mut d = Dims(Vec::new());
    d.wide("length", Side::Front, [0.0, h], [a, t]);
    d.high("height", Side::Front, [a, 0.0], [0.0, h]);
    d.high("thickness", Side::Front, [a, 0.0], [a, t]).also =
        vec![Measure::Across { p1: [0.0, h], p2: [t, h], vertical: false }];
    d.radius("bend_radius", Side::Front, [out, out], r, 225.0);
    d.round("hole", Side::Top, holes[1], hole, 30.0).times = 2;
    d.wide("hole_edge", Side::Top, holes[0], [a, holes[0][1]]);
    d.high("hole_pitch", Side::Top, holes[0], holes[1]);
    d.wide("width", Side::Left, [0.0, h], [w, h]);
    let hole_plan = d.round("leg_hole", Side::Left, p, leg, 45.0);
    let leg_text = if i.0["leg_fit"].is_string() {
        hole_plan.fit(&i.word("leg_fit"), true);
        format!(
            "one hole for a locating pin, the medium clearance hole of an {} bolt to ISO 273, fit {} shown as limit \
             deviations",
            i.word("pin_bolt"),
            i.word("leg_fit"),
        )
    } else {
        format!("one hole {} mm in diameter", plain(leg))
    };
    d.high("leg_hole_height", Side::Left, [w, 0.0], p);
    let ask = format!(
        "Show a front, a top and a left view, hidden edges dashed. The bracket is bent from {} mm plate: the base is \
         {} mm long, the upright leg, at the left end of the front view, {} mm high, both measured outside; it is {} \
         mm wide, with an inside bend radius of {} mm. The base has two through holes {hole_text}, {} mm from its free \
         end and {} mm apart, evenly about the middle of the width. The leg has {leg_text}, in the middle of the width \
         and {} mm above the underside of the base, surface Ra 3.2.",
        plain(t),
        plain(a),
        plain(h),
        plain(w),
        plain(r),
        plain(edge),
        plain(pitch),
        plain(up),
    );
    Built { views: vec![front, top, left], dims: d.0, ask }
}

struct Step {
    d: f64,
    l: f64,
    fit: Option<String>,
}

fn shaft(i: &Inputs<'_>) -> Option<Built> {
    let first = if i.calc() {
        let need = (16_000.0 * i.num("torque") / (std::f64::consts::PI * i.num("tau"))).cbrt();
        i.0["series"].as_array()?.iter().filter_map(Value::as_f64).filter(|d| *d >= need - 1e-9).reduce(f64::min)?
    } else {
        0.0
    };
    let steps: Vec<Step> = i.0["steps"]
        .as_array()?
        .iter()
        .map(|s| Step {
            d: if i.calc() {
                first + s["delta"].as_f64().unwrap_or(0.0)
            } else {
                s["diameter"].as_f64().unwrap_or(0.0)
            },
            l: s["length"].as_f64().unwrap_or(0.0),
            fit: s["fit"].as_str().map(String::from),
        })
        .collect();
    let d0 = steps.first()?.d;
    let (kb, kt, _) = key(d0);
    let (kl, ks) = (i.0["keyway"]["length"].as_f64()?, i.0["keyway"]["start"].as_f64()?);
    let big = steps.iter().fold(0.0_f64, |m, s| m.max(s.d));
    let total: f64 = steps.iter().map(|s| s.l).sum();
    let c = big / 2.0;
    let groove = i.0["groove"].as_object().and_then(|g| Some((g["d2"].as_f64()?, g["m"].as_f64()?)));
    let mut front = ViewPlan::new(Side::Front, total, big);
    let mut left = ViewPlan::new(Side::Left, big, big);
    let mut d = Dims(Vec::new());
    let mut x = 0.0;
    let mut before = 0.0;
    let last = steps.len() - 1;
    for (n, s) in steps.iter().enumerate() {
        let r = s.d / 2.0;
        let end = x + s.l;
        let (lo, hi) = (r.min(before), r.max(before));
        for side in [-1.0, 1.0] {
            front.outline.push(line([x, c + side * lo], [x, c + side * hi]));
            match groove.filter(|_| n == last) {
                Some((g, m)) => {
                    let (a, b) = (end - 3.0 - m, end - 3.0);
                    front.outline.extend([
                        line([x, c + side * r], [a, c + side * r]),
                        line([a, c + side * r], [a, c + side * g / 2.0]),
                        line([a, c + side * g / 2.0], [b, c + side * g / 2.0]),
                        line([b, c + side * g / 2.0], [b, c + side * r]),
                        line([b, c + side * r], [end, c + side * r]),
                    ]);
                }
                None => front.outline.push(line([x, c + side * r], [end, c + side * r])),
            }
        }
        if n > 0 {
            front.outline.push(line([x, c - lo], [x, c + lo]));
        }
        let far = steps.get(n + 1).map_or(r, |s| s.d / 2.0).max(r);
        d.across(&format!("d{}", n + 1), Side::Front, x + 0.4 * s.l, c, s.d);
        if let (Some(fit), Some(plan)) = (&s.fit, d.0.last_mut()) {
            plan.fit(fit, i.calc() && n == 0);
        }
        d.wide(&format!("l{}", n + 1), Side::Front, [x, c + r], [end, c + far]);
        before = r;
        x = end;
    }
    front.outline.push(line([total, c - before], [total, c]));
    front.outline.push(line([total, c], [total, c + before]));
    front.center.push(line([0.0, c], [total, c]));
    front.hidden.extend([
        line([ks, c + d0 / 2.0 - kt], [ks + kl, c + d0 / 2.0 - kt]),
        line([ks, c + d0 / 2.0 - kt], [ks, c + d0 / 2.0]),
        line([ks + kl, c + d0 / 2.0 - kt], [ks + kl, c + d0 / 2.0]),
    ]);
    front.extra.push(line([ks, c + d0 / 2.0], [ks + kl, c + d0 / 2.0]));
    left.center.extend(cross([c, c], c, c));
    let mut seen: Vec<f64> = Vec::new();
    for s in &steps {
        if seen.contains(&s.d) {
            continue;
        }
        let hidden = seen.iter().any(|d| s.d <= *d);
        seen.push(s.d);
        let shape =
            if s.d == d0 { notched([c, c], s.d, kb, s.d / 2.0 - kt) } else { vec![Curve::circle([c, c], s.d / 2.0)] };
        if hidden { left.hidden.extend(shape) } else { left.outline.extend(shape) }
    }
    if let Some((g, m)) = groove {
        left.extra.push(Curve::circle([c, c], g / 2.0));
        for x in [total - 3.0 - m, total - 3.0] {
            front.extra.push(line([x, c - before], [x, c + before]));
        }
    }
    let low = c - d0 / 2.0;
    d.wide("length", Side::Front, [0.0, c + d0 / 2.0], [total, c + before]);
    d.wide("keyway_length", Side::Front, [ks, c + d0 / 2.0 - kt], [ks + kl, c + d0 / 2.0 - kt]);
    let floor = c + d0 / 2.0 - kt;
    d.wide("keyway_width", Side::Left, [c - kb / 2.0, floor], [c + kb / 2.0, floor]);
    d.high("keyway_depth", Side::Left, [c, low], [c + kb / 2.0, floor]);
    if let Some((g, m)) = groove {
        d.across("groove_d", Side::Front, total - 3.0 - m / 2.0, c, g);
        d.wide("groove_w", Side::Front, [total - 3.0 - m, c + g / 2.0], [total - 3.0, c + g / 2.0]);
    }
    let mut list = Vec::new();
    for (n, s) in steps.iter().enumerate() {
        let fit = s.fit.as_deref().map(|f| format!(" {f}")).unwrap_or_default();
        list.push(if i.calc() && n == 0 {
            format!(
                "step 1 takes the smallest diameter of {} that is at least the cube root of 16 T / (pi tau), with T = \
                 {} Nm and tau = {} MPa, fit{fit} shown with its limit deviations, {} mm long",
                SERIES.map(plain).join(", "),
                plain(i.num("torque")),
                plain(i.num("tau")),
                plain(s.l),
            )
        } else if i.calc() {
            format!(
                "step {} is {} mm larger than step 1 in diameter{fit}, {} mm long",
                n + 1,
                plain(s.d - d0),
                plain(s.l)
            )
        } else {
            format!("step {} is {} mm in diameter{fit}, {} mm long", n + 1, plain(s.d), plain(s.l))
        });
    }
    let keyway = if i.calc() {
        "with the width and shaft depth t1 that DIN 6885 gives for the diameter".to_string()
    } else {
        format!("{} mm wide, with the shaft depth t1 = {} mm (DIN 6885)", plain(kb), plain(kt))
    };
    let ring = groove.map_or(String::new(), |(g, m)| {
        format!(
            " The last step has a retaining ring groove, {} mm in diameter at the floor and {} mm wide, 3 mm from its \
             right end.",
            plain(g),
            plain(m),
        )
    });
    let seats: Vec<String> = i.finish().iter().map(|f| f.0.trim_start_matches('d').to_string()).collect();
    let ask = format!(
        "Show a front view with the axis horizontal and a left view, hidden edges dashed. From the left, {}. Step 1 has \
         a keyway at the top, square-ended, {} mm long and starting {} mm from the left end, {keyway}; dimension its \
         depth in the left view as d - t1.{ring} Dimension every diameter with its fit, every step length and the \
         overall length. The bearing seats, steps {}, are Ra 0.8.",
        list.join("; "),
        plain(kl),
        plain(ks),
        seats.join(" and "),
    );
    let mut v = vec![front, left];
    for view in &mut v {
        view.outline.retain(|l| !matches!(l, Curve::Line(a, b) if a == b));
    }
    Some(Built { views: v, dims: d.0, ask })
}

pub fn shuffled(seed: u64, n: usize) -> Vec<usize> {
    let mut list: Vec<usize> = (0..n).collect();
    list.shuffle(&mut ChaCha8Rng::seed_from_u64(seed));
    list
}
