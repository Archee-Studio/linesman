#![allow(dead_code, clippy::unwrap_used)]

use linesman_core::draw::{CENTER, DIMS, HIDDEN, Measure, OUTLINE, Sheet, TEXT};
use std::path::{Path, PathBuf};

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("linesman-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let q = to.join(p.file_name().unwrap());
        if p.is_dir() { copy_dir(&p, &q) } else { std::fs::copy(&p, &q).map(|_| ()).unwrap() }
    }
}

const WORDS: [&str; 6] = ["H7 k6 Ra 1.6 DATUM A", "this is not a gearbox", "scribble", "A-A", "1:1", "C45"];

pub fn scribble() -> String {
    let mut s = Sheet::default();
    for i in 0..20 {
        s.line([0.0, 7.0 * f64::from(i)], [140.0, 7.0 * f64::from(i)], OUTLINE);
    }
    for i in 0..3 {
        let x = 9.0 * f64::from(i);
        s.line([x, 0.0], [x, 130.0], HIDDEN);
        s.line([50.0 + x, 0.0], [50.0 + x, 130.0], CENTER);
        s.line([90.0 + x, 0.0], [90.0 + x, 130.0], DIMS);
        let measure = Measure::Across { p1: [0.0, 0.0], p2: [140.0, 0.0], vertical: false };
        s.dim(measure, "<>k6", "140k6", [70.0, -20.0 - x]);
    }
    for (i, w) in WORDS.iter().enumerate() {
        s.text([0.0, 140.0 + 10.0 * i as f64], 3.5, w, TEXT);
    }
    s.to_dxf()
}

pub fn one_spot() -> String {
    let mut s = Sheet::default();
    for _ in 0..200 {
        for layer in [OUTLINE, HIDDEN, CENTER] {
            s.line([0.0, 0.0], [140.0, 0.0], layer);
            s.line([0.0, 0.0], [0.0, 130.0], layer);
        }
    }
    for w in WORDS {
        s.text([0.0, 0.0], 3.5, w, TEXT);
    }
    s.to_dxf()
}

pub fn grid(half: f64, step: f64) -> String {
    let mut s = Sheet::default();
    let n = (2.0 * half / step) as i32;
    for i in 0..=n {
        let t = -half + step * f64::from(i);
        for layer in [OUTLINE, HIDDEN, CENTER] {
            s.line([t, -half], [t, half], layer);
            s.line([-half, t], [half, t], layer);
        }
    }
    s.to_dxf()
}

pub fn huge() -> String {
    let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let row = "0\nLINE\n8\nOUTLINE\n10\n0.0\n20\n0.0\n11\n9.0\n21\n9.0\n";
    s.push_str(&row.repeat(210_000));
    s.push_str("0\nENDSEC\n0\nEOF\n");
    s
}

pub fn broken(good: &str) -> String {
    good[..good.len() / 2].to_string()
}

pub fn shifted_words(good: &str) -> String {
    good.replace("\nLINE\n", "\nLINE?\n")
}
