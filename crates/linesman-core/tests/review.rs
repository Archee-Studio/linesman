#![allow(clippy::unwrap_used, clippy::panic)]

use linesman_core::draw::Measure;
use linesman_core::families::{FAMILIES, plan, sample};
use linesman_core::part::{PartPlan, Side};
use linesman_core::part_sheet::{TITLE_BOX, draft};
use linesman_core::review::{Fault, Finding, Review, answer, gen_review, grade_review};

fn cases() -> Vec<(PartPlan, Review)> {
    let mut out = Vec::new();
    for family in FAMILIES {
        for seed in 0..30 {
            let p = plan(family, &sample(family, seed, false)).unwrap();
            let r = gen_review(&p, seed * 31 + 7).unwrap_or_else(|| panic!("{family} {seed}"));
            out.push((p, r));
        }
    }
    out
}

fn mean(name: &str, find: impl Fn(&PartPlan, &Review) -> Vec<Finding>) -> f64 {
    let all = cases();
    let sum: f64 =
        all.iter().map(|(p, r)| grade_review(&serde_json::to_vec(&find(p, r)).unwrap(), &r.faults).score).sum();
    let v = sum / all.len() as f64;
    println!("review | {name} | {v:.3}");
    v
}

fn finding(kind: Fault, x: f64, y: f64, should: &str) -> Finding {
    Finding { kind, x, y, should: should.into() }
}

#[test]
fn the_right_answer_scores_full_marks() {
    assert!(mean("right answer", |_, r| answer(&r.faults)) > 1.0 - 1e-9);
}

#[test]
fn a_small_error_costs_its_share() {
    let one_less = mean("one mistake missed", |_, r| answer(&r.faults)[1..].to_vec());
    assert!((0.4..0.8).contains(&one_less));
    let one_more = mean("one finding too many", |_, r| {
        let mut a = answer(&r.faults);
        a.push(finding(Fault::WrongValue, 100.0, 100.0, "1"));
        a
    });
    assert!((0.6..0.85).contains(&one_more));
}

#[test]
fn guesses_score_next_to_nothing() {
    let title = |p: &PartPlan, k: usize| {
        finding(Fault::WrongTitleField, TITLE_BOX[0] + 20.0, TITLE_BOX[3] - 10.0 - 11.0 * k as f64, p.title()[k].1)
    };
    let kinds = [Fault::WrongValue, Fault::MissingDim, Fault::WrongFit, Fault::WrongTitleField, Fault::MissingView];
    assert_eq!(mean("no findings", |_, _| Vec::new()), 0.0);
    assert!(mean("always the material", |p, _| vec![title(p, 1)]) < 0.05);
    assert!(mean("always all three title fields", |p, _| (0..3).map(|k| title(p, k)).collect()) < 0.05);
    let view = |p: &PartPlan| {
        let d = draft(p).unwrap();
        let (side, at) = d.views[1];
        finding(Fault::MissingView, at[0] + 5.0, at[1] + 5.0, if side == Side::Top { "top" } else { "left" })
    };
    assert!(mean("always a missing view", |p, _| vec![view(p)]) < 0.05);
    assert!(
        mean("500 points, every kind", |p, _| {
            (0..500)
                .map(|i| {
                    finding(
                        kinds[i % 5],
                        25.0 + 19.0 * (i / 5 % 20) as f64,
                        15.0 + 50.0 * (i / 100) as f64,
                        &p.material,
                    )
                })
                .collect()
        }) < 0.02
    );
    assert!(
        mean("everything the request says, placed right", |p, _| {
            let d = draft(p).unwrap();
            let mut a: Vec<Finding> = (0..3).map(|k| title(p, k)).collect();
            a.push(view(p));
            for w in &p.dims {
                let at = d.dims.iter().find(|x| x.id == w.id).unwrap().text_at;
                let v = linesman_core::text::plain(w.value);
                a.push(finding(Fault::WrongValue, at[0], at[1], &v));
                a.push(finding(Fault::MissingDim, at[0], at[1], &v));
                if let Some(f) = &w.fit {
                    a.push(finding(Fault::WrongFit, at[0], at[1], f));
                }
            }
            a
        }) < 0.2
    );
}

