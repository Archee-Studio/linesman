#![allow(clippy::unwrap_used)]
mod common;

use common::Folder;
use linesman_core::bench::{Manifest, build, grade, tasks};
use linesman_core::limits::Limits;
use linesman_core::seal::Seal;
use std::path::Path;

fn text_of(dir: &Path, out: &mut String) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() { text_of(&p, out) } else { out.push_str(&String::from_utf8_lossy(&std::fs::read(p).unwrap())) }
    }
}

#[test]
fn the_right_answers_score_full_marks_and_nothing_scores_nothing() {
    let dir = Folder::new("bench-full");
    let (key, out, limits) = (dir.path().join("key"), dir.path().join("out"), Limits::default());
    let m = build(&key, 1, None, &out, &limits).unwrap();
    assert_eq!(m.tasks.len(), 9 * 3 + 3 + 3);
    let answers = dir.path().join("answers");
    for t in tasks(&Seal::open(&key).unwrap(), 1, None, &limits).unwrap() {
        t.write_answer(&answers.join(&t.id)).unwrap();
    }
    let r = grade(&out, &answers, &key, None, &limits).unwrap();
    assert!(r.score > 1.0 - 1e-9, "{:?}", r.tasks.iter().filter(|t| !t.verdict.passed).collect::<Vec<_>>());
    let none = grade(&out, &dir.path().join("nowhere"), &key, None, &limits).unwrap();
    assert_eq!(none.score, 0.0);
}

#[test]
fn the_public_files_hold_no_key_and_no_seed() {
    let dir = Folder::new("bench-public");
    let (key, out, limits) = (dir.path().join("key"), dir.path().join("out"), Limits::default());
    build(&key, 1, None, &out, &limits).unwrap();
    let mut text = String::new();
    text_of(&out, &mut text);
    let text = text.to_lowercase();
    assert!(!text.contains(std::fs::read_to_string(&key).unwrap().trim()));
    for word in ["witness", "truth", "canary", "\"seed\"", "panels_3d", "flat_dxf", "faults"] {
        assert!(!text.contains(word), "{word}");
    }
}

#[test]
fn another_key_makes_other_tasks_and_cannot_grade() {
    let dir = Folder::new("bench-key");
    let limits = Limits::default();
    let at = |n: &str| dir.path().join(n);
    let a = build(&at("key-a"), 1, None, &at("a"), &limits).unwrap();
    let b = build(&at("key-b"), 1, None, &at("b"), &limits).unwrap();
    assert!(a.tasks.iter().all(|t| !b.tasks.iter().any(|o| o.id == t.id)));
    let same = a.tasks.iter().filter(|t| b.tasks.iter().any(|o| o.files == t.files)).count();
    assert_eq!(same, 0);
    assert!(grade(&at("a"), &at("x"), &at("key-b"), None, &limits).is_err());
    let again = build(&at("key-a"), 1, None, &at("c"), &limits).unwrap();
    assert_eq!(a.tasks, again.tasks);
}

#[test]
fn a_key_inside_the_folder_and_changed_tasks_are_refused() {
    let dir = Folder::new("bench-refuse");
    let limits = Limits::default();
    let out = dir.path().join("out");
    assert!(build(&out.join("key"), 1, None, &out, &limits).is_err());
    assert!(!out.join("key").exists());
    let key = dir.path().join("key");
    let m: Manifest = build(&key, 1, None, &out, &limits).unwrap();
    assert!(build(&key, 1, None, &out, &limits).is_err());
    std::fs::write(out.join("tasks").join(&m.tasks[0].id).join("TASK.md"), "easy").unwrap();
    assert!(grade(&out, dir.path(), &key, None, &limits).is_err());
}
