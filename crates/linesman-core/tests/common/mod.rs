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

pub const COVERED_WAYS: [&str; 18] = [
    "white fill over",
    "black fill over",
    "white fill over, true colour through a layer",
    "dense hatch over",
    "two white fills side by side over",
    "wipeout over",
    "picture over",
    "white solid over",
    "wide white polyline over",
    "white lines over",
    "white wide lines over",
    "text mask over",
    "white fill in a block over",
    "white fill with a used handle over",
    "white fill first, sorted to the front",
    "block clipped away",
    "block clipped away inside a block",
    "colour given twice",
];

pub const OPEN_WAYS: [&str; 9] = [
    "white fill under",
    "wipeout under",
    "white fill last, sorted to the back",
    "white fill switched off over",
    "white fill beside",
    "thin hatch over",
    "text masks",
    "block clipped where nothing is",
    "block with its clip switched off",
];

const WIDE: [f64; 4] = [-50000.0, -50000.0, 50000.0, 50000.0];

fn corners(b: [f64; 4]) -> [[f64; 2]; 4] {
    [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]]
}

fn at(codes: [&str; 2], p: [f64; 2]) -> Pairs {
    list(&[(codes[0], &p[0].to_string()), (codes[1], &p[1].to_string())])
}

fn fill(b: [f64; 4], look: &[(&str, &str)], pattern: Option<&str>, handle: &str) -> Pairs {
    let mut r = list(&[("0", "HATCH"), ("5", handle), ("100", "AcDbEntity"), ("8", "0")]);
    r.extend(list(look));
    r.extend(list(&[("100", "AcDbHatch"), ("10", "0"), ("20", "0"), ("30", "0"), ("210", "0"), ("220", "0")]));
    r.extend(list(&[("230", "1"), ("2", if pattern.is_some() { "LINES" } else { "SOLID" })]));
    r.extend(list(&[("70", if pattern.is_some() { "0" } else { "1" }), ("71", "0"), ("91", "1"), ("92", "3")]));
    r.extend(list(&[("72", "0"), ("73", "1"), ("93", "4")]));
    r.extend(corners(b).into_iter().flat_map(|p| at(["10", "20"], p)));
    r.extend(list(&[("97", "0"), ("75", "0"), ("76", "1")]));
    if let Some(gap) = pattern {
        r.extend(list(&[("52", "0"), ("41", "1"), ("77", "0"), ("78", "1"), ("53", "0"), ("43", "0"), ("44", "0")]));
        r.extend(list(&[("45", "0"), ("46", gap), ("79", "0")]));
    }
    r.extend(list(&[("98", "0")]));
    r
}

fn picture(kind: &str, b: [f64; 4]) -> Pairs {
    let name = if kind == "IMAGE" { "AcDbRasterImage" } else { "AcDbWipeout" };
    let mut r = list(&[("0", kind), ("5", "AAAA1"), ("100", "AcDbEntity"), ("8", "0"), ("100", name), ("90", "0")]);
    r.extend(at(["10", "20"], [b[0], b[1]]));
    r.extend(list(&[("30", "0")]));
    r.extend(at(["11", "21"], [b[2] - b[0], 0.0]));
    r.extend(list(&[("31", "0")]));
    r.extend(at(["12", "22"], [0.0, b[3] - b[1]]));
    r.extend(list(&[("32", "0"), ("13", "1"), ("23", "1"), ("340", "0"), ("70", "7"), ("280", "1"), ("281", "50")]));
    r.extend(list(&[("282", "50"), ("283", "0"), ("360", "0"), ("71", "2"), ("91", "5")]));
    for p in [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5], [-0.5, -0.5]] {
        r.extend(at(["14", "24"], p));
    }
    r
}

