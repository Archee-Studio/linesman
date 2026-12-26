use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::cut::{Cut, gen_cut, grade_cut, section_dxf, sources, write_cut_task};
use crate::drive::{Drive, DriveScale, gen_drive};
use crate::drive_grade::{DriveSpec, drive_spec, grade_drive, write_drive_answer, write_drive_task};
use crate::dxf_ir::{AS_PRINTED, ingest_dxf_bytes, read_capped};
use crate::error::{Error, Result};
use crate::families::{FAMILIES, plan, sample};
use crate::limits::Limits;
use crate::part::PartPlan;
use crate::part_grade::grade_part;
use crate::part_sheet::draft;
use crate::reverse_fold::{BendSpec, ReverseFoldTask, ReverseFoldWitness, gen_fold, grade_fold};
use crate::review::{self, Review, gen_review, grade_review};
use crate::seal::Seal;
use crate::verdict::Verdict;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FOLDS: [usize; 3] = [2, 6, 10];
const DRIVES: [(&str, DriveScale); 3] =
    [("small", DriveScale::Small), ("medium", DriveScale::Medium), ("large", DriveScale::Large)];

const FOLD_RULES: &str = "\
input.dxf shows one folded sheet-metal part in four views; task.json gives its thickness, inner bend radius, k factor, \
number of bends and the direction of each view. Unfold it.

Write two files in millimetres:

- flat.dxf ($INSUNITS = 4). Layer CUT_OUTER: each flat panel as its own closed rectangle of four lines. Layer \
CUT_INNER: the holes. Layer BEND: one line for each bend, in the middle of the strip between two panels. A strip is as \
wide as its bend allowance, angle x (inner radius + k x thickness), with the angle in radians.
- bends.json: a list of {\"p1\", \"p2\", \"angle_deg\", \"inner_radius_mm\", \"order\"}, one for each BEND line. A \
positive angle folds towards the viewer of flat.dxf. order counts from 1.

The flat part may lie anywhere and at any angle.

## Scoring

The grader folds flat.dxf again. Panels that end within 0.05 mm of the true part make 60 percent of the score, holes 25 \
percent and the bend table 15 percent. A part that is a mirror image, hits itself while folding, or has fewer than 55 \
percent of its panels in place scores zero.
";

const PART_RULES: &str = "\
Write sheet.dxf in millimetres ($INSUNITS = 4), an A3 sheet with its lower left corner at (0, 0).

- Frame: a rectangle from (20, 10) to (410, 287). Title block: a rectangle from (230, 10) to (410, 50), with the part, \
the material and the scale as text inside it, exactly as given above.
- Draw each view at the stated scale. Outlines are continuous, hidden edges dashed, centre lines dash-dot. Edges that \
the request does not ask for may be left out, but a line that the part does not have costs points.
- Dimensions are DIMENSION entities on the views, with DIMLFAC set for the scale so that they read true sizes. Texts \
are at least 2.5 mm tall, overlap nothing and stay clear of the part. A radius or diameter dimension ends on the arc or \
circle that is drawn.
- Fits stand in the dimension text, as a designation (H7) or as limit deviations (+0.021/0) as asked.
- A surface mark is a text such as Ra 1.6 within 30 mm of the text of the dimension it belongs to.
- A section is hatched where material is cut.

## Scoring

The drawn lines are compared with the true part: the share that is there times the share that belongs there, squared. \
Under one half the sheet scores zero. That factor multiplies the rest: dimensions 40 percent, views 20, and fits, title \
block, drafting and surface marks 10 each. A dimension counts when its number is right, its points lie on the part and \
the distance between them is that number. The rest counts in full once half of the dimensions are right, and falls to \
zero with them.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Track {
    Part,
    Review,
    Fold,
    Cut,
    Drive,
}

impl Track {
    pub fn name(self) -> &'static str {
        match self {
            Self::Part => "part",
            Self::Review => "review",
            Self::Fold => "fold",
            Self::Cut => "cut",
            Self::Drive => "drive",
        }
    }
}

#[derive(Clone, Debug)]
enum Truth {
    Part(Box<PartPlan>),
    Review(Box<PartPlan>, Box<Review>),
    Fold(Box<ReverseFoldTask>, Box<ReverseFoldWitness>),
    Cut(Box<Cut>),
    Drive(Box<DriveSpec>, Box<Drive>),
}

#[derive(Clone, Debug)]
pub struct Task {
    pub id: String,
    pub track: Track,
    truth: Truth,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub track: Track,
    pub files: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub linesman: String,
    pub each: usize,
    pub build: String,
    pub tasks: Vec<Listed>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub track: Track,
    #[serde(flatten)]
    pub verdict: Verdict,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub linesman: String,
    pub build: String,
    pub score: f64,
    pub tracks: BTreeMap<String, f64>,
    pub tasks: Vec<Row>,
}

fn no_room(label: &str) -> Error {
    Error::InvalidGeometry(format!("no task for {label}"))
}

fn part_task(seal: &Seal, label: &str, family: &str, calc: bool) -> Result<PartPlan> {
    (0..50)
        .filter_map(|n| plan(family, &sample(family, seal.seed(&format!("{label}/{n}")), calc)))
        .find(|p| draft(p).is_some())
        .ok_or_else(|| no_room(label))
}

