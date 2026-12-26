use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("limit exceeded ({kind}): {detail}")]
    LimitExceeded { kind: &'static str, detail: String },
    #[error("DXF/DWG parse error: {0}")]
    CadParse(String),
    #[error("STEP parse error: {0}")]
    StepParse(String),
    #[error("STL parse error: {0}")]
    StlParse(String),
    #[error("invalid geometry: {0}")]
    InvalidGeometry(String),
    #[error("standard lookup failed: {0}")]
    StandardLookup(String),
}

pub type Result<T> = std::result::Result<T, Error>;