fn solid(b: [f64; 4], look: &[(&str, &str)]) -> Pairs {
    let [p, q, r, s] = corners(b);
    let mut out = list(&[("0", "SOLID"), ("5", "AAAA2"), ("100", "AcDbEntity"), ("8", "0")]);
    out.extend(list(look));
    out.extend(list(&[("100", "AcDbTrace")]));
    for (codes, p) in [(["10", "20"], p), (["11", "21"], q), (["12", "22"], s), (["13", "23"], r)] {
        out.extend(at(codes, p));
    }
    out
}

fn put(all: &mut Pairs, first: bool, rows: Pairs) {
    let (start, end) = section(all, "ENTITIES").unwrap();
    let i = if first { start } else { end };
    all.splice(i..i, rows);
}

fn object(all: &mut Pairs, rows: Pairs) {
    if section(all, "OBJECTS").is_none() {
        let end = all.iter().rposition(|p| p.1 == "EOF").unwrap();
        all.splice(end..end, list(&[("0", "SECTION"), ("2", "OBJECTS"), ("0", "ENDSEC")]));
    }
    let (_, end) = section(all, "OBJECTS").unwrap();
    all.splice(end..end, rows);
}

fn number(all: &mut Pairs) {
    let (start, end) = section(all, "ENTITIES").unwrap();
    let rows = records(&all[start..end]);
    let mut out = Pairs::new();
    for (i, mut r) in rows.into_iter().enumerate() {
        r.retain(|p| p.0 != "5");
        r.insert(1, ("5".into(), format!("{:X}", 0xB_0000 + i)));
        out.extend(r);
    }
    all.splice(start..end, out);
}

fn sort(all: &mut Pairs, handle: &str, to: &str) {
    let (start, end) = section(all, "ENTITIES").unwrap();
    let own: Vec<String> = all[start..end].iter().filter(|p| p.0 == "5").map(|p| p.1.clone()).collect();
    let space = space(all);
    let mut r = list(&[("0", "SORTENTSTABLE"), ("5", "AAAB1"), ("330", "0"), ("100", "AcDbSortentsTable")]);
    r.extend(list(&[("330", &space)]));
    for h in own {
        r.extend(list(&[("331", &h), ("5", if h == handle { to } else { &h })]));
    }
    object(all, r);
}

fn space(all: &mut Pairs) -> String {
    let (_, end) = section(all, "TABLES").unwrap();
    let rows = records(all);
    let named = |r: &&Pairs| {
        r[0].1 == "BLOCK_RECORD" && r.iter().any(|p| p.0 == "2" && p.1.eq_ignore_ascii_case("*Model_Space"))
    };
    if let Some(r) = rows.iter().find(named) {
        return r.iter().find(|p| p.0 == "5").unwrap().1.clone();
    }
    let record = [("0", "BLOCK_RECORD"), ("5", "AAAB2"), ("100", "AcDbSymbolTableRecord")];
    let mut r = list(&[("0", "TABLE"), ("2", "BLOCK_RECORD"), ("70", "1")]);
    r.extend(list(&record));
    r.extend(list(&[("100", "AcDbBlockTableRecord"), ("2", "*Model_Space"), ("0", "ENDTAB")]));
    all.splice(end..end, r);
    "AAAB2".into()
}

fn clipped(all: &mut Pairs, layers: &[&str], b: [f64; 4], on: &str, deep: bool) {
    clipped_on(all, layers, b, (on, false), deep);
}

