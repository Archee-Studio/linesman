#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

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

type Pairs = Vec<(String, String)>;

const WHITE: &str = "16777215";
const CLEAR: &str = "33554432";
const BY_BLOCK: &str = "16777216";

pub const HIDDEN_WAYS: [&str; 17] = [
    "layer off",
    "layer frozen",
    "layer does not print",
    "layer white",
    "layer colour 255",
    "layer transparent",
    "layer DEFPOINTS",
    "white",
    "nearly white",
    "colour 255",
    "transparent",
    "grey and nearly transparent",
    "marked invisible",
    "white through a block",
    "transparent through a block",
    "white through two blocks",
    "block on a frozen layer",
];

pub const SEEN_WAYS: [&str; 6] =
    ["colour 7", "layer colour 7", "black", "grey", "half transparent", "black through a white block"];

fn pairs(text: &str) -> Pairs {
    let lines: Vec<&str> = text.lines().collect();
    lines.as_chunks::<2>().0.iter().map(|c| (c[0].trim().to_string(), c[1].to_string())).collect()
}

fn list(rows: &[(&str, &str)]) -> Pairs {
    rows.iter().map(|(c, v)| ((*c).to_string(), (*v).to_string())).collect()
}

fn section(all: &Pairs, name: &str) -> Option<(usize, usize)> {
    let start = all.windows(2).position(|w| w[0].1 == "SECTION" && w[1] == ("2".into(), name.into()))? + 2;
    let end = start + all[start..].iter().position(|p| p.0 == "0" && p.1 == "ENDSEC")?;
    Some((start, end))
}

fn records(all: &[(String, String)]) -> Vec<Pairs> {
    let mut out: Vec<Pairs> = Vec::new();
    for p in all {
        if p.0 == "0" || out.is_empty() {
            out.push(Vec::new());
        }
        out.last_mut().unwrap().push(p.clone());
    }
    out
}

fn layer_rows(all: &mut Pairs, layers: &[&str], drop: &[&str], add: &[(&str, &str)]) {
    let (start, end) = section(all, "TABLES").unwrap();
    let mut rows = records(&all[start..end]);
    let named = |r: &Pairs, l: &str| r[0].1 == "LAYER" && r.contains(&("2".into(), l.into()));
    if !rows.iter().any(|r| named(r, layers[0])) {
        rows.push(list(&[("0", "TABLE"), ("2", "LAYER"), ("70", "9")]));
        rows.extend(layers.iter().map(|l| list(&[("0", "LAYER"), ("2", *l), ("70", "0"), ("62", "7")])));
        rows.push(list(&[("0", "ENDTAB")]));
    }
    for r in &mut rows {
        if layers.iter().any(|l| named(r, l)) {
            r.retain(|p| !drop.contains(&p.0.as_str()));
            r.extend(list(add));
        }
    }
    all.splice(start..end, rows.into_iter().flatten());
}

fn drawn(all: &mut Pairs, layers: &[&str], change: impl Fn(&mut Pairs)) -> Pairs {
    let (start, end) = section(all, "ENTITIES").unwrap();
    let (mut mine, mut rest) = (Vec::new(), Vec::new());
    for mut r in records(&all[start..end]) {
        if layers.iter().any(|l| r.contains(&("8".into(), (*l).into()))) {
            change(&mut r);
            mine.extend(r);
        } else {
            rest.extend(r);
        }
    }
    all.splice(start..end, rest);
    mine
}

fn paint(all: &mut Pairs, layers: &[&str], add: &[(&str, &str)]) {
    let mine = drawn(all, layers, |r| {
        let at = r.iter().position(|p| p.0 == "8").unwrap() + 1;
        r.splice(at..at, list(add));
    });
    let (_, end) = section(all, "ENTITIES").unwrap();
    all.splice(end..end, mine);
}

