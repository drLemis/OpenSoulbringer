//! Data format module.
//!
//! Phase 1 owns readers for `.s` scripts, `.b16` textures, `NWOBJ.DAT`,
//! `s_main.sav`, `lang.dat`, and Bink video metadata.
//!
//! Each format module exposes `inspect_file(path) -> DataResult<Vec<String>>`.
//! The returned lines describe one parsed file without its path. The CLI adds
//! the path and groups results by format.

use std::fmt;
use std::path::{Path, PathBuf};

/// Error returned when a format reader cannot parse a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataError {
    pub path: PathBuf,
    pub message: String,
}

impl DataError {
    pub fn new(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

impl std::error::Error for DataError {}

/// Result type for format readers.
pub type DataResult<T> = Result<T, DataError>;

/// Stable summary lines for one parsed file.
pub type FileSummary = Vec<String>;

pub mod b16;
pub mod bink;
pub mod lang;
pub mod nwobj;
pub mod save;
pub mod script;

/// Return the format name used by the inspection command for a path.
pub fn format_kind(path: &Path) -> Option<&'static str> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match (ext.as_str(), file_name.as_str()) {
        ("s", _) => Some("script"),
        ("b16", _) => Some("b16"),
        (_, "nwobj.dat") => Some("nwobj"),
        (_, "s_main.sav") => Some("save"),
        (_, "lang.dat") => Some("lang"),
        (_, name) if name.ends_with(".uni") || name.ends_with(".ppu") => Some("lang"),
        ("bk", _) | ("bik", _) => Some("bink"),
        _ => None,
    }
}

/// Inspect a file with the matching format reader.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    match format_kind(path) {
        Some("script") => script::inspect_file(path),
        Some("b16") => b16::inspect_file(path),
        Some("nwobj") => nwobj::inspect_file(path),
        Some("save") => save::inspect_file(path),
        Some("lang") => lang::inspect_file(path),
        Some("bink") => bink::inspect_file(path),
        Some(other) => Err(DataError::new(
            path,
            format!("no inspector for format {other}"),
        )),
        None => Err(DataError::new(path, "unsupported format")),
    }
}