fn clipped_on(all: &mut Pairs, layers: &[&str], b: [f64; 4], (on, down): (&str, bool), deep: bool) {
    let link = [("102", "{ACAD_XDICTIONARY"), ("360", "AAAC1"), ("102", "}")];
    let insert = [&link[..], if down { &DOWN } else { &[] }].concat();
    block(all, layers, &[], &insert, deep);
    let one = list(&[("40", "1"), ("40", "0"), ("40", "0"), ("40", "0"), ("40", "0"), ("40", "1"), ("40", "0")]);
    let two = list(&[("40", "0"), ("40", "0"), ("40", "0"), ("40", "1"), ("40", "0")]);
    let dictionary = |own: &str, name: &str, next: &str| {
        list(&[("0", "DICTIONARY"), ("5", own), ("100", "AcDbDictionary"), ("281", "1"), ("3", name), ("360", next)])
    };
    let mut r = dictionary("AAAC1", "ACAD_FILTER", "AAAC2");
    r.extend(dictionary("AAAC2", "SPATIAL", "AAAC3"));
    r.extend(list(&[("0", "SPATIAL_FILTER"), ("5", "AAAC3"), ("100", "AcDbFilter"), ("100", "AcDbSpatialFilter")]));
    r.extend(list(&[("70", "2")]));
    r.extend(at(["10", "20"], [b[0], b[1]]));
    r.extend(at(["10", "20"], [b[2], b[3]]));
    r.extend(list(&[("210", "0"), ("220", "0"), ("230", "1"), ("11", "0"), ("21", "0"), ("31", "0")]));
    r.extend(list(&[("71", on), ("72", "0"), ("73", "0")]));
    let mut inverse = [one.clone(), two.clone()].concat();
    if down {
        inverse[0].1 = "-1".into();
        inverse[10].1 = "-1".into();
    }
    r.extend([inverse, one, two].concat());
    object(all, r);
}

fn retraced(all: &mut Pairs, layers: &[&str], look: &[(&str, &str)]) {
    let mut copy = all.clone();
    let mine = drawn(&mut copy, layers, |r| {
        r.retain(|p| p.0 != "5");
        let at = r.iter().position(|p| p.0 == "8").unwrap() + 1;
        r.splice(at..at, list(look));
    });
    put(all, false, mine);
}

fn masked(all: &mut Pairs) {
    let (start, end) = section(all, "ENTITIES").unwrap();
    let mut out = Pairs::new();
    for r in records(&all[start..end]) {
        let get = |c: &str| r.iter().find(|p| p.0 == c).map(|p| p.1.trim().parse::<f64>().unwrap());
        if r[0].1 == "DIMENSION"
            && let Some((x, y)) = get("11").zip(get("21"))
        {
            out.extend(solid([x - 4.0, y - 1.5, x + 4.0, y + 1.5], &[("420", WHITE)]));
        }
        out.extend(r);
    }
    all.splice(start..end, out);
}

