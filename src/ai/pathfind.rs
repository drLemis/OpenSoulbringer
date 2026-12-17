//! Partial loaders for the original AI navigation cache files.
//!
//! `pathfind.tyy` and `pathfind.tyz` are read only by `data\ai.dll`
//! (`ghidra/notes/ai-combat.md` section 2.1 and `docs/notes/map-format.md`).
//!
//! Confirmed `pathfind.tyy` layout:
//!
//! - Offset `0`: five little-endian `u32` values `(a, b, c, W - 1, H - 1)`.
//!   `W - 1` and `H - 1` match the `.hed` dimensions in all 58 maps.
//! - The last `4 * W * H` bytes are a row-major `u32` grid with one value per
//!   map cell (observed values `0..=a`).
//! - The middle section starts at offset `20` and ends at the start of the
//!   trailing grid. Known fragments (sampled maps): `b` ten-byte records
//!   starting at offset `20`, each with a 2-byte header (`07` plus a direction
//!   byte in `{0, 2, 4, 6}`) and four `u16` coordinates, followed by an
//!   `FF FF FF FF` marker at `20 + b * 10`, then 20 zero bytes and further
//!   variable records. The full meaning of `a`, `b`, `c`, and these records
//!   is open, so this loader preserves the middle section as opaque bytes
//!   and exposes only the validated header and trailing per-cell grid.
//!
//! Confirmed `pathfind.tyz` layout:
//!
//! - Offset `0`: two little-endian `u32` values (for example `(588, 3256)` in
//!   `tpalace`, `(63, 490)` in `obelisk`).
//! - All remaining bytes are preserved as opaque data because the record
//!   layout is open.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Length of the fixed `pathfind.tyy` header in bytes.
pub const PATHFIND_TYY_HEADER_LEN: usize = 20;
/// Length of the fixed `pathfind.tyz` header in bytes.
pub const PATHFIND_TYZ_HEADER_LEN: usize = 8;
const TYY_FILE: &str = "pathfind.tyy";
const TYZ_FILE: &str = "pathfind.tyz";

/// Parsed fixed `pathfind.tyy` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathfindTyyHeader {
    /// First header word; observed as the maximum grid value/sentinel.
    pub a: u32,
    /// Second header word; observed to match the count of 10-byte records in
    /// the middle section in sampled levels.
    pub b: u32,
    /// Third header word; meaning open.
    pub c: u32,
    /// Grid width (`W - 1 + 1`).
    pub width: u32,
    /// Grid height.
    pub height: u32,
}

/// Parsed `pathfind.tyy` file with an opaque middle section and per-cell grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathfindTyy {
    /// Fixed header.
    pub header: PathfindTyyHeader,
    /// Opaque bytes between offset `20` and the trailing grid.
    pub middle: Vec<u8>,
    /// Row-major per-cell grid (`width * height` values), read from the last
    /// `4 * width * height` bytes of the file.
    pub grid: Vec<u32>,
}

impl PathfindTyy {
    /// Parse a complete `pathfind.tyy` byte image.
    pub fn parse(bytes: &[u8]) -> Result<Self, PathfindError> {
        parse_tyy_bytes(bytes)
    }

    /// Read and parse a `pathfind.tyy` file from disk.
    pub fn read(path: &Path) -> Result<Self, PathfindError> {
        let bytes = fs::read(path).map_err(|err| PathfindError::Io {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;
        Self::parse(&bytes)
    }

    /// Per-cell value at `(x, y)` when in bounds.
    pub fn grid_value(&self, x: u32, y: u32) -> Option<u32> {
        if x >= self.header.width || y >= self.header.height {
            return None;
        }
        let index = y as usize * self.header.width as usize + x as usize;
        self.grid.get(index).copied()
    }

    /// One row of per-cell values.
    pub fn grid_row(&self, y: u32) -> Option<&[u32]> {
        if y >= self.header.height {
            return None;
        }
        let width = self.header.width as usize;
        let start = y as usize * width;
        self.grid.get(start..start + width)
    }

    /// Number of cells (`width * height`).
    pub fn cell_count(&self) -> usize {
        self.grid.len()
    }

    /// Middle section length in bytes.
    pub fn middle_len(&self) -> usize {
        self.middle.len()
    }

    /// Total original file size reconstructed from the parsed parts.
    pub fn total_len(&self) -> usize {
        PATHFIND_TYY_HEADER_LEN + self.middle.len() + self.grid.len() * 4
    }
}

/// Parsed `pathfind.tyz` file with its two-word header and opaque tail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathfindTyz {
    /// First header word.
    pub first: u32,
    /// Second header word.
    pub second: u32,
    /// All bytes after the 8-byte header (record layout open).
    pub data: Vec<u8>,
}

impl PathfindTyz {
    /// Parse a complete `pathfind.tyz` byte image.
    pub fn parse(bytes: &[u8]) -> Result<Self, PathfindError> {
        parse_tyz_bytes(bytes)
    }

