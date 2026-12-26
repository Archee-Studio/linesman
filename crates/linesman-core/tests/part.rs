#![allow(clippy::unwrap_used, clippy::panic)]
mod common;

use linesman_core::draw::{CENTER, DIMS, Ent, HATCH, HIDDEN, Measure, OUTLINE, Sheet};
use linesman_core::dxf_ir::ingest_dxf_bytes;
use linesman_core::families::{FAMILIES, plan, sample};
use linesman_core::limits::Limits;
use linesman_core::part::PartPlan;
use linesman_core::part_grade::{Marks, grade_part};
use linesman_core::part_sheet::draft;

fn grade(text: &str, plan: &PartPlan) -> Marks {
    grade_part(&ingest_dxf_bytes("sheet.dxf", text.as_bytes(), &Limits::default()).unwrap(), plan)
}

#[test]
fn the_right_answer_scores_full_marks() {
    let mut bad = Vec::new();
    for family in FAMILIES {
        for calc in [false, true] {
            for seed in 0..30 {
                let p = plan(family, &sample(family, seed, calc)).unwrap();
                match draft(&p) {
                    None => bad.push(format!("{family} {calc} {seed}: no room")),
                    Some(d) => {
                        let v = grade(&d.sheet.to_dxf(), &p).verdict;
                        if !v.passed {
                            bad.push(format!("{family} {calc} {seed}: {} {:?}", v.score, v.notes));
                        }
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of 540\n{}", bad.len(), bad.join("\n"));
}

fn show(family: &str, name: &str, text: &str, plan: &PartPlan) -> f64 {
    let score = ingest_dxf_bytes("sheet.dxf", text.as_bytes(), &Limits::default())
        .map_or(0.0, |s| grade_part(&s, plan).verdict.score);
    println!("part | {name} | {family} | {score}");
    score
}

#[test]
fn drawings_of_nothing_score_zero() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet.to_dxf();
        for (name, text) in [
            ("empty file", String::new()),
            ("scribble", common::scribble()),
            ("one spot", common::one_spot()),
            ("lines everywhere", common::grid(420.0, 0.4)),
            ("huge file", common::huge()),
            ("broken file", common::broken(&good)),
        ] {
            assert_eq!(show(family, name, &text, &p), 0.0, "{family} {name}");
        }
    }
}

#[test]
fn right_words_with_another_drawing_score_zero() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet;
        let mut words = good.clone();
        words
            .ents
            .retain(|e| !matches!(e, Ent::Line { .. } | Ent::Circle { .. } | Ent::Arc { .. } | Ent::Hatch { .. }));
        assert_eq!(show(family, "words and dimensions, no part", &words.to_dxf(), &p), 0.0);
        let mut boxes = words.clone();
        let spots = draft(&p).unwrap().views;
        for (v, (_, at)) in p.views.iter().zip(spots) {
            boxes.rect(at[0], at[1], v.w * p.scale, v.h * p.scale, OUTLINE);
        }
        assert!(show(family, "words and one box for each view", &boxes.to_dxf(), &p) < 0.45);
        let other = (6..60)
            .map(|s| plan(family, &sample(family, s, false)).unwrap())
            .find(|o| o.views.iter().zip(&p.views).all(|(a, b)| (a.w - b.w).abs() > 1.0 && (a.h - b.h).abs() > 1.0))
            .unwrap_or_else(|| plan("plate", &sample("plate", 1, false)).unwrap());
        assert_eq!(show(family, "another part of the family", &draft(&other).unwrap().sheet.to_dxf(), &p), 0.0);
        let next = FAMILIES[(FAMILIES.iter().position(|f| f == &family).unwrap() + 1) % FAMILIES.len()];
        let next = plan(next, &sample(next, 5, false)).unwrap();
        assert_eq!(show(family, "another family", &draft(&next).unwrap().sheet.to_dxf(), &p), 0.0);
    }
}

#[test]
fn a_small_error_costs_its_share() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet;
        let edit = |change: &dyn Fn(&mut Sheet)| {
            let mut s = good.clone();
            change(&mut s);
            s.to_dxf()
        };
        let first = |s: &Sheet| s.ents.iter().position(|e| matches!(e, Ent::Dim(_))).unwrap();
        let last = |s: &Sheet| s.ents.iter().rposition(|e| matches!(e, Ent::Dim(_))).unwrap();
        let v = show(family, "one plain dimension left out", &edit(&|s| drop(s.ents.remove(last(s)))), &p);
        assert!((0.85..0.99).contains(&v), "{v}");
        let v = show(
            family,
            "a dimension with its fit and surface left out",
            &edit(&|s| drop(s.ents.remove(first(s)))),
            &p,
        );
        assert!((0.7..0.96).contains(&v), "{v}");
        let lines = |s: &mut Sheet| {
            let i = s.ents.iter().position(|e| matches!(e, Ent::Line { layer, .. } if *layer == OUTLINE)).unwrap();
            s.ents.remove(i);
        };
        let v = show(family, "one edge left out", &edit(&lines), &p);
        assert!((0.6..0.99).contains(&v), "{v}");
        let typed = edit(&|s| {
            let i = last(s);
            if let Ent::Dim(d) = &mut s.ents[i] {
                d.text = "77.7".into();
            }
        });
        let v = show(family, "one number typed over", &typed, &p);
        assert!((0.7..0.99).contains(&v), "{v}");
        let v = show(family, "no dimensions", &edit(&|s| s.ents.retain(|e| !matches!(e, Ent::Dim(_)))), &p);
        assert_eq!(v, 0.0);
        let every = edit(&|s| {
            for e in &mut s.ents {
                if let Ent::Dim(d) = e {
                    d.measure = Measure::Across { p1: [30.0, 270.0], p2: [31.0, 270.0], vertical: false };
                    d.text = d.shown.clone();
                }
            }
        });
        let v = show(family, "right numbers typed on dimensions of nothing", &every, &p);
        assert_eq!(v, 0.0);
        let title = edit(&|s| {
            for e in &mut s.ents {
                if let Ent::Text { text, .. } = e
                    && text.starts_with("MATERIAL")
                {
                    *text = "MATERIAL: wood".into();
                }
            }
        });
        let v = show(family, "wrong material", &title, &p);
        assert!((0.9..0.99).contains(&v), "{v}");
        let wrong = edit(&|s| s.lfac = 1.3);
        let v = show(family, "wrong dimension scale", &wrong, &p);
        assert!(v < 0.2, "{v}");
    }
}