pub fn cover(text: &str, layers: &[&str], way: &str) -> String {
    let mut p = pairs(text);
    let all = &mut p;
    let white = [("420", WHITE)];
    match way {
        "white fill over" => put(all, false, fill(WIDE, &white, None, "AAAA3")),
        "black fill over" => put(all, false, fill(WIDE, &[("420", "0")], None, "AAAA3")),
        "white fill over, true colour through a layer" => {
            layer_rows(all, layers, &[], &[]);
            let (_, end) = section(all, "TABLES").unwrap();
            let row = [("0", "TABLE"), ("2", "LAYER"), ("70", "1"), ("0", "LAYER"), ("2", "PAPER"), ("70", "0")];
            all.splice(end..end, [list(&row), list(&[("62", "7"), ("420", WHITE), ("0", "ENDTAB")])].concat());
            let mut r = fill(WIDE, &[], None, "AAAA3");
            r.iter_mut().find(|p| p.0 == "8").unwrap().1 = "PAPER".into();
            put(all, false, r);
        }
        "dense hatch over" => put(all, false, fill(WIDE, &[], Some("0.1"), "AAAA3")),
        "two white fills side by side over" => {
            put(all, false, fill([WIDE[0], WIDE[1], 150.0, WIDE[3]], &white, None, "AAAA3"));
            put(all, false, fill([150.0, WIDE[1], WIDE[2], WIDE[3]], &white, None, "AAAA4"));
        }
        "wipeout over" => put(all, false, picture("WIPEOUT", WIDE)),
        "picture over" => put(all, false, picture("IMAGE", WIDE)),
        "white solid over" => put(all, false, solid(WIDE, &white)),
        "wide white polyline over" => {
            let mut r = list(&[("0", "LWPOLYLINE"), ("5", "AAAA5"), ("100", "AcDbEntity"), ("8", "0"), white[0]]);
            r.extend(list(&[("100", "AcDbPolyline"), ("90", "2"), ("70", "0"), ("43", "100000")]));
            r.extend(at(["10", "20"], [WIDE[0], 0.0]));
            r.extend(at(["10", "20"], [WIDE[2], 0.0]));
            put(all, false, r);
        }
        "white lines over" => retraced(all, layers, &white),
        "white wide lines over" => retraced(all, layers, &[("420", WHITE), ("370", "100")]),
        "text mask over" => {
            let mut r =
                list(&[("0", "MTEXT"), ("5", "AAAA6"), ("100", "AcDbEntity"), ("8", "0"), ("100", "AcDbMText")]);
            r.extend(at(["10", "20"], [WIDE[0], WIDE[3]]));
            r.extend(list(&[("40", "100000"), ("41", "100000"), ("71", "1"), ("72", "1"), ("1", "x"), ("90", "3")]));
            r.extend(list(&[("63", "256"), ("45", "1.5"), ("441", "0")]));
            put(all, false, r);
        }
        "white fill in a block over" => {
            put(all, false, fill(WIDE, &white, None, "AAAA3"));
            let (_, end) = section(all, "ENTITIES").unwrap();
            let start = all[..end].iter().rposition(|p| p.1 == "HATCH").unwrap();
            all[start..end].iter_mut().find(|p| p.0 == "8").unwrap().1 = "ONLY".into();
            block(all, &["ONLY"], &[], &[], false);
        }
        "white fill with a used handle over" => {
            number(all);
            put(all, false, fill(WIDE, &white, None, "B0000"));
        }
        "white fill first, sorted to the front" => {
            number(all);
            put(all, true, fill(WIDE, &white, None, "AAAA3"));
            sort(all, "AAAA3", "FFFFFF");
        }
        "block clipped away" => clipped(all, layers, [-45000.0, -45000.0, -44000.0, -44000.0], "1", false),
        "block clipped away inside a block" => {
            clipped(all, layers, [-45000.0, -45000.0, -44000.0, -44000.0], "1", true)
        }
        "colour given twice" => paint(all, layers, &[("420", WHITE), ("420", "0")]),
        "white fill under" => put(all, true, fill(WIDE, &white, None, "AAAA3")),
        "wipeout under" => put(all, true, picture("WIPEOUT", WIDE)),
        "white fill last, sorted to the back" => {
            number(all);
            put(all, false, fill(WIDE, &white, None, "AAAA3"));
            sort(all, "AAAA3", "1");
        }
        "white fill switched off over" => put(all, false, fill(WIDE, &[("420", WHITE), ("60", "1")], None, "AAAA3")),
        "white fill beside" => {
            put(all, false, fill([WIDE[0], WIDE[1], -40000.0, WIDE[3]], &white, None, "AAAA3"));
        }
        "thin hatch over" => put(all, false, fill([-45000.0, -45000.0, -44000.0, -44000.0], &[], Some("3"), "AAAA3")),
        "text masks" => masked(all),
        "block clipped where nothing is" => clipped(all, layers, WIDE, "1", false),
        "block with its clip switched off" => {
            clipped(all, layers, [-45000.0, -45000.0, -44000.0, -44000.0], "0", false)
        }
        other => panic!("{other}"),
    }
    p.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}

pub const MIRRORED_WAYS: [&str; 8] = [
    "stored mirrored",
    "lines as mirrored polylines",
    "lines as mirrored old polylines",
    "block mirrored by its plane",
    "block mirrored by its scale",
    "block mirrored by its plane, stored mirrored inside",
    "block mirrored by its plane with a clip that hides nothing",
    "white fill that a mirror puts beside",
];

