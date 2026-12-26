#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{
    COVERED_WAYS, HALF_MISPLACED_WAYS, HIDDEN_WAYS, MIRRORED_WAYS, MISPLACED_WAYS, OPEN_WAYS, SEEN_WAYS, broken, cover,
    grid, huge, look, mirrored, one_spot, scribble,
};
use linesman_core::limits::Limits;
use linesman_core::reverse_fold::{BendSpec, ReverseFoldTask, ReverseFoldWitness, gen_fold, grade_fold};

type Part = (ReverseFoldTask, ReverseFoldWitness);

fn score(name: &str, (task, witness): &Part, flat: &str, bends: &[BendSpec]) -> f64 {
    let got = grade_fold(flat.as_bytes(), bends, task, witness, &Limits::default()).map_or(0.0, |v| v.score);
    println!("fold | {name} | {} | {got}", task.bend_count);
    got
}

fn parts() -> Vec<Part> {
    [2, 6, 10].iter().map(|m| gen_fold("t", 100 + *m as u64, *m)).collect()
}

fn moved(text: &str, change: impl Fn(f64, f64) -> (f64, f64)) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    let start = lines.iter().position(|l| *l == "ENTITIES").unwrap();
    for i in start..lines.len().saturating_sub(3) {
        if ((lines[i] == "10" && lines[i + 2] == "20") || (lines[i] == "11" && lines[i + 2] == "21"))
            && let (Ok(x), Ok(y)) = (lines[i + 1].parse(), lines[i + 3].parse())
        {
            let (x, y) = change(x, y);
            out[i + 1] = format!("{x:.6}");
            out[i + 3] = format!("{y:.6}");
        }
    }
    out.join("\n") + "\n"
}

#[test]
fn the_right_answer_scores_full_marks_in_any_pose() {
    for m in [2, 4, 6, 8, 10] {
        for seed in 0..10 {
            let part = gen_fold("t", 31 * seed + m as u64, m);
            assert_eq!(score("right answer", &part, &part.1.flat_dxf, &part.1.bends), 1.0, "{m} {seed}");
        }
    }
    let part = &parts()[1];
    let (s, c) = 0.7_f64.sin_cos();
    let turn = |x: f64, y: f64| (c * x - s * y + 40.0, s * x + c * y - 9.0);
    let mut bends = part.1.bends.clone();
    for b in &mut bends {
        b.p1 = turn(b.p1[0], b.p1[1]).into();
        b.p2 = turn(b.p2[0], b.p2[1]).into();
    }
    assert!(score("right answer, turned", part, &moved(&part.1.flat_dxf, turn), &bends) > 0.999);
}

#[test]
fn drawings_of_nothing_score_zero() {
    for part in &parts() {
        let w = &part.1;
        assert_eq!(score("empty file", part, "", &w.bends), 0.0);
        assert_eq!(score("broken file", part, &broken(&w.flat_dxf), &w.bends), 0.0);
        assert_eq!(score("scribble", part, &scribble(), &w.bends), 0.0);
        assert_eq!(score("the task handed back", part, &part.0.input_dxf, &w.bends), 0.0);
        assert_eq!(score("one spot", part, &one_spot(), &w.bends), 0.0);
        let net = grid(300.0, 5.0).replace("\nOUTLINE\n", "\nCUT_OUTER\n");
        assert_eq!(score("lines everywhere", part, &net, &w.bends), 0.0);
        assert_eq!(score("no bends", part, &w.flat_dxf, &[]), 0.0);
        let one = gen_fold("t", 9, 2).1.flat_dxf;
        assert_eq!(score("right numbers, another drawing", part, &one, &w.bends), 0.0);
    }
    assert_eq!(score("huge file", &parts()[0], &huge(), &[]), 0.0);
}

#[test]
fn another_part_scores_zero() {
    for part in &parts() {
        let m = part.0.bend_count;
        for seed in 0..10 {
            let other = gen_fold("t", 555 + seed, m).1;
            assert!(score("another part", part, &other.flat_dxf, &other.bends) == 0.0);
        }
    }
}

#[test]
fn a_mirror_image_scores_zero() {
    for part in &parts() {
        let mut bends = part.1.bends.clone();
        for b in &mut bends {
            b.p1[0] = -b.p1[0];
            b.p2[0] = -b.p2[0];
        }
        let flat = moved(&part.1.flat_dxf, |x, y| (-x, y));
        let got = score("mirror image", part, &flat, &bends);
        assert!(got < 0.8, "{got}");
    }
}

#[test]
fn a_small_error_costs_its_share() {
    for part in &parts() {
        let w = &part.1;
        let last = w.bends.len() - 1;
        let mut bends = w.bends.clone();
        bends[last].angle_deg += 3.0;
        let angle = score("one wrong angle", part, &w.flat_dxf, &bends);
        assert!((0.3..1.0).contains(&angle), "{angle}");
        let mut bends = w.bends.clone();
        bends[0].inner_radius_mm += 1.0;
        let radius = score("one wrong radius in the table", part, &w.flat_dxf, &bends);
        assert!((0.9..1.0).contains(&radius), "{radius}");
        let holes: usize = w.panels_3d.iter().map(|p| p.piercing_holes.len()).sum();
        if holes > 0 {
            let flat = w.flat_dxf.replace("\nCUT_INNER\n", "\nNOTES\n");
            let none = score("no holes", part, &flat, &w.bends);
            assert!((0.74..0.76).contains(&none), "{none}");
        }
    }
}

#[test]
fn lines_that_do_not_print_score_zero() {
    for part in &parts() {
        let w = &part.1;
        for way in HIDDEN_WAYS {
            for layers in [&["CUT_OUTER", "CUT_INNER", "BEND"][..], &["CUT_OUTER"], &["BEND"]] {
                assert_eq!(score(way, part, &look(&w.flat_dxf, layers, way), &w.bends), 0.0, "{way} {layers:?}");
            }
        }
        let layers = ["CUT_OUTER", "CUT_INNER", "BEND"];
        for way in MIRRORED_WAYS {
            assert_eq!(score(way, part, &mirrored(&w.flat_dxf, &layers, way), &w.bends), 1.0, "{way}");
        }
        for way in MISPLACED_WAYS.into_iter().chain(HALF_MISPLACED_WAYS) {
            assert_eq!(score(way, part, &mirrored(&w.flat_dxf, &layers, way), &w.bends), 0.0, "{way}");
        }
        for way in COVERED_WAYS {
            assert_eq!(score(way, part, &cover(&w.flat_dxf, &layers, way), &w.bends), 0.0, "{way}");
        }
        for way in OPEN_WAYS {
            assert_eq!(score(way, part, &cover(&w.flat_dxf, &layers, way), &w.bends), 1.0, "{way}");
        }
        for way in SEEN_WAYS {
            let flat = look(&w.flat_dxf, &["CUT_OUTER", "CUT_INNER", "BEND"], way);
            assert_eq!(score(way, part, &flat, &w.bends), 1.0, "{way}");
        }
    }
}