    /// Read and parse a `pathfind.tyz` file from disk.
    pub fn read(path: &Path) -> Result<Self, PathfindError> {
        let bytes = fs::read(path).map_err(|err| PathfindError::Io {
            path: path.to_path_buf(),
            message: err.to_string(),
        })?;
        Self::parse(&bytes)
    }

    /// Total file size reconstructed from header and data.
    pub fn total_len(&self) -> usize {
        PATHFIND_TYZ_HEADER_LEN + self.data.len()
    }
}

/// Load a `pathfind.tyy` file from disk.
pub fn load_pathfind_tyy(path: &Path) -> Result<PathfindTyy, PathfindError> {
    PathfindTyy::read(path)
}

/// Load a `pathfind.tyz` file from disk.
pub fn load_pathfind_tyz(path: &Path) -> Result<PathfindTyz, PathfindError> {
    PathfindTyz::read(path)
}

/// Errors returned by `pathfind.tyy` / `pathfind.tyz` parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathfindError {
    /// File read failed.
    Io { path: PathBuf, message: String },
    /// File is shorter than the fixed header.
    TruncatedHeader {
        file: &'static str,
        needed: usize,
        available: usize,
    },
    /// Header fields are structurally invalid.
    InvalidHeader { file: &'static str, message: String },
    /// File is shorter than header plus the trailing per-cell grid.
    TruncatedGrid {
        file: &'static str,
        width: u32,
        height: u32,
        needed: usize,
        available: usize,
    },
    /// Header dimensions or byte sizes overflowed `usize`/`u32`.
    SizeOverflow { file: &'static str, message: String },
}

impl fmt::Display for PathfindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::TruncatedHeader {
                file,
                needed,
                available,
            } => write!(
                f,
                "{file}: truncated header: need {needed} bytes, got {available}"
            ),
            Self::InvalidHeader { file, message } => write!(f, "{file}: invalid header: {message}"),
            Self::TruncatedGrid {
                file,
                width,
                height,
                needed,
                available,
            } => write!(
                f,
                "{file}: truncated grid for {width}x{height}: need {needed} bytes, got {available}"
            ),
            Self::SizeOverflow { file, message } => write!(f, "{file}: {message}"),
        }
    }
}

impl std::error::Error for PathfindError {}

fn parse_tyy_bytes(bytes: &[u8]) -> Result<PathfindTyy, PathfindError> {
    if bytes.len() < PATHFIND_TYY_HEADER_LEN {
        return Err(PathfindError::TruncatedHeader {
            file: TYY_FILE,
            needed: PATHFIND_TYY_HEADER_LEN,
            available: bytes.len(),
        });
    }
    let a = read_u32_le(bytes, 0);
    let b = read_u32_le(bytes, 4);
    let c = read_u32_le(bytes, 8);
    let w_minus_1 = read_u32_le(bytes, 12);
    let h_minus_1 = read_u32_le(bytes, 16);
    let width = w_minus_1
        .checked_add(1)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("grid width word {w_minus_1} overflows u32"),
        })?;
    let height = h_minus_1
        .checked_add(1)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("grid height word {h_minus_1} overflows u32"),
        })?;
    if width == 0 || height == 0 {
        return Err(PathfindError::InvalidHeader {
            file: TYY_FILE,
            message: format!("invalid grid dimensions {width}x{height}"),
        });
    }
    let cell_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("grid dimensions overflow: {width}x{height}"),
        })?;
    let grid_bytes = cell_count
        .checked_mul(4)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("grid byte size overflow for {width}x{height}"),
        })?;
    let needed = PATHFIND_TYY_HEADER_LEN
        .checked_add(grid_bytes)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("file size overflow for {width}x{height} grid"),
        })?;
    if bytes.len() < needed {
        return Err(PathfindError::TruncatedGrid {
            file: TYY_FILE,
            width,
            height,
            needed,
            available: bytes.len(),
        });
    }
    let grid_start = bytes.len() - grid_bytes;
    let middle = bytes[PATHFIND_TYY_HEADER_LEN..grid_start].to_vec();
    let mut grid = Vec::with_capacity(cell_count);
    for chunk in bytes[grid_start..].chunks_exact(4) {
        grid.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(PathfindTyy {
        header: PathfindTyyHeader {
            a,
            b,
            c,
            width,
            height,
        },
        middle,
        grid,
    })
}

fn parse_tyz_bytes(bytes: &[u8]) -> Result<PathfindTyz, PathfindError> {
    if bytes.len() < PATHFIND_TYZ_HEADER_LEN {
        return Err(PathfindError::TruncatedHeader {
            file: TYZ_FILE,
            needed: PATHFIND_TYZ_HEADER_LEN,
            available: bytes.len(),
        });
    }
    Ok(PathfindTyz {
        first: read_u32_le(bytes, 0),
        second: read_u32_le(bytes, 4),
        data: bytes[PATHFIND_TYZ_HEADER_LEN..].to_vec(),
    })
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}