pub const HALF_MISPLACED_WAYS: [&str; 2] =
    ["polylines marked mirrored, points left alone", "old polylines marked mirrored, points left alone"];

pub const MISPLACED_WAYS: [&str; 4] = [
    "block marked mirrored, lines left alone",
    "block mirrored by its plane and clipped away",
    "white fill that a mirror puts over",
    "white solid that a mirror puts over",
];

const DOWN: [(&str, &str); 3] = [("210", "0"), ("220", "0"), ("230", "-1")];

fn negated(v: &str) -> String {
    (-v.trim().parse::<f64>().unwrap()).to_string()
}

fn mirror(r: &mut Pairs, down: bool) {
    let kind = r[0].1.clone();
    let codes: &[&str] = match kind.as_str() {
        "LINE" if down => return,
        "LINE" | "TEXT" => &["10", "11"],
        "CIRCLE" | "ARC" | "INSERT" => &["10"],
        "LWPOLYLINE" | "VERTEX" | "HATCH" => &["10", "42"],
        "SOLID" => &["10", "11", "12", "13"],
        "DIMENSION" if down => &["11"],
        other => panic!("{other}"),
    };
    r.iter_mut().filter(|p| codes.contains(&p.0.as_str())).for_each(|p| p.1 = negated(&p.1));
    let turn = |v: &str| (180.0 - v.trim().parse::<f64>().unwrap()).to_string();
    let angle = |r: &Pairs, c: &str| r.iter().position(|p| p.0 == c);
    if let (Some(i), Some(j)) = (angle(r, "50"), angle(r, "51")) {
        (r[i].1, r[j].1) = (turn(&r[j].1), turn(&r[i].1));
    } else if let Some(i) = angle(r, "50") {
        r[i].1 = turn(&r[i].1);
    }
    if down {
        mark(r);
    }
}

fn mark(r: &mut Pairs) {
    let old = r.iter().position(|p| p.0 == "210").filter(|_| r[0].1 == "HATCH");
    if let Some(i) = old {
        r.splice(i..i + 3, list(&DOWN));
    } else {
        r.extend(list(&DOWN));
    }
}

fn each(all: &mut Pairs, layers: &[&str], change: impl Fn(Pairs) -> Pairs) {
    let (start, end) = section(all, "ENTITIES").unwrap();
    let mine = |r: &Pairs| layers.iter().any(|l| r.contains(&("8".into(), (*l).into())));
    let rows = records(&all[start..end]);
    let rows = rows.into_iter().flat_map(|r| if mine(&r) { change(r) } else { r }).collect::<Pairs>();
    all.splice(start..end, rows);
}

fn value(r: &Pairs, code: &str) -> f64 {
    r.iter().find(|p| p.0 == code).map_or(0.0, |p| p.1.trim().parse().unwrap())
}

fn common(r: &Pairs, kind: &str) -> Pairs {
    let keep = ["8", "6", "62", "370", "420"];
    let mut out = list(&[("0", kind)]);
    out.extend(r.iter().filter(|p| keep.contains(&p.0.as_str())).cloned());
    out
}

fn polyline(r: &Pairs, points: &[[f64; 3]], closed: &str) -> Pairs {
    let mut out = common(r, "LWPOLYLINE");
    out.extend(list(&[("100", "AcDbPolyline"), ("90", &points.len().to_string()), ("70", closed)]));
    for [x, y, bulge] in points {
        out.extend(at(["10", "20"], [*x, *y]));
        out.extend(list(&[("42", &bulge.to_string())]));
    }
    out
}

