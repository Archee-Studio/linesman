#![allow(clippy::unwrap_used, clippy::panic)]
mod common;

use std::path::{Path, PathBuf};

use common::{Folder, OPEN_WAYS, cover};
use linesman_core::cut::{gen_cut, section_dxf, sources};
use linesman_core::drive::{DriveScale, gen_drive};
use linesman_core::drive_grade::{drive_spec, grade_drive, write_drive_answer};
use linesman_core::dxf_ir::{Seg2D, ingest_dxf_bytes};
use linesman_core::limits::Limits;

fn read(text: &str) -> (usize, f64, [usize; 3]) {
    let s = ingest_dxf_bytes("sheet.dxf", text.as_bytes(), &Limits::default()).unwrap();
    (s.segs.len(), s.segs.iter().map(Seg2D::length).sum(), [s.texts.len(), s.dims.len(), s.hatches.len()])
}

fn unchanged(name: &str, text: &str, layers: &[&str]) -> usize {
    let (n, long, words) = read(text);
    for way in OPEN_WAYS.into_iter().filter(|w| *w != "text masks") {
        let got = read(&cover(text, layers, way));
        assert_eq!(got.0, n, "{name} {way}");
        assert!((got.1 - long).abs() < 1e-6, "{name} {way}");
        assert_eq!(got.2[..2], words[..2], "{name} {way}");
    }
    n
}

fn drawings(dir: &Path) -> Vec<PathBuf> {
    let sheets = std::fs::read_dir(dir.join("sheets")).unwrap().map(|e| e.unwrap().path());
    sheets.chain([dir.join("ga.dxf")]).collect()
}

#[test]
fn no_visible_line_of_a_machine_is_dropped() {
    let layers = ["OUTLINE", "HIDDEN", "CENTER"];
    for scale in [DriveScale::Medium, DriveScale::Large] {
        let folder = Folder::new(&format!("sheets-{scale:?}"));
        let drive = gen_drive(977, scale);
        write_drive_answer(&drive, folder.path()).unwrap();
        let files = drawings(folder.path());
        let mut lines = 0;
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            lines += unchanged(&f.display().to_string(), &text, &layers);
            std::fs::write(f, cover(&text, &layers, "text masks")).unwrap();
        }
        let masked = grade_drive(folder.path(), &drive_spec("t", &drive), &Limits::default()).unwrap().score;
        assert!(lines > 0);
        println!("sheets | {scale:?} | {} files | {lines} lines | with text masks {masked}", files.len());
        assert_eq!(masked, 1.0, "{scale:?}");
    }
}

#[test]
fn no_visible_line_of_a_real_part_is_dropped() {
    let Ok(corpus) = std::env::var("LINESMAN_CORPUS") else { return };
    let corpus = PathBuf::from(corpus);
    let (mut files, mut lines) = (0, 0);
    for (i, s) in sources(&corpus).unwrap().iter().enumerate() {
        let Ok(c) = gen_cut("a", i as u64, &corpus.join(&s.path), &Limits::default()) else { continue };
        for text in [String::from_utf8_lossy(c.views.as_ref()).into_owned(), section_dxf(&c.section)] {
            lines += unchanged(&s.path, &text, &["SECTION", "OUTLINE", "VISIBLE", "0"]);
            files += 1;
        }
    }
    println!("sheets | real parts | {files} files | {lines} lines");
    assert!(files > 0);
}