fn block(all: &mut Pairs, layers: &[&str], add: &[(&str, &str)], insert: &[(&str, &str)], deep: bool) {
    let mine = drawn(all, layers, |r| {
        let at = r.iter().position(|p| p.0 == "8").unwrap() + 1;
        r.splice(at..at, list(add));
    });
    let open = |name: &str| list(&[("0", "BLOCK"), ("8", "0"), ("2", name), ("70", "0"), ("10", "0"), ("20", "0")]);
    let place = |name: &str, look: &[(&str, &str)]| {
        let mut r = list(&[("0", "INSERT"), ("8", "0")]);
        if let Some(l) = look.iter().find(|p| p.0 == "8") {
            r[1].1 = l.1.to_string();
        }
        r.extend(list(&look.iter().filter(|p| p.0 != "8").copied().collect::<Vec<_>>()));
        r.extend(list(&[("2", name), ("10", "0"), ("20", "0")]));
        r
    };
    let mut body = open("INNER");
    body.extend(mine);
    body.extend(list(&[("0", "ENDBLK"), ("8", "0")]));
    if deep {
        body.extend(open("OUTER"));
        body.extend(place("INNER", add));
        body.extend(list(&[("0", "ENDBLK"), ("8", "0")]));
    }
    let (_, end) = section(all, "ENTITIES").unwrap();
    all.splice(end..end, place(if deep { "OUTER" } else { "INNER" }, insert));
    if section(all, "BLOCKS").is_none() {
        let (start, _) = section(all, "ENTITIES").unwrap();
        all.splice(start - 2..start - 2, list(&[("0", "SECTION"), ("2", "BLOCKS"), ("0", "ENDSEC")]));
    }
    let (_, end) = section(all, "BLOCKS").unwrap();
    all.splice(end..end, body);
}

pub fn look(text: &str, layers: &[&str], way: &str) -> String {
    let mut p = pairs(text);
    let all = &mut p;
    match way {
        "layer off" => layer_rows(all, layers, &["62"], &[("62", "-7")]),
        "layer frozen" => layer_rows(all, layers, &["70"], &[("70", "1")]),
        "layer does not print" => layer_rows(all, layers, &[], &[("290", "0")]),
        "layer white" => layer_rows(all, layers, &[], &[("420", WHITE)]),
        "layer colour 255" => layer_rows(all, layers, &["62"], &[("62", "255")]),
        "layer transparent" => layer_rows(all, layers, &[], &[("1001", "AcCmTransparency"), ("1071", CLEAR)]),
        "layer DEFPOINTS" => all.iter_mut().filter(|p| layers.contains(&p.1.as_str())).for_each(|p| {
            p.1 = "Defpoints".into();
        }),
        "white" => paint(all, layers, &[("62", "7"), ("420", WHITE)]),
        "nearly white" => paint(all, layers, &[("420", "16119285")]),
        "colour 255" => paint(all, layers, &[("62", "255")]),
        "transparent" => paint(all, layers, &[("440", CLEAR)]),
        "grey and nearly transparent" => paint(all, layers, &[("420", "8421504"), ("440", "33554496")]),
        "marked invisible" => paint(all, layers, &[("60", "1")]),
        "white through a block" => block(all, layers, &[("62", "0")], &[("420", WHITE)], false),
        "transparent through a block" => block(all, layers, &[("440", BY_BLOCK)], &[("440", CLEAR)], false),
        "white through two blocks" => block(all, layers, &[("62", "0")], &[("420", WHITE)], true),
        "block on a frozen layer" => {
            layer_rows(all, layers, &[], &[]);
            let (_, end) = section(all, "TABLES").unwrap();
            all.splice(
                end..end,
                list(&[
                    ("0", "TABLE"),
                    ("2", "LAYER"),
                    ("70", "1"),
                    ("0", "LAYER"),
                    ("2", "COLD"),
                    ("70", "1"),
                    ("62", "7"),
                    ("0", "ENDTAB"),
                ]),
            );
            block(all, layers, &[], &[("8", "COLD")], false);
        }
        "colour 7" => paint(all, layers, &[("62", "7")]),
        "layer colour 7" => layer_rows(all, layers, &["62"], &[("62", "7")]),
        "black" => paint(all, layers, &[("420", "0")]),
        "grey" => paint(all, layers, &[("420", "8421504")]),
        "half transparent" => paint(all, layers, &[("440", "33554560")]),
        "black through a white block" => block(all, layers, &[("420", "0")], &[("420", WHITE)], false),
        other => panic!("{other}"),
    }
    p.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}