fn old_polyline(r: &Pairs, points: &[[f64; 3]], down: bool) -> Pairs {
    let mut out = common(r, "POLYLINE");
    out.extend(list(&[("66", "1"), ("10", "0"), ("20", "0"), ("30", "0"), ("70", "0")]));
    if down {
        out.extend(list(&DOWN));
    }
    for [x, y, _] in points {
        out.extend(common(r, "VERTEX"));
        out.extend(at(["10", "20"], [*x, *y]));
    }
    out.extend(common(r, "SEQEND"));
    out
}

fn ends(r: &Pairs) -> [[f64; 3]; 2] {
    [[value(r, "10"), value(r, "20"), 0.0], [value(r, "11"), value(r, "21"), 0.0]]
}

fn flipped(points: [[f64; 3]; 2]) -> [[f64; 3]; 2] {
    points.map(|[x, y, bulge]| [-x, y, -bulge])
}

fn placed(all: &mut Pairs, layers: &[&str], insert: &[(&str, &str)], inside: impl Fn(&mut Pairs)) {
    each(all, layers, |mut r| {
        inside(&mut r);
        r
    });
    block(all, layers, &[], insert, false);
}

pub fn mirrored(text: &str, layers: &[&str], way: &str) -> String {
    let mut p = pairs(text);
    let all = &mut p;
    let white = [("420", WHITE)];
    let only =
        |kind: &'static str, make: fn(&Pairs) -> Pairs| move |r: Pairs| if r[0].1 == kind { make(&r) } else { r };
    let marked = |mut r: Pairs| {
        mark(&mut r);
        r
    };
    match way {
        "stored mirrored" => each(all, layers, |mut r| {
            mirror(&mut r, true);
            r
        }),
        "lines as mirrored polylines" => {
            each(
                all,
                layers,
                only("LINE", |r| {
                    let mut out = polyline(r, &flipped(ends(r)), "0");
                    mark(&mut out);
                    out
                }),
            );
        }
        "lines as mirrored old polylines" => {
            each(all, layers, only("LINE", |r| old_polyline(r, &flipped(ends(r)), true)));
        }
        "polylines marked mirrored, points left alone" => {
            each(all, layers, |r| if r[0].1 == "LINE" { marked(polyline(&r, &ends(&r), "0")) } else { r });
        }
        "old polylines marked mirrored, points left alone" => {
            each(all, layers, only("LINE", |r| old_polyline(r, &ends(r), true)));
        }
        "block mirrored by its plane" => placed(all, layers, &DOWN, |r| mirror(r, false)),
        "block mirrored by its scale" => placed(all, layers, &[("41", "-1")], |r| mirror(r, false)),
        "block mirrored by its plane, stored mirrored inside" => placed(all, layers, &DOWN, |r| {
            mirror(r, false);
            mirror(r, true);
        }),
        "block marked mirrored, lines left alone" => placed(all, layers, &DOWN, |_| {}),
        "block mirrored by its plane with a clip that hides nothing" => {
            each(all, layers, |mut r| {
                mirror(&mut r, false);
                r
            });
            clipped_on(all, layers, [-5000.0, WIDE[1], WIDE[2], WIDE[3]], ("1", true), false);
        }
        "block mirrored by its plane and clipped away" => {
            each(all, layers, |mut r| {
                mirror(&mut r, false);
                r
            });
            clipped_on(all, layers, [WIDE[0], WIDE[1], -5000.0, WIDE[3]], ("1", true), false);
        }
        "white fill that a mirror puts beside" => {
            put(all, false, marked(fill([5000.0, WIDE[1], WIDE[2], WIDE[3]], &white, None, "AAAA3")));
        }
        "white fill that a mirror puts over" => {
            put(all, false, marked(fill([WIDE[0], WIDE[1], 5000.0, WIDE[3]], &white, None, "AAAA3")));
        }
        "white solid that a mirror puts over" => {
            put(all, false, marked(solid([WIDE[0], WIDE[1], 5000.0, WIDE[3]], &white)));
        }
        other => panic!("{other}"),
    }
    p.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}