pub fn tasks(seal: &Seal, each: usize, corpus: Option<&Path>, limits: &Limits) -> Result<Vec<Task>> {
    let mut wanted: Vec<(Track, String, String)> = Vec::new();
    for n in 0..each {
        for family in FAMILIES {
            for level in ["given", "calc"] {
                wanted.push((Track::Part, format!("part/{family}/{level}/{n}"), family.to_string()));
            }
            wanted.push((Track::Review, format!("review/{family}/{n}"), family.to_string()));
        }
        wanted.extend(FOLDS.map(|m| (Track::Fold, format!("fold/{m}/{n}"), format!("{m}"))));
        wanted.extend(DRIVES.map(|(name, _)| (Track::Drive, format!("drive/{name}/{n}"), name.to_string())));
    }
    if let Some(dir) = corpus {
        for s in sources(dir)? {
            wanted.push((Track::Cut, format!("cut/{}", s.path), s.path));
        }
    }
    wanted
        .par_iter()
        .map(|(track, label, detail)| {
            let kind = if *track == Track::Cut { String::new() } else { format!("-{detail}") };
            let id = format!("{}{kind}-{}", track.name(), seal.id(label));
            let seed = seal.seed(label);
            let truth = match track {
                Track::Part => Truth::Part(Box::new(part_task(seal, label, detail, label.contains("/calc/"))?)),
                Track::Review => {
                    let (p, r) = (0..50)
                        .find_map(|n| {
                            let p = part_task(seal, &format!("{label}/{n}"), detail, false).ok()?;
                            let r = gen_review(&p, seal.seed(&format!("{label}/{n}/mistakes")))?;
                            Some((p, r))
                        })
                        .ok_or_else(|| no_room(label))?;
                    Truth::Review(Box::new(p), Box::new(r))
                }
                Track::Fold => {
                    let (t, w) = gen_fold(&id, seed, detail.parse().unwrap_or(FOLDS[0]));
                    Truth::Fold(Box::new(t), Box::new(w))
                }
                Track::Cut => {
                    let path = corpus.unwrap_or(Path::new("")).join(detail);
                    match gen_cut(&id, seed, &path, limits) {
                        Ok(cut) => Truth::Cut(Box::new(cut)),
                        Err(Error::InvalidGeometry(_)) => return Ok(None),
                        Err(e) => return Err(e),
                    }
                }
                Track::Drive => {
                    let scale = DRIVES.iter().find(|d| d.0 == detail).map_or(DriveScale::Small, |d| d.1);
                    let drive = gen_drive(seed, scale);
                    Truth::Drive(Box::new(drive_spec(&id, &drive)), Box::new(drive))
                }
            };
            Ok(Some(Task { id, track: *track, truth }))
        })
        .filter_map(Result::transpose)
        .collect()
}

impl Task {
    pub fn write(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = |head: &str, body: &str| std::fs::write(dir.join("TASK.md"), format!("# {head}\n\n{body}"));
        match &self.truth {
            Truth::Part(p) => text(&p.part, &format!("{}\n\n{PART_RULES}\n{AS_PRINTED}", p.request))?,
            Truth::Review(p, r) => {
                let body = format!("{}\n## Request\n\n{}\n\n{PART_RULES}", review::RULES, p.request);
                let body = body.split("\n## Scoring").next().unwrap_or("").to_string() + "\n";
                text(&format!("Review: {}", p.part), &body)?;
                std::fs::write(dir.join("sheet.dxf"), &r.sheet)?;
            }
            Truth::Fold(t, _) => {
                text("Unfold", &format!("{FOLD_RULES}\n{AS_PRINTED}"))?;
                std::fs::write(dir.join("input.dxf"), &t.input_dxf)?;
                let mut v = serde_json::to_value(t)?;
                if let Some(m) = v.as_object_mut() {
                    m.remove("input_dxf");
                }
                std::fs::write(dir.join("task.json"), serde_json::to_string_pretty(&v)?)?;
            }
            Truth::Cut(c) => write_cut_task(c, dir)?,
            Truth::Drive(s, _) => write_drive_task(s, dir)?,
        }
        Ok(())
    }

    pub fn write_answer(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        match &self.truth {
            Truth::Part(p) => {
                let d = draft(p).ok_or_else(|| no_room(&self.id))?;
                std::fs::write(dir.join("sheet.dxf"), d.sheet.to_dxf())?;
            }
            Truth::Review(_, r) => {
                std::fs::write(dir.join("findings.json"), serde_json::to_vec_pretty(&review::answer(&r.faults))?)?;
            }
            Truth::Fold(_, w) => {
                std::fs::write(dir.join("flat.dxf"), &w.flat_dxf)?;
                std::fs::write(dir.join("bends.json"), serde_json::to_vec_pretty(&w.bends)?)?;
            }
            Truth::Cut(c) => std::fs::write(dir.join("section.dxf"), section_dxf(&c.section))?,
            Truth::Drive(_, d) => write_drive_answer(d, dir)?,
        }
        Ok(())
    }

