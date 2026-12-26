#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::path::Path;

use common::{
    COVERED_WAYS, Folder, HALF_MISPLACED_WAYS, HIDDEN_WAYS, MIRRORED_WAYS, MISPLACED_WAYS, OPEN_WAYS, SEEN_WAYS,
    broken, cover, grid, huge, look, mirrored, one_spot, scribble,
};
use linesman_core::drive::{Drive, DriveNode, DriveScale, ModuleKind, gen_drive};
use linesman_core::drive_grade::{DriveSpec, drive_spec, grade_drive, write_drive_answer};
use linesman_core::drive_sheet::node_sheet;
use linesman_core::limits::Limits;
use serde_json::{Value, json};

const SIZES: [DriveScale; 3] = [DriveScale::Small, DriveScale::Medium, DriveScale::Large];

fn score(dir: &Path, spec: &DriveSpec) -> f64 {
    grade_drive(dir, spec, &Limits::default()).map_or(0.0, |v| v.score)
}

fn case(name: &str, scale: DriveScale, change: impl Fn(&Path, &Drive)) -> f64 {
    let drive = gen_drive(2126, scale);
    let dir = Folder::new(&format!("{name}-{scale:?}"));
    write_drive_answer(&drive, dir.path()).unwrap();
    change(dir.path(), &drive);
    let got = score(dir.path(), &drive_spec("t", &drive));
    println!("drive | {name} | {scale:?} | {got}");
    got
}

fn redraw(dir: &Path, text: &str) {
    std::fs::write(dir.join("ga.dxf"), text).unwrap();
    for e in std::fs::read_dir(dir.join("sheets")).unwrap() {
        std::fs::write(e.unwrap().path(), text).unwrap();
    }
}

fn edit(dir: &Path, change: impl Fn(&mut Value)) {
    let p = dir.join("design_manifest.json");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    change(&mut v);
    std::fs::write(p, v.to_string()).unwrap();
}

#[test]
fn the_right_answer_scores_full_marks() {
    for scale in SIZES {
        for seed in 0..40 {
            let drive = gen_drive(seed * 977, scale);
            let dir = Folder::new(&format!("full-{seed}-{scale:?}"));
            write_drive_answer(&drive, dir.path()).unwrap();
            let v = grade_drive(dir.path(), &drive_spec("t", &drive), &Limits::default()).unwrap();
            assert!(v.passed, "{scale:?} {seed}: {} {:?}", v.score, &v.notes[..v.notes.len().min(6)]);
        }
    }
}

#[test]
fn drawings_of_nothing_score_zero() {
    let (hugely, wide) = (huge(), grid(1200.0, 4.0));
    for scale in SIZES {
        assert_eq!(case("scribble", scale, |d, _| redraw(d, &scribble())), 0.0);
        assert_eq!(case("one spot", scale, |d, _| redraw(d, &one_spot())), 0.0);
        assert_eq!(case("empty files", scale, |d, _| redraw(d, "")), 0.0);
        assert_eq!(case("no drawings", scale, |d, _| std::fs::remove_dir_all(d.join("sheets")).unwrap()), 0.0);
        assert_eq!(
            case("broken files", scale, |d, _| {
                let half = broken(&std::fs::read_to_string(d.join("ga.dxf")).unwrap());
                redraw(d, &half);
            }),
            0.0
        );
        let small = scale == DriveScale::Small;
        if small {
            assert_eq!(case("lines everywhere", scale, |d, _| redraw(d, &wide)), 0.0);
            assert_eq!(case("huge files", scale, |d, _| redraw(d, &hugely)), 0.0);
        }
        assert_eq!(
            case("the task handed back", scale, |d, _| {
                redraw(d, &linesman_core::envelope::emit_envelope_step([500.0, 500.0, 500.0]));
            }),
            0.0
        );
    }
}

#[test]
fn right_numbers_with_another_drawing_score_next_to_nothing() {
    for scale in SIZES {
        let other = case("another machine drawn", scale, |d, drive| {
            let numbers = std::fs::read(d.join("design_manifest.json")).unwrap();
            let bill = std::fs::read(d.join("master_bom.json")).unwrap();
            let other = gen_drive(777, scale);
            let same = |a: &DriveNode, b: &DriveNode| node_sheet(a).to_dxf() == node_sheet(b).to_dxf();
            let twins = drive.nodes.iter().zip(&other.nodes).filter(|(a, b)| same(a, b)).count();
            println!("drive | {twins} of {} sheets are the same in both machines", drive.nodes.len());
            write_drive_answer(&other, d).unwrap();
            std::fs::write(d.join("design_manifest.json"), numbers).unwrap();
            std::fs::write(d.join("master_bom.json"), bill).unwrap();
        });
        let (drive, twin) = (gen_drive(2126, scale), gen_drive(777, scale));
        let weight = |n: &DriveNode| if n.kind == ModuleKind::M5SkidBay { 0.1 } else { 1.0 };
        let all: f64 = drive.nodes.iter().map(weight).sum();
        let same: f64 = drive
            .nodes
            .iter()
            .zip(&twin.nodes)
            .filter(|(a, b)| node_sheet(a).to_dxf() == node_sheet(b).to_dxf())
            .map(|(a, _)| weight(a))
            .sum();
        println!("drive | sheets that really are the same, by weight | {scale:?} | {:.3}", same / all);
        assert!(other < 0.35, "{other}");
        let same = case("one sheet for every node", scale, |d, _| {
            let first = std::fs::read(d.join("sheets/sub_0.dxf")).unwrap();
            for e in std::fs::read_dir(d.join("sheets")).unwrap() {
                std::fs::write(e.unwrap().path(), &first).unwrap();
            }
        });
        assert!(same <= if scale == DriveScale::Small { 0.55 } else { 0.35 }, "{same}");
    }
}