#[test]
fn twice_everything_is_not_worth_more() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let mut s = draft(&p).unwrap().sheet;
        for i in 0..200 {
            let y = 60.0 + f64::from(i) * 0.5;
            s.dim(Measure::Across { p1: [60.0, y], p2: [60.0 + f64::from(i), y], vertical: false }, "", "1", [60.0, y]);
        }
        let v = show(family, "200 extra dimensions", &s.to_dxf(), &p);
        assert!(v < 0.2, "{v}");
    }
}

#[test]
fn lines_that_do_not_print_score_zero() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet.to_dxf();
        let part = [OUTLINE, HIDDEN, CENTER];
        for way in common::HIDDEN_WAYS {
            assert_eq!(show(family, way, &common::look(&good, &part, way), &p), 0.0, "{family} {way}");
        }
        for way in common::SEEN_WAYS {
            assert_eq!(show(family, way, &common::look(&good, &part, way), &p), 1.0, "{family} {way}");
        }
    }
}

#[test]
fn covered_lines_score_zero() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet.to_dxf();
        let part = [OUTLINE, HIDDEN, CENTER];
        for way in common::COVERED_WAYS {
            assert_eq!(show(family, way, &common::cover(&good, &part, way), &p), 0.0, "{family} {way}");
        }
        for way in common::OPEN_WAYS {
            assert_eq!(show(family, way, &common::cover(&good, &part, way), &p), 1.0, "{family} {way}");
        }
    }
}

#[test]
fn mirrored_coordinates_read_as_they_print() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet.to_dxf();
        let part = [OUTLINE, HIDDEN, CENTER];
        for way in common::MIRRORED_WAYS {
            let layers = if way == "stored mirrored" { &[OUTLINE, HIDDEN, CENTER, HATCH, DIMS][..] } else { &part };
            assert_eq!(show(family, way, &common::mirrored(&good, layers, way), &p), 1.0, "{family} {way}");
        }
        for way in common::HALF_MISPLACED_WAYS {
            assert!(show(family, way, &common::mirrored(&good, &part, way), &p) < 0.5, "{family} {way}");
        }
        for way in common::MISPLACED_WAYS {
            assert_eq!(show(family, way, &common::mirrored(&good, &part, way), &p), 0.0, "{family} {way}");
        }
    }
}

#[test]
fn dimensions_that_do_not_print_do_not_count() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet.to_dxf();
        for way in common::HIDDEN_WAYS.into_iter().filter(|w| !w.contains("block")) {
            let v = show(family, &format!("dimensions: {way}"), &common::look(&good, &[DIMS], way), &p);
            assert_eq!(v, 0.0, "{family} {way}");
        }
    }
}

#[test]
fn a_note_names_the_dimension_and_the_reason() {
    let p = plan("bracket", &sample("bracket", 5, false)).unwrap();
    let mut s = draft(&p).unwrap().sheet;
    for e in &mut s.ents {
        if let Ent::Dim(d) = e
            && let Measure::Radius { c, r, angle } = d.measure
        {
            d.measure = Measure::Radius { c, r, angle: angle - 180.0 };
        }
    }
    let v = grade(&s.to_dxf(), &p).verdict;
    let note = v.notes.iter().find(|n| n.starts_with("dims.attached")).unwrap();
    assert!(note.contains("dimension R") && note.contains("for bend_radius ends at ("), "{note}");
    assert!(v.score < 1.0);
}

#[test]
fn every_note_says_something() {
    for family in FAMILIES {
        let p = plan(family, &sample(family, 5, false)).unwrap();
        let good = draft(&p).unwrap().sheet;
        for skip in 0..good.ents.len() {
            let mut s = good.clone();
            s.ents.remove(skip);
            for n in grade(&s.to_dxf(), &p).verdict.notes {
                assert!(n.split_once(": ").is_some_and(|t| t.1.len() > 5), "{family} {skip}: {n}");
            }
        }
        for n in grade(&Sheet::default().to_dxf(), &p).verdict.notes {
            assert!(n.split_once(": ").is_some_and(|t| t.1.len() > 5), "{family}: {n}");
        }
    }
}