    pub fn grade(&self, dir: &Path, limits: &Limits) -> Verdict {
        if !dir.is_dir() {
            return Verdict::zero("no answer");
        }
        let read = |name: &str| read_capped(&dir.join(name), limits);
        let result = match &self.truth {
            Truth::Part(p) => read("sheet.dxf")
                .and_then(|b| ingest_dxf_bytes("sheet.dxf", &b, limits))
                .map(|s| grade_part(&s, p).verdict),
            Truth::Review(_, r) => read("findings.json").map(|b| grade_review(&b, &r.faults)),
            Truth::Fold(t, w) => read("flat.dxf").and_then(|flat| {
                let bends: Vec<BendSpec> = serde_json::from_slice(&read("bends.json")?)?;
                grade_fold(&flat, &bends, t, w, limits)
            }),
            Truth::Cut(c) => read("section.dxf").and_then(|b| grade_cut(&b, &c.section, limits)),
            Truth::Drive(s, _) => grade_drive(dir, s, limits),
        };
        result.unwrap_or_else(|e| Verdict::zero(e.to_string()))
    }
}

fn hashes(dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.insert(name, blake3::hash(&std::fs::read(&p)?).to_hex().to_string());
    }
    Ok(out)
}

fn whole(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let mut base = path.as_path();
    let mut rest = Vec::new();
    while !base.exists() {
        rest.extend(base.file_name().map(std::ffi::OsStr::to_os_string));
        base = base.parent().unwrap_or(Path::new("/"));
    }
    let mut out = base.canonicalize()?;
    out.extend(rest.iter().rev());
    Ok(out)
}

pub fn build(key: &Path, each: usize, corpus: Option<&Path>, out: &Path, limits: &Limits) -> Result<Manifest> {
    if whole(key)?.starts_with(whole(out)?) {
        return Err(Error::InvalidGeometry("keep the key outside the folder that you hand out".into()));
    }
    if out.is_dir() && std::fs::read_dir(out)?.next().is_some() {
        return Err(Error::InvalidGeometry(format!("{} is not empty", out.display())));
    }
    let seal = Seal::open_or_create(key)?;
    let list = tasks(&seal, each, corpus, limits)?;
    let mut listed = list
        .par_iter()
        .map(|t| {
            let dir = out.join("tasks").join(&t.id);
            t.write(&dir)?;
            Ok(Listed { id: t.id.clone(), track: t.track, files: hashes(&dir)? })
        })
        .collect::<Result<Vec<_>>>()?;
    listed.sort_by(|a, b| a.id.cmp(&b.id));
    let manifest = Manifest { linesman: VERSION.into(), each, build: seal.id("build"), tasks: listed };
    std::fs::write(out.join("MANIFEST.json"), serde_json::to_string_pretty(&manifest)?)?;
    if let Some(dir) = corpus {
        let mut rows: Vec<String> =
            sources(dir)?.iter().map(|s| format!("| {} | {} | {} |", s.source, s.license, s.url)).collect();
        rows.sort();
        rows.dedup();
        let text = format!(
            "# Credits\n\nThe cut tasks are made from these open models. Their views are drawn from the originals and \
             the models themselves are not included.\n\n| Source | Licence | From |\n|---|---|---|\n{}\n",
            rows.join("\n")
        );
        std::fs::write(out.join("CREDITS.md"), text)?;
    }
    Ok(manifest)
}

pub fn grade(built: &Path, answers: &Path, key: &Path, corpus: Option<&Path>, limits: &Limits) -> Result<Report> {
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(built.join("MANIFEST.json"))?)?;
    let seal = Seal::open(key)?;
    if manifest.linesman != VERSION || manifest.build != seal.id("build") {
        return Err(Error::InvalidGeometry("these tasks were built with another key or another version".into()));
    }
    let list = tasks(&seal, manifest.each, corpus, limits)?;
    let missing = manifest.tasks.iter().filter(|m| !list.iter().any(|t| t.id == m.id)).count();
    if missing > 0 {
        return Err(Error::InvalidGeometry(format!("{missing} tasks cannot be made again; is --corpus missing?")));
    }
    for m in &manifest.tasks {
        if hashes(&built.join("tasks").join(&m.id))? != m.files {
            return Err(Error::InvalidGeometry(format!("the files of {} have been changed", m.id)));
        }
    }
    let mut rows: Vec<Row> = list
        .par_iter()
        .map(|t| Row { id: t.id.clone(), track: t.track, verdict: t.grade(&answers.join(&t.id), limits) })
        .collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(report(manifest.build, rows))
}

pub fn report(build: String, tasks: Vec<Row>) -> Report {
    let mut sums: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for r in &tasks {
        let s = sums.entry(r.track.name().to_string()).or_default();
        s.0 += r.verdict.score;
        s.1 += 1.0;
    }
    let tracks: BTreeMap<String, f64> = sums.into_iter().map(|(k, (sum, n))| (k, sum / n)).collect();
    let score = tracks.values().sum::<f64>() / tracks.len().max(1) as f64;
    Report { linesman: VERSION.into(), build, score, tracks, tasks }
}
