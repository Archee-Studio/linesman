#![allow(clippy::unwrap_used, clippy::panic)]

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
    assert!(mean("always the material", |p, _| vec![title(p, 1)]) < 0.1);
    assert!(mean("always all three title fields", |p, _| (0..3).map(|k| title(p, k)).collect()) < 0.1);
    let view = |p: &PartPlan| {
        let d = draft(p).unwrap();
        let (side, at) = d.views[1];
        finding(Fault::MissingView, at[0] + 5.0, at[1] + 5.0, if side == Side::Top { "top" } else { "left" })
    };
    assert!(mean("always a missing view", |p, _| vec![view(p)]) < 0.2);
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
