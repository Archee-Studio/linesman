use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use linesman_core::bench::{Report, Row, build, grade, report, tasks};
use linesman_core::error::{Error, Result};
use linesman_core::limits::Limits;
use linesman_core::seal::Seal;

#[derive(Parser)]
#[command(name = "linesman", version, about = "Tests whether agents can draw machines")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Write a set of tasks; makes the key if there is none")]
    Build {
        #[arg(long, help = "Private key file, outside OUT")]
        key: PathBuf,
        #[arg(long, help = "New folder for the tasks")]
        out: PathBuf,
        #[arg(long, default_value_t = 1, help = "Tasks of each kind")]
        each: usize,
        #[arg(long, help = "Folder of open models for the cut track")]
        corpus: Option<PathBuf>,
    },
    #[command(about = "Grade a folder with one answer folder for each task")]
    Grade {
        tasks: PathBuf,
        answers: PathBuf,
        #[arg(long)]
        key: PathBuf,
        #[arg(long)]
        corpus: Option<PathBuf>,
        #[arg(long, help = "Write the report as JSON")]
        out: Option<PathBuf>,
        #[arg(long, help = "Leave out the notes, which can give answers away")]
        blind: bool,
    },
    #[command(about = "Grade the grader: its own answers must score 1 and handed-back tasks 0")]
    Calibrate {
        #[arg(long, default_value_t = 1)]
        each: usize,
        #[arg(long)]
        corpus: Option<PathBuf>,
    },
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("linesman: {e}");
            ExitCode::from(2)
        }
    }
}

fn show(r: &Report) {
    for t in &r.tasks {
        println!("{:<32} {:>6.3}  {}", t.id, t.verdict.score, t.verdict.notes.first().map_or("", String::as_str));
    }
    println!();
    for (name, score) in &r.tracks {
        println!("{name:<32} {score:>6.3}");
    }
    println!("{:<32} {:>6.3}", "score", r.score);
}

fn run(command: Command) -> Result<bool> {
    let limits = Limits::default();
    match command {
        Command::Build { key, out, each, corpus } => {
            let m = build(&key, each, corpus.as_deref(), &out, &limits)?;
            println!("{} tasks in {}. Keep {} private.", m.tasks.len(), out.display(), key.display());
            Ok(true)
        }
        Command::Grade { tasks, answers, key, corpus, out, blind } => {
            let mut r = grade(&tasks, &answers, &key, corpus.as_deref(), &limits)?;
            if blind {
                r.tasks.iter_mut().for_each(|t| t.verdict.notes.clear());
            }
            show(&r);
            if let Some(path) = out {
                std::fs::write(path, serde_json::to_string_pretty(&r)?)?;
            }
            Ok(true)
        }
        Command::Calibrate { each, corpus } => calibrate(each, corpus, &limits),
    }
}

fn calibrate(each: usize, corpus: Option<PathBuf>, limits: &Limits) -> Result<bool> {
    let dir = std::env::temp_dir().join(format!("linesman-calibrate-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let result = (|| {
        let seal = Seal::open_or_create(&dir.join("key"))?;
        let mut rows = Vec::new();
        let mut wrong = 0;
        for t in tasks(&seal, each, corpus.as_deref(), limits)? {
            let (right, back) = (dir.join("right").join(&t.id), dir.join("back").join(&t.id));
            t.write_answer(&right)?;
            t.write(&back)?;
            for name in ["sheet.dxf", "flat.dxf", "section.dxf", "ga.dxf"] {
                let given = ["input.dxf", "views.dxf", "sheet.dxf"].map(|n| back.join(n));
                if let Some(from) = given.iter().find(|p| p.exists() && **p != back.join(name)) {
                    std::fs::copy(from, back.join(name))?;
                }
            }
            let verdict = t.grade(&right, limits);
            if !verdict.passed || t.grade(&back, limits).score > 0.0 {
                wrong += 1;
            }
            rows.push(Row { id: t.id.clone(), track: t.track, verdict });
        }
        if rows.is_empty() {
            return Err(Error::InvalidGeometry("nothing to grade".into()));
        }
        show(&report(seal.id("build"), rows));
        println!("{wrong} tasks graded wrongly");
        Ok(wrong == 0)
    })();
    std::fs::remove_dir_all(&dir)?;
    result
}
