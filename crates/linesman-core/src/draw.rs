use std::fmt::Write as _;

use crate::dxf_ir::LinetypeClass;

pub type Pt = [f64; 2];

pub const OUTLINE: &str = "OUTLINE";
pub const HIDDEN: &str = "HIDDEN";
pub const CENTER: &str = "CENTER";
pub const DIMS: &str = "DIMS";
pub const HATCH: &str = "HATCH";
pub const FRAME: &str = "FRAME";
pub const TEXT: &str = "TEXT";

const LAYERS: [(&str, &str, u8); 7] = [
    (OUTLINE, "CONTINUOUS", 7),
    (HIDDEN, "DASHED", 3),
    (CENTER, "CENTER", 1),
    (DIMS, "CONTINUOUS", 4),
    (HATCH, "CONTINUOUS", 8),
    (FRAME, "CONTINUOUS", 7),
    (TEXT, "CONTINUOUS", 7),
];

pub fn is_note_layer(layer: &str) -> bool {
    matches!(layer, DIMS | FRAME | TEXT | HATCH)
}

pub fn layer_of(class: LinetypeClass) -> &'static str {
    match class {
        LinetypeClass::Solid => OUTLINE,
        LinetypeClass::Dashed => HIDDEN,
        LinetypeClass::DashDot => CENTER,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measure {
    Across { p1: Pt, p2: Pt, vertical: bool },
    Diameter { c: Pt, r: f64, angle: f64 },
    Radius { c: Pt, r: f64, angle: f64 },
    Angle { v: Pt, p1: Pt, p2: Pt },
}

#[derive(Clone, Debug, PartialEq)]
pub struct DimOut {
    pub measure: Measure,
    pub text: String,
    pub shown: String,
    pub text_at: Pt,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ent {
    Line { a: Pt, b: Pt, layer: &'static str },
    Poly { pts: Vec<(Pt, f64)>, closed: bool, layer: &'static str },
    Circle { c: Pt, r: f64, layer: &'static str },
    Arc { c: Pt, r: f64, from: f64, to: f64, layer: &'static str },
    Text { at: Pt, height: f64, text: String, layer: &'static str },
    Hatch { loops: Vec<Vec<Pt>> },
    Dim(DimOut),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub ents: Vec<Ent>,
    pub lfac: f64,
    pub text_height: f64,
}

impl Default for Sheet {
    fn default() -> Self {
        Self { ents: Vec::new(), lfac: 1.0, text_height: 3.5 }
    }
}

pub fn polar(c: Pt, r: f64, deg: f64) -> Pt {
    let (s, k) = deg.to_radians().sin_cos();
    [c[0] + r * k, c[1] + r * s]
}

impl Sheet {
    pub fn line(&mut self, a: Pt, b: Pt, layer: &'static str) {
        self.ents.push(Ent::Line { a, b, layer });
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, layer: &'static str) {
        let pts = vec![([x, y], 0.0), ([x + w, y], 0.0), ([x + w, y + h], 0.0), ([x, y + h], 0.0)];
        self.ents.push(Ent::Poly { pts, closed: true, layer });
    }

    pub fn circle(&mut self, c: Pt, r: f64, layer: &'static str) {
        self.ents.push(Ent::Circle { c, r, layer });
    }

    pub fn text(&mut self, at: Pt, height: f64, text: &str, layer: &'static str) {
        self.ents.push(Ent::Text { at, height, text: text.to_string(), layer });
    }

    pub fn dim(&mut self, measure: Measure, text: &str, shown: &str, text_at: Pt) {
        self.ents.push(Ent::Dim(DimOut { measure, text: text.to_string(), shown: shown.to_string(), text_at }));
    }

    pub fn to_dxf(&self) -> String {
        Writer::default().sheet(self)
    }
}

#[derive(Default)]
struct Writer {
    out: String,
    next: u32,
}

impl Writer {
    fn p(&mut self, code: i32, value: impl std::fmt::Display) {
        let _ = writeln!(self.out, "{code}\n{value}");
    }

    fn f(&mut self, code: i32, value: f64) {
        let _ = writeln!(self.out, "{code}\n{value:.6}");
    }

    fn xy(&mut self, code: i32, at: Pt) {
        self.f(code, at[0]);
        self.f(code + 10, at[1]);
        self.f(code + 20, 0.0);
    }

    fn handle(&mut self) {
        self.next += 1;
        let h = format!("{:X}", 0x100 + self.next);
        self.p(5, h);
    }

    fn table(&mut self, name: &str, rows: usize) {
        self.p(0, "TABLE");
        self.p(2, name);
        self.handle();
        self.p(100, "AcDbSymbolTable");
        self.p(70, rows);
    }

    fn row(&mut self, kind: &str, class: &str, name: &str) {
        self.p(0, kind);
        if kind == "DIMSTYLE" {
            self.next += 1;
            let h = format!("{:X}", 0x100 + self.next);
            self.p(105, h);
        } else {
            self.handle();
        }
        self.p(100, "AcDbSymbolTableRecord");
        self.p(100, class);
        self.p(2, name);
    }

    fn head(&mut self, kind: &str, layer: &str, class: &str) {
        self.p(0, kind);
        self.handle();
        self.p(100, "AcDbEntity");
        self.p(8, layer);
        self.p(100, class);
    }

    fn sheet(mut self, sheet: &Sheet) -> String {
        let dims: Vec<&DimOut> =
            sheet.ents.iter().filter_map(|e| if let Ent::Dim(d) = e { Some(d) } else { None }).collect();
        self.header();
        self.tables(sheet, dims.len());
        self.p(0, "SECTION");
        self.p(2, "BLOCKS");
        for name in ["*Model_Space", "*Paper_Space"] {
            self.block_open(name);
            self.block_close();
        }
        for (i, d) in dims.iter().enumerate() {
            self.block_open(&format!("*D{}", i + 1));
            self.dim_block(d, sheet.text_height);
            self.block_close();
        }
        self.p(0, "ENDSEC");
        self.p(0, "SECTION");
        self.p(2, "ENTITIES");
        let mut n = 0;
        for e in &sheet.ents {
            if let Ent::Dim(d) = e {
                n += 1;
                self.dimension(d, n);
            } else {
                self.ent(e);
            }
        }
        self.p(0, "ENDSEC");
        self.p(0, "SECTION");
        self.p(2, "OBJECTS");
        self.p(0, "DICTIONARY");
        self.p(5, "C");
        self.p(330, "0");
        self.p(100, "AcDbDictionary");
        self.p(281, 1);
        self.p(0, "ENDSEC");
        self.p(0, "EOF");
        self.out
    }

    fn header(&mut self) {
        self.p(0, "SECTION");
        self.p(2, "HEADER");
        self.p(9, "$ACADVER");
        self.p(1, "AC1032");
        self.p(9, "$HANDSEED");
        self.p(5, "FFFFF");
        self.p(9, "$INSUNITS");
        self.p(70, 4);
        self.p(9, "$MEASUREMENT");
        self.p(70, 1);
        self.p(0, "ENDSEC");
    }

    fn tables(&mut self, sheet: &Sheet, dims: usize) {
        self.p(0, "SECTION");
        self.p(2, "TABLES");
        self.table("LTYPE", 5);
        for name in ["ByBlock", "ByLayer", "CONTINUOUS"] {
            self.row("LTYPE", "AcDbLinetypeTableRecord", name);
            self.linetype(&[]);
        }
        self.row("LTYPE", "AcDbLinetypeTableRecord", "DASHED");
        self.linetype(&[4.0, -2.0]);
        self.row("LTYPE", "AcDbLinetypeTableRecord", "CENTER");
        self.linetype(&[10.0, -2.0, 2.0, -2.0]);
        self.p(0, "ENDTAB");
        self.table("LAYER", LAYERS.len() + 1);
        for (name, linetype, color) in [("0", "CONTINUOUS", 7)].iter().chain(LAYERS.iter()) {
            self.row("LAYER", "AcDbLayerTableRecord", name);
            self.p(70, 0);
            self.p(62, color);
            self.p(6, linetype);
        }
        self.p(0, "ENDTAB");
        self.table("STYLE", 1);
        self.row("STYLE", "AcDbTextStyleTableRecord", "Standard");
        self.p(70, 0);
        self.f(40, 0.0);
        self.f(41, 1.0);
        self.p(3, "txt");
        self.p(0, "ENDTAB");
        self.table("APPID", 1);
        self.row("APPID", "AcDbRegAppTableRecord", "ACAD");
        self.p(70, 0);
        self.p(0, "ENDTAB");
        self.table("DIMSTYLE", 1);
        self.row("DIMSTYLE", "AcDbDimStyleTableRecord", "ISO-35");
        self.p(70, 0);
        self.f(41, 3.0);
        self.f(42, 1.0);
        self.f(44, 2.0);
        self.f(140, sheet.text_height);
        self.f(144, sheet.lfac);
        self.f(147, 1.0);
        self.p(77, 1);
        self.p(78, 8);
        self.p(271, 2);
        self.p(0, "ENDTAB");
        self.table("BLOCK_RECORD", dims + 2);
        for i in 0..dims + 2 {
            let name = match i {
                0 => "*Model_Space".to_string(),
                1 => "*Paper_Space".to_string(),
                n => format!("*D{}", n - 1),
            };
            self.row("BLOCK_RECORD", "AcDbBlockTableRecord", &name);
        }
        self.p(0, "ENDTAB");
        self.p(0, "ENDSEC");
    }

    fn linetype(&mut self, dashes: &[f64]) {
        self.p(70, 0);
        self.p(3, "");
        self.p(72, 65);
        self.p(73, dashes.len());
        self.f(40, dashes.iter().map(|d| d.abs()).sum());
        for d in dashes {
            self.f(49, *d);
            self.p(74, 0);
        }
    }

    fn block_open(&mut self, name: &str) {
        self.head("BLOCK", "0", "AcDbBlockBegin");
        self.p(2, name);
        self.p(70, i32::from(name.starts_with("*D")));
        self.xy(10, [0.0, 0.0]);
        self.p(3, name);
        self.p(1, "");
    }

    fn block_close(&mut self) {
        self.head("ENDBLK", "0", "AcDbBlockEnd");
    }

    fn ent(&mut self, e: &Ent) {
        match e {
            Ent::Line { a, b, layer } => {
                self.head("LINE", layer, "AcDbLine");
                self.xy(10, *a);
                self.xy(11, *b);
            }
            Ent::Poly { pts, closed, layer } => {
                self.head("LWPOLYLINE", layer, "AcDbPolyline");
                self.p(90, pts.len());
                self.p(70, i32::from(*closed));
                for (at, bulge) in pts {
                    self.f(10, at[0]);
                    self.f(20, at[1]);
                    if *bulge != 0.0 {
                        let _ = writeln!(self.out, "42\n{bulge:.12}");
                    }
                }
            }
            Ent::Circle { c, r, layer } => {
                self.head("CIRCLE", layer, "AcDbCircle");
                self.xy(10, *c);
                self.f(40, *r);
            }
            Ent::Arc { c, r, from, to, layer } => {
                self.head("ARC", layer, "AcDbCircle");
                self.xy(10, *c);
                self.f(40, *r);
                self.p(100, "AcDbArc");
                self.f(50, from.rem_euclid(360.0));
                self.f(51, to.rem_euclid(360.0));
            }
            Ent::Text { at, height, text, layer } => {
                self.head("TEXT", layer, "AcDbText");
                self.xy(10, *at);
                self.f(40, *height);
                self.p(1, text);
                self.p(100, "AcDbText");
            }
            Ent::Hatch { loops } => {
                self.head("HATCH", HATCH, "AcDbHatch");
                self.xy(10, [0.0, 0.0]);
                self.f(210, 0.0);
                self.f(220, 0.0);
                self.f(230, 1.0);
                self.p(2, "ANSI31");
                self.p(70, 0);
                self.p(71, 0);
                self.p(91, loops.len());
                for l in loops {
                    self.p(92, 3);
                    self.p(72, 0);
                    self.p(73, 1);
                    self.p(93, l.len());
                    for at in l {
                        self.f(10, at[0]);
                        self.f(20, at[1]);
                    }
                    self.p(97, 0);
                }
                self.p(75, 0);
                self.p(76, 1);
                self.f(52, 0.0);
                self.f(41, 1.0);
                self.p(77, 0);
                self.p(78, 1);
                self.f(53, 45.0);
                self.f(43, 0.0);
                self.f(44, 0.0);
                self.f(45, -2.245_064);
                self.f(46, 2.245_064);
                self.p(79, 0);
                self.p(98, 0);
            }
            Ent::Dim(_) => {}
        }
    }

    fn dimension(&mut self, d: &DimOut, n: usize) {
        self.head("DIMENSION", DIMS, "AcDbDimension");
        self.p(2, format!("*D{n}"));
        let (kind, base) = match d.measure {
            Measure::Across { p1, vertical, .. } => {
                (32, if vertical { [d.text_at[0], p1[1]] } else { [p1[0], d.text_at[1]] })
            }
            Measure::Angle { v, p1, p2 } => {
                let away = (d.text_at[0] - v[0]).hypot(d.text_at[1] - v[1]);
                let mid = [p1[0] + p2[0] - 2.0 * v[0], p1[1] + p2[1] - 2.0 * v[1]];
                let long = mid[0].hypot(mid[1]).max(1e-9);
                (37, [v[0] + away * mid[0] / long, v[1] + away * mid[1] / long])
            }
            Measure::Diameter { c, r, angle } => (35, polar(c, r, angle + 180.0)),
            Measure::Radius { c, .. } => (36, c),
        };
        self.xy(10, base);
        self.xy(11, d.text_at);
        self.p(70, kind + 128);
        self.p(71, 5);
        self.p(1, &d.text);
        self.p(3, "ISO-35");
        match d.measure {
            Measure::Across { p1, p2, vertical } => {
                self.p(100, "AcDbAlignedDimension");
                self.xy(13, p1);
                self.xy(14, p2);
                self.f(50, if vertical { 90.0 } else { 0.0 });
                self.p(100, "AcDbRotatedDimension");
            }
            Measure::Diameter { c, r, angle } => {
                self.p(100, "AcDbDiametricDimension");
                self.xy(15, polar(c, r, angle));
                self.f(40, 0.0);
            }
            Measure::Radius { c, r, angle } => {
                self.p(100, "AcDbRadialDimension");
                self.xy(15, polar(c, r, angle));
                self.f(40, 0.0);
            }
            Measure::Angle { v, p1, p2 } => {
                self.p(100, "AcDb3PointAngularDimension");
                self.xy(13, p1);
                self.xy(14, p2);
                self.xy(15, v);
            }
        }
    }

    fn dim_block(&mut self, d: &DimOut, height: f64) {
        let mut lines: Vec<(Pt, Pt)> = Vec::new();
        match d.measure {
            Measure::Across { p1, p2, vertical } => {
                let t = d.text_at;
                let (q1, q2) = if vertical { ([t[0], p1[1]], [t[0], p2[1]]) } else { ([p1[0], t[1]], [p2[0], t[1]]) };
                lines.extend([(p1, q1), (p2, q2)]);
                let i = usize::from(vertical);
                let (lo, hi) = if q1[i] < q2[i] { (q1, q2) } else { (q2, q1) };
                let wide = crate::text::normal(&d.shown).chars().count() as f64 * height * 0.45;
                let gap = if vertical { height } else { wide };
                let at = |v: f64| if vertical { [t[0], v] } else { [v, t[1]] };
                let (from, to) = (t[i] - gap, t[i] + gap);
                if from > lo[i] {
                    lines.push((lo, at(from.min(hi[i]))));
                }
                if to < hi[i] {
                    lines.push((at(to.max(lo[i])), hi));
                }
                let long = (hi[i] - lo[i]).min(6.0) / 3.0;
                for (end, step) in [(lo, long), (hi, -long)] {
                    for side in [-0.3, 0.3] {
                        let mut tip = end;
                        tip[i] += step;
                        tip[1 - i] += side * long;
                        lines.push((end, tip));
                    }
                }
            }
            Measure::Diameter { c, r, angle } => {
                lines.push((polar(c, r, angle + 180.0), polar(c, r, angle)));
                lines.push((polar(c, r, angle), d.text_at));
            }
            Measure::Radius { c, r, angle } => {
                lines.push((c, polar(c, r, angle)));
                lines.push((polar(c, r, angle), d.text_at));
            }
            Measure::Angle { p1, p2, .. } => {
                lines.push((p1, d.text_at));
                lines.push((p2, d.text_at));
            }
        }
        for (a, b) in lines {
            self.ent(&Ent::Line { a, b, layer: DIMS });
        }
        self.head("MTEXT", DIMS, "AcDbMText");
        self.xy(10, d.text_at);
        self.f(40, height);
        self.p(71, 5);
        self.p(72, 1);
        self.p(1, &d.shown);
    }
}
