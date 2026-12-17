//! Error types for the audio module.

use std::fmt;
use std::path::PathBuf;

/// Error returned by audio data parsers, asset lookups, and cutscene helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioError {
    /// Optional path associated with the failure.
    pub path: Option<PathBuf>,
    /// Human-readable error message.
    pub message: String,
}

impl AudioError {
    /// Create an error without a path.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            path: None,
            message: message.into(),
        }
    }

    /// Create an error with a path.
    pub fn with_path(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self {
            path: Some(path.into()),
            message: message.into(),
        }
    }

    /// Convert a data-module error into an audio error.
    pub fn from_data(error: crate::data::DataError) -> Self {
        Self {
            path: Some(error.path),
            message: error.message,
        }
    }
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{}: {}", path.display(), self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for AudioError {}

/// Result type for audio operations.
pub type AudioResult<T> = Result<T, AudioError>;