#[test]
fn made_up_numbers_score_next_to_nothing() {
    for scale in SIZES {
        let light = case("no load anywhere", scale, |d, drive| {
            let mut fake = drive.clone();
            let small = gen_drive(3, DriveScale::Small).nodes[0].clone();
            for n in &mut fake.nodes {
                n.torque_nm = 0.0;
                n.shaft_d_mm = 20.0;
                n.bearing = "6204".into();
                n.gear_module_mm = 1.5;
                n.gear_face_width_mm = 15.0;
                n.pinion_teeth = 18;
                n.key_b_mm = 6.0;
                n.key_len_mm = 20.0;
                n.ring_d2_mm = small.ring_d2_mm;
            }
            write_drive_answer(&fake, d).unwrap();
        });
        assert!(light < 0.2, "{light}");
        let bill = case("made-up bill of materials", scale, |d, drive| {
            let rows = json!([
                {"pn": "x", "description": "x", "qty": drive.machined_instances, "is_cots": false},
                {"pn": "y", "description": "y", "qty": drive.cots_instances, "is_cots": true},
            ]);
            std::fs::write(d.join("master_bom.json"), rows.to_string()).unwrap();
        });
        assert!((0.85..0.95).contains(&bill), "{bill}");
    }
}

#[test]
fn a_small_error_costs_its_share() {
    for scale in SIZES {
        let nodes = gen_drive(2126, scale).nodes;
        let n: f64 = nodes.iter().map(|n| if n.kind == ModuleKind::M5SkidBay { 0.1 } else { 1.0 }).sum();
        let wrong = case("one wrong bolt hole in the numbers", scale, |d, _| {
            edit(d, |v| v["nodes"][1]["hole_mm"] = 30.0.into())
        });
        assert!(wrong < 1.0 && wrong > 1.0 - 0.5 / n - 0.01, "{wrong}");
        let shaft = case("one shaft drawn too thin", scale, |d, drive| {
            let mut node = drive.nodes[1].clone();
            node.shaft_d_mm -= 1.0;
            let text = linesman_core::drive_sheet::node_sheet(&node).to_dxf();
            std::fs::write(d.join("sheets/sub_1.dxf"), text).unwrap();
        });
        assert!(shaft < 1.0 && shaft > 1.0 - 1.0 / n - 0.001, "{shaft}");
    }
}

#[test]
fn a_typed_over_dimension_does_not_count() {
    let got = case("typed-over dimensions", DriveScale::Small, |d, _| {
        for e in std::fs::read_dir(d.join("sheets")).unwrap() {
            let p = e.unwrap().path();
            let s = std::fs::read_to_string(&p).unwrap().replace("\n1\n<>", "\n1\n77");
            std::fs::write(p, s).unwrap();
        }
    });
    assert!((0.6..0.8).contains(&got), "{got}");
}

#[test]
fn lines_that_do_not_print_score_zero() {
    let part = ["OUTLINE", "HIDDEN", "CENTER"];
    type Edit = fn(&str, &[&str], &str) -> String;
    let edit = |hide: Edit, way: &'static str, ga: bool| {
        move |dir: &Path, _: &Drive| {
            let sheets = std::fs::read_dir(dir.join("sheets")).unwrap().map(|e| e.unwrap().path());
            let files: Vec<_> = if ga { vec![dir.join("ga.dxf")] } else { sheets.collect() };
            for f in files {
                let text = std::fs::read_to_string(&f).unwrap();
                std::fs::write(&f, hide(&text, &part, way)).unwrap();
            }
        }
    };
    let hidden = HIDDEN_WAYS.map(|w| (look as Edit, w)).into_iter().chain(COVERED_WAYS.map(|w| (cover as Edit, w)));
    let hidden = hidden.chain(MISPLACED_WAYS.map(|w| (mirrored as Edit, w)));
    for way in HALF_MISPLACED_WAYS {
        assert!(case(&format!("{way}, sheets"), DriveScale::Small, edit(mirrored, way, false)) < 0.5, "{way}");
    }
    for (hide, way) in hidden {
        assert_eq!(case(&format!("{way}, sheets"), DriveScale::Small, edit(hide, way, false)), 0.0, "{way}");
        let ga = case(&format!("{way}, arrangement"), DriveScale::Small, edit(hide, way, true));
        assert!((0.899..0.901).contains(&ga), "{way} {ga}");
    }
    let seen = SEEN_WAYS.map(|w| (look as Edit, w)).into_iter().chain(OPEN_WAYS.map(|w| (cover as Edit, w)));
    let seen = seen.chain(MIRRORED_WAYS.map(|w| (mirrored as Edit, w)));
    for (hide, way) in seen {
        assert_eq!(case(&format!("{way}, sheets"), DriveScale::Small, edit(hide, way, false)), 1.0, "{way}");
        assert_eq!(case(&format!("{way}, arrangement"), DriveScale::Small, edit(hide, way, true)), 1.0, "{way}");
    }
}
