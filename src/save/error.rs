//! Error type for the save and load module.

use std::fmt;
use std::path::PathBuf;

/// Errors returned by save parsing, validation, and file I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// A required save file does not exist.
    MissingFile { path: PathBuf },
    /// A slot directory is absent, not a directory, or holds no save files.
    EmptySlot { slot: i32, path: PathBuf },
    /// One component of a slot bundle is missing while other components exist.
    MissingComponent {
        slot: i32,
        file: &'static str,
        path: PathBuf,
    },
    /// The slot number is outside the documented range (`-2`, `-1`, `0..=4`).
    InvalidSlot { slot: i32 },
    /// Reading or writing a save file failed.
    Io { path: PathBuf, message: String },
    /// The file ends before a field or record can be read.
    Truncated {
        file: &'static str,
        offset: usize,
        needed: usize,
        available: usize,
    },
    /// A section marker does not match the expected literal.
    BadMarker {
        file: &'static str,
        offset: usize,
        expected: String,
        found: String,
    },
    /// The file is structurally invalid.
    Corrupt {
        file: &'static str,
        offset: usize,
        message: String,
    },
    /// A version field holds a value this module does not support.
    UnsupportedVersion {
        file: &'static str,
        found: u32,
        expected: u32,
    },
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFile { path } => write!(f, "{}: file not found", path.display()),
            Self::EmptySlot { slot, path } => {
                write!(
                    f,
                    "slot {slot}: empty or missing save slot ({})",
                    path.display()
                )
            }
            Self::MissingComponent { slot, file, path } => write!(
                f,
                "slot {slot}: missing required save component {file} ({})",
                path.display()
            ),
            Self::InvalidSlot { slot } => {
                write!(f, "invalid save slot {slot} (expected -2, -1, or 0..=4)")
            }
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::Truncated {
                file,
                offset,
                needed,
                available,
            } => write!(
                f,
                "{file}: truncated data at offset 0x{offset:X}: need {needed} byte(s), {available} available"
            ),
            Self::BadMarker {
                file,
                offset,
                expected,
                found,
            } => write!(
                f,
                "{file}: bad marker at offset 0x{offset:X}: expected {expected}, found {found}"
            ),
            Self::Corrupt {
                file,
                offset,
                message,
            } => write!(f, "{file}: corrupt data at offset 0x{offset:X}: {message}"),
            Self::UnsupportedVersion {
                file,
                found,
                expected,
            } => write!(
                f,
                "{file}: unsupported format version {found} (expected {expected})"
            ),
        }
    }
}

impl std::error::Error for SaveError {}
