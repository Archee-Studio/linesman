use serde::{Deserialize, Serialize};

pub const FULL: f64 = 1.0 - 1e-9;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub passed: bool,
    pub score: f64,
    pub notes: Vec<String>,
}

impl Verdict {
    pub fn new(score: f64, notes: Vec<String>) -> Self {
        let score = if score.is_finite() { score.clamp(0.0, 1.0) } else { 0.0 };
        let score = if score >= FULL { 1.0 } else { (score * 1e6).floor() / 1e6 };
        Self { passed: score >= FULL, score, notes }
    }

    pub fn zero(note: impl Into<String>) -> Self {
        Self::new(0.0, vec![note.into()])
    }
}
