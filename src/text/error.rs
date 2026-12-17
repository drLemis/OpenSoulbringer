//! Error types for the text and UI module.

use std::fmt;
use std::path::PathBuf;

/// Error returned by `.fnt` parsing, glyph-page loading, localization, and UI
/// drawing helpers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// A file could not be read or no file matched a case-insensitive lookup.
    Io { path: PathBuf, message: String },
    /// A `.fnt` header, record table, or record field is invalid.
    MalformedFnt(String),
    /// The trailing kerning block of a `.fnt` file is invalid.
    MalformedKerning(String),
    /// A palette file is not exactly 768 bytes.
    MalformedPalette(String),
    /// A glyph page is not exactly 256 x 256 8-bit indices.
    MalformedPage(String),
    /// A renderer call failed while uploading a page or recording a draw.
    Renderer(String),
    /// A requested font is not present in a [`crate::text::FontSet`].
    MissingFont(String),
}

impl TextError {
    pub(crate) fn io(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Io {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::MalformedFnt(message) => write!(f, "malformed .fnt file: {message}"),
            Self::MalformedKerning(message) => write!(f, "malformed .fnt kerning block: {message}"),
            Self::MalformedPalette(message) => write!(f, "malformed palette: {message}"),
            Self::MalformedPage(message) => write!(f, "malformed glyph page: {message}"),
            Self::Renderer(message) => write!(f, "renderer error: {message}"),
            Self::MissingFont(name) => write!(f, "font '{name}' is not loaded"),
        }
    }
}

impl std::error::Error for TextError {}
