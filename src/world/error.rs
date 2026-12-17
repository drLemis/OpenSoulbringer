//! Error type for world and map loading.

use std::fmt;
use std::path::PathBuf;

/// Error returned while resolving, reading, or validating world data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldError {
    /// A required or optional file could not be read.
    Io { path: PathBuf, message: String },
    /// A required file is missing.
    MissingFile { path: PathBuf },
    /// A `.hed` file could not be parsed as a map header.
    InvalidHeader { path: PathBuf, message: String },
    /// A `.map` or fixed-size grid file has a bad size or value range.
    InvalidMapData { path: PathBuf, message: String },
    /// A record-oriented level file has a malformed record.
    BadRecord { path: PathBuf, message: String },
    /// `maps.dat` has a malformed row.
    InvalidMapsTable { path: PathBuf, message: String },
    /// The requested map identifier is not present in `maps.dat`.
    UnknownMap { identifier: String },
    /// No `.hed` file in the level folder matched the map file.
    NoMatchingHeader { level: String, map_file: String },
    /// An object or NWOBJ placement falls outside the map grid.
    PlacementOutOfBounds {
        path: PathBuf,
        context: String,
        cell_x: i32,
        cell_y: i32,
        width: u32,
        height: u32,
    },
    /// A placement or object-head reference is invalid.
    InvalidReference { path: PathBuf, message: String },
    /// A `.b16` texture container used for world pages is malformed.
    InvalidTexture { path: PathBuf, message: String },
}

impl WorldError {
    pub fn io(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Io {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn missing(path: impl Into<PathBuf>) -> Self {
        Self::MissingFile { path: path.into() }
    }

    pub fn invalid_header(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::InvalidHeader {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn invalid_map(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::InvalidMapData {
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn bad_record(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::BadRecord {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for WorldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::MissingFile { path } => write!(f, "{}: file is missing", path.display()),
            Self::InvalidHeader { path, message } => {
                write!(f, "{}: invalid map header: {message}", path.display())
            }
            Self::InvalidMapData { path, message } => {
                write!(f, "{}: invalid map data: {message}", path.display())
            }
            Self::BadRecord { path, message } => {
                write!(f, "{}: malformed record: {message}", path.display())
            }
            Self::InvalidMapsTable { path, message } => {
                write!(f, "{}: invalid maps.dat row: {message}", path.display())
            }
            Self::UnknownMap { identifier } => write!(f, "unknown map identifier '{identifier}'"),
            Self::NoMatchingHeader { level, map_file } => write!(
                f,
                "level '{level}' has no .hed file whose MAP NAME matches '{map_file}' with a map file present"
            ),
            Self::PlacementOutOfBounds {
                path,
                context,
                cell_x,
                cell_y,
                width,
                height,
            } => write!(
                f,
                "{}: {context} resolves to cell ({cell_x}, {cell_y}), outside map bounds {width}x{height}",
                path.display()
            ),
            Self::InvalidReference { path, message } => {
                write!(f, "{}: invalid reference: {message}", path.display())
            }
            Self::InvalidTexture { path, message } => {
                write!(f, "{}: invalid b16 texture: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for WorldError {}
