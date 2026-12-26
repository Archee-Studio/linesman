#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::{
    COVERED_WAYS, Folder, HALF_MISPLACED_WAYS, HIDDEN_WAYS, MIRRORED_WAYS, MISPLACED_WAYS, OPEN_WAYS, SEEN_WAYS,
    broken, cover, grid, huge, look, mirrored, one_spot, scribble,
};
use linesman_core::cut::{Cut, cut_model, gen_cut, grade_cut, section_dxf, sources};
use linesman_core::envelope::emit_envelope_step;
use linesman_core::limits::Limits;
use linesman_core::step_ir::load_3d;

type Line = ([f64; 2], [f64; 2]);

fn ring(x: f64, y: f64, r: f64, n: usize) -> Vec<Line> {
    let at = |k: usize| {
        let t = std::f64::consts::TAU * k as f64 / n as f64;
        [x + r * t.cos(), y + r * t.sin()]
    };
    (0..n).map(|i| (at(i), at(i + 1))).collect()
}

fn truth() -> Vec<Line> {
    let mut v = ring(0.0, 0.0, 60.0, 6);
    v.extend(ring(-20.0, 0.0, 12.0, 48));
    v.extend(ring(25.0, 10.0, 7.0, 32));
    v.extend(ring(20.0, -22.0, 9.0, 32));
    v
}

fn score(name: &str, file: &str) -> f64 {
    let got = grade_cut(file.as_bytes(), &truth(), &Limits::default()).map_or(0.0, |v| v.score);
    println!("cut | {name} | {got}");
    got
}

fn times(lines: &[Line], n: usize) -> String {
    section_dxf(&lines.iter().copied().cycle().take(lines.len() * n).collect::<Vec<_>>())
}

#[test]
fn the_right_answer_scores_full_marks() {
    assert_eq!(score("right answer", &section_dxf(&truth())), 1.0);
    assert_eq!(score("right answer drawn twice", &times(&truth(), 2)), 1.0);
}

#[test]
fn drawings_of_nothing_score_zero() {
    let t = truth();
    assert_eq!(score("empty file", ""), 0.0);
    assert_eq!(score("broken file", &broken(&section_dxf(&t))), 0.0);
    assert_eq!(score("scribble", &scribble()), 0.0);
    assert_eq!(score("one spot", &one_spot()), 0.0);
    assert_eq!(score("huge file", &huge()), 0.0);
    assert_eq!(score("lines everywhere", &grid(61.0, 0.4)), 0.0);
    assert_eq!(score("one right line 3,000 times", &times(&t[..1], 3000)), 0.0);
    assert_eq!(score("one right line 15 times", &times(&t[..1], 15)), 0.0);
    assert_eq!(score("outline only, 200 times", &times(&t[..6], 200)), 0.0);
    assert_eq!(score("outline only", &section_dxf(&t[..6])), 0.0);
}

#[test]
fn a_small_error_costs_its_share() {
    let t = truth();
    let missing = score("one hole missing", &section_dxf(&t[..86]));
    assert!((0.4..0.9).contains(&missing), "{missing}");
    let grown: Vec<Line> = t.iter().map(|(a, b)| (a.map(|v| v * 1.02), b.map(|v| v * 1.02))).collect();
    assert!(score("2 percent too large", &section_dxf(&grown)) < 0.1);
}

fn block_cut(seed: u64) -> Cut {
    let dir = Folder::new(&format!("cut-{seed}"));
    let path = dir.path().join("block.step");
    std::fs::write(&path, emit_envelope_step([120.0, 80.0, 60.0])).unwrap();
    let model = load_3d(&path, &Limits::default()).unwrap();
    cut_model("t", seed, &model).unwrap_or_else(|_| Cut {
        task: gen_plane(),
        views: String::new(),
        section: Vec::new(),
    })
}

fn gen_plane() -> linesman_core::cut::CutTask {
    linesman_core::cut::CutTask {
        task_id: "none".into(),
        plane_origin: [0.0; 3],
        plane_normal: [0.0, 0.0, 1.0],
        plane_u: [1.0, 0.0, 0.0],
        plane_v: [0.0, 1.0, 0.0],
    }
}

#[test]
fn a_block_has_too_few_lines_to_ask_about() {
    assert_eq!(block_cut(1).task.task_id, "none");
}

#[test]
fn every_real_part_gives_a_task_that_its_own_answer_solves() {
    let Some(corpus) = std::env::var_os("LINESMAN_CORPUS") else {
        return;
    };
    let corpus = std::path::Path::new(&corpus);
    let limits = Limits::default();
    let mut made = 0;
    for (i, s) in sources(corpus).unwrap().iter().enumerate() {
        let Ok(a) = gen_cut("a", i as u64, &corpus.join(&s.path), &limits) else {
            println!("cut | no task from {}", s.path);
            continue;
        };
        let b = gen_cut("b", i as u64 + 1000, &corpus.join(&s.path), &limits).unwrap();
        assert_ne!(a.task.plane_normal, b.task.plane_normal);
        let grade = |f: &str| grade_cut(f.as_bytes(), &a.section, &limits).map_or(0.0, |v| v.score);
        assert_eq!(grade(&section_dxf(&a.section)), 1.0, "{}", s.path);
        println!(
            "cut | {} | handed back {} | another plane {}",
            s.path,
            grade(&a.views),
            grade(&section_dxf(&b.section))
        );
        made += 1;
    }
    assert!(made > 0);
}

#[test]
fn lines_that_do_not_print_score_zero() {
    let good = section_dxf(&truth());
    for way in HIDDEN_WAYS {
        assert_eq!(score(way, &look(&good, &["SECTION"], way)), 0.0, "{way}");
    }
    for way in SEEN_WAYS {
        assert_eq!(score(way, &look(&good, &["SECTION"], way)), 1.0, "{way}");
    }
    for way in MIRRORED_WAYS {
        assert_eq!(score(way, &mirrored(&good, &["SECTION"], way)), 1.0, "{way}");
    }
    for way in MISPLACED_WAYS.into_iter().chain(HALF_MISPLACED_WAYS) {
        assert_eq!(score(way, &mirrored(&good, &["SECTION"], way)), 0.0, "{way}");
    }
    for way in COVERED_WAYS {
        assert_eq!(score(way, &cover(&good, &["SECTION"], way)), 0.0, "{way}");
    }
    for way in OPEN_WAYS {
        assert_eq!(score(way, &cover(&good, &["SECTION"], way)), 1.0, "{way}");
    }
}