#[test]
fn bad_files_score_zero() {
    let (_, r) = &cases()[0];
    let many = format!("[{}]", vec![r#"{"kind":"wrong-fit","x":1,"y":1,"should":"H7"}"#; 501].join(","));
    let deep = "[".repeat(200_000);
    for bad in [
        "",
        "{}",
        "[1]",
        "null",
        r#"[{"kind":"wrong-fit","x":1e999,"y":0,"should":"H7"}]"#,
        &many,
        &deep,
        &" ".repeat(2_000_000),
    ] {
        assert_eq!(grade_review(bad.as_bytes(), &r.faults).score, 0.0);
    }
}

#[test]
fn right_places_with_wrong_corrections_score_zero() {
    let v = mean("right places, wrong corrections", |_, r| {
        answer(&r.faults).into_iter().map(|f| Finding { should: "9999".into(), ..f }).collect()
    });
    assert_eq!(v, 0.0);
}

type Spots = Vec<(Side, [f64; 2])>;

fn missing(family: &str, id: &str) -> Option<(PartPlan, Review, usize)> {
    (0..400).find_map(|seed| {
        let p = plan(family, &sample(family, seed, false))?;
        let want = p.dims.iter().find(|d| d.id == id)?;
        let r = gen_review(&p, seed * 31 + 7)?;
        let should = linesman_core::text::plain(want.value);
        let whole = r.faults.iter().all(|f| f.kind != Fault::MissingView);
        let same = p.dims.iter().filter(|d| (d.value - want.value).abs() < 0.01).count() == 1;
        let n = r.faults.iter().position(|f| f.kind == Fault::MissingDim && f.should == should)?;
        (whole && same).then_some((p, r, n))
    })
}

fn told(p: &PartPlan, r: &Review, n: usize, (side, at): (Side, [f64; 2]), should: &str) -> f64 {
    let from = draft(p).unwrap().views.iter().find(|v| v.0 == side).unwrap().1;
    let f = finding(Fault::MissingDim, from[0] + p.scale * at[0], from[1] + p.scale * at[1], should);
    grade_review(&serde_json::to_vec(&[f]).unwrap(), &r.faults[n..=n]).score
}

fn size(p: &PartPlan, side: Side) -> [f64; 2] {
    p.view(side).map(|v| [v.w, v.h]).unwrap()
}

fn value(p: &PartPlan, id: &str) -> f64 {
    p.dims.iter().find(|d| d.id == id).unwrap().value
}

fn equal_places(p: &PartPlan, id: &str) -> Spots {
    use Side::{Front, Left, Top};
    let v = |id: &str| value(p, id);
    let [w, h] = size(p, Front);
    let on = |side: Side, list: &[[f64; 2]]| list.iter().map(|q| (side, *q)).collect::<Spots>();
    let ring = |d: f64| {
        let c = size(p, Left)[0] / 2.0;
        (0..12).map(|k| (Left, linesman_core::draw::polar([c, c], d / 2.0, 30.0 * f64::from(k)))).collect::<Spots>()
    };
    let around = |d: f64, x: f64| on(Front, &[[x, h / 2.0 - d / 2.0], [x, h / 2.0 + d / 2.0]]);
    match (p.family, id) {
        ("plate" | "cover", "pitch_x" | "pitch_y" | "hole") => {
            let (x, y) = ((w - v("pitch_x")) / 2.0, (h - v("pitch_y")) / 2.0);
            let mut out = on(Front, &[[x, y], [w - x, y], [x, h - y], [w - x, h - y]]);
            match id {
                "pitch_x" => out.extend(on(Front, &[[w / 2.0, y], [w / 2.0, h - y]])),
                "pitch_y" => out.extend(on(Front, &[[x, h / 2.0], [w - x, h / 2.0]])),
                _ => {}
            }
            out
        }
        ("plate" | "cover" | "lever", "thickness") => {
            let t = v("thickness");
            on(Top, &[[0.0, t / 2.0], [w, t / 2.0], [w / 2.0, 0.0], [w / 2.0, t]])
        }
        ("plate" | "cover", "width") => {
            let mut out = on(Front, &[[0.0, 0.0], [0.0, h / 2.0], [w, h / 2.0], [w, h], [w / 2.0, 0.0], [w / 2.0, h]]);
            out.extend(on(Top, &[[0.0, 1.0], [w, 1.0]]));
            out
        }
        ("plate" | "cover", "height") => {
            on(Front, &[[w / 2.0, 0.0], [w / 2.0, h], [0.0, h / 2.0], [w, h / 2.0], [w, 0.0]])
        }
        ("cover", "slot_width" | "slot_length" | "slot_pitch") => {
            let (q, l) = (v("slot_pitch") / 2.0, v("slot_length") / 2.0);
            let ends = if id == "slot_length" { vec![-l, 0.0, l] } else { vec![0.0] };
            let x = |s: f64, e: f64| w / 2.0 + s * q + e;
            ends.iter().flat_map(|e| on(Front, &[[x(-1.0, *e), h / 2.0], [x(1.0, *e), h / 2.0]])).collect()
        }
        ("flange", "od" | "spigot") | ("gear-blank", "tip" | "hub") => {
            let mut out = ring(v(id));
            out.extend(around(v(id), if matches!(id, "od" | "tip") { 1.0 } else { w - 1.0 }));
            out
        }
        ("pulley", "od") => {
            let mut out = ring(v(id));
            out.extend(around(v(id), 1.0));
            out
        }
        ("pulley", "hub") => ring(v(id)),
        ("flange", "pcd") => {
            let mut out = ring(v("pcd"));
            out.extend(around(v("pcd"), v("thickness") / 2.0));
            out
        }
        ("flange", "hole") => {
            let mut out = around(v("pcd"), v("thickness") / 2.0);
            let n = p.dims.iter().find(|d| d.id == "hole").unwrap().times;
            let start = if n == 4 { 45.0 } else { 90.0 };
            let c = [h / 2.0; 2];
            out.extend(
                (0..n).map(|k| {
                    (Left, linesman_core::draw::polar(c, v("pcd") / 2.0, start + 360.0 * k as f64 / n as f64))
                }),
            );
            out
        }
        ("flange", "thickness") | ("gear-blank", "face_width") => {
            let t = v(id);
            on(Front, &[[0.0, 0.0], [t, 0.0], [0.0, h], [t, h], [t / 2.0, h]])
        }
        ("flange", "spigot_length") => {
            let (t, r) = (v("thickness"), v("spigot") / 2.0);
            on(Front, &[[t, h / 2.0 + r], [w, h / 2.0 + r], [t, h / 2.0 - r], [w, h / 2.0 - r]])
        }
        ("bushing", "chamfer") => on(Front, &[[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]]),
        ("bushing", "length") | ("pulley", "width") => on(Front, &[[0.0, 1.0], [w, 1.0], [0.0, h - 1.0], [w, h - 1.0]]),
        ("pulley", "groove_angle") => on(Front, &[[w / 2.0, 0.0], [w / 2.0, h]]),
        ("lever", "distance") => {
            let (a, b) = (v("radius_big"), w - v("radius_small"));
            on(Front, &[[a, h / 2.0], [b, h / 2.0], [(a + b) / 2.0, h / 2.0]])
        }
        ("lever", "radius_big") => {
            let r = v(id);
            on(Front, &[[0.0, h / 2.0], [r, h / 2.0], [r, h / 2.0 + r], [r, h / 2.0 - r]])
        }
        ("bracket", "thickness") => {
            let t = v(id);
            let mut out = on(Front, &[[w, 0.0], [w, t], [0.0, h], [t, h], [t, h - 5.0]]);
            out.extend(on(Top, &[[0.0, 1.0], [t, size(p, Top)[1] - 1.0]]));
            out
        }
        ("bracket", "hole_edge" | "hole_pitch" | "hole") => {
            let (x, d, q) = (w - v("hole_edge"), size(p, Top)[1], v("hole_pitch") / 2.0);
            let mut out = on(Top, &[[x, d / 2.0 - q], [x, d / 2.0 + q]]);
            if id == "hole_edge" {
                out.extend(on(Top, &[[w, d / 2.0], [w, 0.0]]));
                out.extend(on(Front, &[[x, 0.0], [w, 0.0]]));
            }
            out
        }
        ("bracket", "width") => {
            let [d, _] = size(p, Left);
            let mut out = on(Left, &[[0.0, 0.0], [0.0, h / 2.0], [d, h / 2.0], [d, h]]);
            out.extend(on(Top, &[[w / 2.0, 0.0], [w / 2.0, d], [w, d / 2.0]]));
            out
        }
        ("shaft", "l1" | "l2") => {
            let (a, r) = (if id == "l1" { 0.0 } else { v("l1") }, v("d1").min(v("d2")) / 2.0);
            let b = a + v(id);
            on(Front, &[[a, h / 2.0 + r], [b, h / 2.0 + r], [a, h / 2.0 - r], [b, h / 2.0 - r]])
        }
        ("shaft", "length") => on(Front, &[[0.0, h / 2.0], [w, h / 2.0]]),
        ("shaft", "groove_w") => {
            let r = v("groove_d") / 2.0;
            on(Front, &[[w - 3.0, h / 2.0 + r], [w - 3.0, h / 2.0 - r]])
        }
        _ => {
            let want = p.dims.iter().find(|d| d.id == id).unwrap();
            let ends = match want.measure {
                Measure::Across { p1, p2, .. } => vec![p1, p2],
                Measure::Diameter { c, r, angle } | Measure::Radius { c, r, angle } => {
                    vec![c, linesman_core::draw::polar(c, r, angle)]
                }
                Measure::Angle { v, p1, p2 } => vec![v, p1, p2],
            };
            let turned = |q: &[f64; 2]| [q[0], size(p, want.side)[1] - q[1]];
            let mut out = on(want.side, &ends);
            if want.side == Front && (p.family == "shaft" && !id.starts_with("keyway") || p.family == "gear-blank") {
                out.extend(on(Front, &ends.iter().map(turned).collect::<Vec<_>>()));
            }
            out
        }
    }
}

#[test]
fn a_missing_dimension_counts_at_every_equal_place() {
    let mut tried = Vec::new();
    for family in FAMILIES {
        let ids: Vec<String> =
            plan(family, &sample(family, 0, false)).unwrap().dims.into_iter().map(|d| d.id).collect();
        for id in ids.iter().map(String::as_str).chain(["groove_w"]) {
            let Some((p, r, n)) = missing(family, id) else { continue };
            let should = linesman_core::text::plain(value(&p, id));
            let spots = equal_places(&p, id);
            assert!(spots.len() >= 2, "{family} {id}");
            for s in &spots {
                assert_eq!(told(&p, &r, n, *s, &should), 1.0, "{family} {id} {s:?} {}", p.scale);
                assert_eq!(told(&p, &r, n, *s, "9999"), 0.0, "{family} {id} {s:?}");
            }
            let off = finding(Fault::MissingDim, 405.0, 282.0, &should);
            assert_eq!(grade_review(&serde_json::to_vec(&[off]).unwrap(), &r.faults[n..=n]).score, 0.0);
            tried.push(format!("{family} {id}: {}", spots.len()));
        }
    }
    println!("{} dimensions\n{}", tried.len(), tried.join("\n"));
    assert!(tried.len() >= 50);
}

#[test]
fn the_edge_distance_is_as_good_as_the_pitch() {
    let (p, r, n) = missing("plate", "pitch_x").unwrap();
    let [w, h] = size(&p, Side::Front);
    let inset = (w - value(&p, "pitch_x")) / 2.0;
    let should = linesman_core::text::plain(inset);
    for at in [[inset, h - inset], [w - inset, inset], [0.0, h - inset], [w, inset]] {
        assert_eq!(told(&p, &r, n, (Side::Front, at), &should), 1.0, "{at:?}");
    }
    assert_eq!(told(&p, &r, n, (Side::Front, [w / 2.0, h / 2.0]), &should), 0.0);
}
