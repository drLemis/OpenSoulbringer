//! Complete loaders for the original AI navigation cache files.
//!
//! `pathfind.tyy` and `pathfind.tyz` are read by `data\ai.dll`
//! (`ghidra/notes/ai-combat.md` section 2.5.3, `ghidra/notes/gameplay-gaps.md`
//! section 2.5.3, and `docs/notes/map-format.md`).
//!
//! Confirmed `pathfind.tyy` layout (total size
//! `20 + 4*a + 10*b + 48*c + 8*W*H`):
//!
//! ```text
//! u32 a, b, c, W, H        // 20-byte header; W/H are level dimensions - 1
//! byte[b][10]              // 10-byte edge/cell metadata records
//! byte[c][0x30]            // 48-byte graph/cell records
//! u32[a]                   // marker/portal array
//! u32 field0[W * H]        // first per-cell pass
//! u32 field1[W * H]        // second per-cell pass (cell stride 0x14)
//! ```
//!
//! Confirmed `pathfind.tyz` layout (total size `6*E + 8*N`):
//!
//! ```text
//! u32 N                    // nav+0x74 node count
//! u32 E                    // nav+0x7c edge count
//! u16 neighbors[E]         // nav+0x68
//! u32 weights[E]           // nav+0x70
//! u16 table[4*N - 4]       // nav+0x6c
//! ```
//!
//! Both parsers validate the exact complete length and return explicit errors
//! for truncated input, size overflow, invalid headers, or trailing bytes.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// Length of the fixed `pathfind.tyy` header in bytes.
pub const PATHFIND_TYY_HEADER_LEN: usize = 20;
/// Length of the fixed `pathfind.tyz` header in bytes.
pub const PATHFIND_TYZ_HEADER_LEN: usize = 8;
/// Length of one `pathfind.tyy` `b` record in bytes.
pub const PATHFIND_TYY_RECORD_B_LEN: usize = 10;
/// Length of one `pathfind.tyy` `c` record in bytes.
pub const PATHFIND_TYY_RECORD_C_LEN: usize = 48;
const TYY_FILE: &str = "pathfind.tyy";
const TYZ_FILE: &str = "pathfind.tyz";

/// Parsed fixed `pathfind.tyy` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathfindTyyHeader {
    /// First header word `a`: marker array count and maximum grid sentinel.
    pub a: u32,
    /// Second header word `b`: number of 10-byte records.
    pub b: u32,
    /// Third header word `c`: number of 48-byte records.
    pub c: u32,
    /// Header word `W` (level width minus 1); grid sections have `W * H`
    /// entries.
    pub width: u32,
    /// Header word `H` (level height minus 1).
    pub height: u32,
}

/// Decoded view of one `pathfind.tyy` `b` record (10 bytes).
///
/// Layout confirmed from `FUN_10036180` (`0x10036180`): byte `0` is the cached
/// orientation flag/type (`bit 0` = orientation already computed), byte `1` is
/// the orientation code (`0..15`), and bytes `2..10` are four little-endian
/// `u16` endpoint coordinates (`x1, y1, x2, y2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathfindTyyBRecord {
    pub raw: [u8; PATHFIND_TYY_RECORD_B_LEN],
    pub cache_valid: bool,
    pub orientation: u8,
    pub x1: u16,
    pub y1: u16,
    pub x2: u16,
    pub y2: u16,
}

impl PathfindTyyBRecord {
    pub fn decode(raw: [u8; PATHFIND_TYY_RECORD_B_LEN]) -> Self {
        Self {
            cache_valid: raw[0] & 1 != 0,
            orientation: raw[1],
            x1: u16::from_le_bytes([raw[2], raw[3]]),
            y1: u16::from_le_bytes([raw[4], raw[5]]),
            x2: u16::from_le_bytes([raw[6], raw[7]]),
            y2: u16::from_le_bytes([raw[8], raw[9]]),
            raw,
        }
    }
}

/// Decoded view of one `pathfind.tyy` `c` record source fields.
///
/// `FUN_100363f0` reads the low byte at `+0x18` (`0x10` = bounded/active,
/// low nibble = direction `0..7`), and `FUN_10036480`/`FUN_100365b0` read the
/// `u16` words at `+0x1a` and `+0x1c`. Bytes `+0x00..+0x14` are overwritten
/// by the runtime decode cache (`FUN_100333e0` stamps `[+0x00] = 0x43`) and
/// are preserved raw here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathfindTyyCRecord {
    pub raw: [u8; PATHFIND_TYY_RECORD_C_LEN],
    pub flags_0x18: u16,
    pub field_0x1a: u16,
    pub field_0x1c: u16,
}

impl PathfindTyyCRecord {
    pub fn decode(raw: [u8; PATHFIND_TYY_RECORD_C_LEN]) -> Self {
        Self {
            flags_0x18: u16::from_le_bytes([raw[0x18], raw[0x19]]),
            field_0x1a: u16::from_le_bytes([raw[0x1a], raw[0x1b]]),
            field_0x1c: u16::from_le_bytes([raw[0x1c], raw[0x1d]]),
            raw,
        }
    }

    /// Direction nibble (`flags_0x18 & 0x0f`).
    pub fn direction(&self) -> u8 {
        (self.flags_0x18 as u8) & 0x0f
    }

    /// True when bit `0x10` of `+0x18` is set (`100363f0` bounded flag).
    pub fn bounded(&self) -> bool {
        (self.flags_0x18 as u8) & 0x10 != 0
    }
}

/// Parsed complete `pathfind.tyy` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathfindTyy {
    /// Fixed header.
    pub header: PathfindTyyHeader,
    /// `b` raw 10-byte records.
    pub records_b: Vec<[u8; PATHFIND_TYY_RECORD_B_LEN]>,
    /// `c` raw 48-byte records.
    pub records_c: Vec<[u8; PATHFIND_TYY_RECORD_C_LEN]>,
    /// `a`-entry marker/portal `u32` array.
    pub markers: Vec<u32>,
    /// First per-cell `u32` grid (`W * H` entries).
    pub grid0: Vec<u32>,
    /// Second per-cell `u32` grid (`W * H` entries); this is the per-cell
    /// value exposed by [`PathfindTyy::grid_value`] and matches the previous
    /// parser's trailing grid.
    pub grid1: Vec<u32>,
}

impl PathfindTyy {
    /// Decode every 10-byte `b` record.
    pub fn decoded_b_records(&self) -> Vec<PathfindTyyBRecord> {
        self.records_b
            .iter()
            .copied()
            .map(PathfindTyyBRecord::decode)
            .collect()
    }

    /// Decode one 10-byte `b` record.
    pub fn b_record(&self, index: usize) -> Option<PathfindTyyBRecord> {
        self.records_b
            .get(index)
            .copied()
            .map(PathfindTyyBRecord::decode)
    }

    /// Decode every 48-byte `c` record's verified source fields.
    pub fn decoded_c_records(&self) -> Vec<PathfindTyyCRecord> {
        self.records_c
            .iter()
            .copied()
            .map(PathfindTyyCRecord::decode)
            .collect()
    }

    /// Decode one 48-byte `c` record's verified source fields.
    pub fn c_record(&self, index: usize) -> Option<PathfindTyyCRecord> {
        self.records_c
            .get(index)
            .copied()
            .map(PathfindTyyCRecord::decode)
    }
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

    /// Number of cells per grid section (`header.width * header.height`).
    pub fn cell_count(&self) -> usize {
        self.grid1.len()
    }

    /// Per-cell value at `(x, y)` from the second grid (`grid1`).
    pub fn grid_value(&self, x: u32, y: u32) -> Option<u32> {
        if x >= self.header.width || y >= self.header.height {
            return None;
        }
        let index = y as usize * self.header.width as usize + x as usize;
        self.grid1.get(index).copied()
    }

    /// Per-cell value at `(x, y)` from the first grid (`grid0`).
    pub fn grid0_value(&self, x: u32, y: u32) -> Option<u32> {
        if x >= self.header.width || y >= self.header.height {
            return None;
        }
        let index = y as usize * self.header.width as usize + x as usize;
        self.grid0.get(index).copied()
    }

    /// One row of `grid1` values.
    pub fn grid_row(&self, y: u32) -> Option<&[u32]> {
        if y >= self.header.height {
            return None;
        }
        let width = self.header.width as usize;
        let start = y as usize * width;
        self.grid1.get(start..start + width)
    }

    /// One row of `grid0` values.
    pub fn grid0_row(&self, y: u32) -> Option<&[u32]> {
        if y >= self.header.height {
            return None;
        }
        let width = self.header.width as usize;
        let start = y as usize * width;
        self.grid0.get(start..start + width)
    }

    /// Total original file size reconstructed from the parsed sections.
    pub fn total_len(&self) -> usize {
        PATHFIND_TYY_HEADER_LEN
            + self.records_b.len() * PATHFIND_TYY_RECORD_B_LEN
            + self.records_c.len() * PATHFIND_TYY_RECORD_C_LEN
            + self.markers.len() * 4
            + self.grid0.len() * 4
            + self.grid1.len() * 4
    }
}

/// Parsed complete `pathfind.tyz` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathfindTyz {
    /// Node count `N` (`nav+0x74`); also the first header word.
    pub first: u32,
    /// Edge count `E` (`nav+0x7c`); also the second header word.
    pub second: u32,
    /// `E` neighbor node indices (`u16`).
    pub neighbors: Vec<u16>,
    /// `E` edge weights (`u32`).
    pub weights: Vec<u32>,
    /// `4*N - 4` entry `u16` section table.
    pub table: Vec<u16>,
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

    /// Node count `N`.
    pub fn node_count(&self) -> u32 {
        self.first
    }

    /// Edge count `E`.
    pub fn edge_count(&self) -> u32 {
        self.second
    }

    /// Neighbor node index and weight for edge `index`.
    pub fn edge(&self, index: usize) -> Option<(u16, u32)> {
        Some((*self.neighbors.get(index)?, *self.weights.get(index)?))
    }

    /// All edges in file order as `(neighbor_node, weight)` pairs.
    pub fn edges(&self) -> Vec<(u16, u32)> {
        self.neighbors
            .iter()
            .copied()
            .zip(self.weights.iter().copied())
            .collect()
    }

    /// Raw `4 * N - 4` section-boundary table entry.
    pub fn table_entry(&self, index: usize) -> Option<u16> {
        self.table.get(index).copied()
    }

    /// Total file size reconstructed from the parsed sections.
    pub fn total_len(&self) -> usize {
        PATHFIND_TYZ_HEADER_LEN
            + self.neighbors.len() * 2
            + self.weights.len() * 4
            + self.table.len() * 2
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
    /// A non-grid section is shorter than its declared records.
    TruncatedSection {
        file: &'static str,
        section: &'static str,
        needed: usize,
        available: usize,
    },
    /// File is shorter than the header plus the complete grid sections.
    TruncatedGrid {
        file: &'static str,
        width: u32,
        height: u32,
        needed: usize,
        available: usize,
    },
    /// File has trailing bytes beyond the declared sections.
    UnexpectedLength {
        file: &'static str,
        expected: usize,
        actual: usize,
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
            Self::TruncatedSection {
                file,
                section,
                needed,
                available,
            } => write!(
                f,
                "{file}: truncated {section}: need {needed} bytes, got {available}"
            ),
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
            Self::UnexpectedLength {
                file,
                expected,
                actual,
            } => write!(
                f,
                "{file}: unexpected trailing data: expected {expected} bytes, got {actual}"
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
    let width = read_u32_le(bytes, 12);
    let height = read_u32_le(bytes, 16);
    if width == 0 || height == 0 {
        return Err(PathfindError::InvalidHeader {
            file: TYY_FILE,
            message: format!("grid dimensions must be nonzero, got {width}x{height}"),
        });
    }
    let a_len = usize::try_from(a).map_err(|_| PathfindError::SizeOverflow {
        file: TYY_FILE,
        message: format!("marker count {a} overflows usize"),
    })?;
    let b_len = usize::try_from(b).map_err(|_| PathfindError::SizeOverflow {
        file: TYY_FILE,
        message: format!("b record count {b} overflows usize"),
    })?;
    let c_len = usize::try_from(c).map_err(|_| PathfindError::SizeOverflow {
        file: TYY_FILE,
        message: format!("c record count {c} overflows usize"),
    })?;
    let records_b_bytes = b_len
        .checked_mul(PATHFIND_TYY_RECORD_B_LEN)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("b record size overflows for count {b}"),
        })?;
    let records_c_bytes = c_len
        .checked_mul(PATHFIND_TYY_RECORD_C_LEN)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("c record size overflows for count {c}"),
        })?;
    let marker_bytes = a_len
        .checked_mul(4)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: format!("marker array size overflows for count {a}"),
        })?;
    let width_usize = usize::try_from(width).map_err(|_| PathfindError::SizeOverflow {
        file: TYY_FILE,
        message: format!("grid width {width} overflows usize"),
    })?;
    let height_usize = usize::try_from(height).map_err(|_| PathfindError::SizeOverflow {
        file: TYY_FILE,
        message: format!("grid height {height} overflows usize"),
    })?;
    let cell_count =
        width_usize
            .checked_mul(height_usize)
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
    let off_b = PATHFIND_TYY_HEADER_LEN;
    let off_c = off_b
        .checked_add(records_b_bytes)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYY_FILE,
            message: "offset overflow after b records".to_owned(),
        })?;
    let off_markers =
        off_c
            .checked_add(records_c_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYY_FILE,
                message: "offset overflow after c records".to_owned(),
            })?;
    let off_grid0 =
        off_markers
            .checked_add(marker_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYY_FILE,
                message: "offset overflow after marker array".to_owned(),
            })?;
    let off_grid1 =
        off_grid0
            .checked_add(grid_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYY_FILE,
                message: "offset overflow after first grid".to_owned(),
            })?;
    let expected =
        off_grid1
            .checked_add(grid_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYY_FILE,
                message: "total file size overflow".to_owned(),
            })?;

    if bytes.len() < expected {
        if bytes.len() < off_c {
            return Err(PathfindError::TruncatedSection {
                file: TYY_FILE,
                section: "b records",
                needed: expected,
                available: bytes.len(),
            });
        }
        if bytes.len() < off_markers {
            return Err(PathfindError::TruncatedSection {
                file: TYY_FILE,
                section: "c records",
                needed: expected,
                available: bytes.len(),
            });
        }
        if bytes.len() < off_grid0 {
            return Err(PathfindError::TruncatedSection {
                file: TYY_FILE,
                section: "marker array",
                needed: expected,
                available: bytes.len(),
            });
        }
        return Err(PathfindError::TruncatedGrid {
            file: TYY_FILE,
            width,
            height,
            needed: expected,
            available: bytes.len(),
        });
    }
    if bytes.len() > expected {
        return Err(PathfindError::UnexpectedLength {
            file: TYY_FILE,
            expected,
            actual: bytes.len(),
        });
    }

    let records_b = bytes[off_b..off_c]
        .chunks_exact(PATHFIND_TYY_RECORD_B_LEN)
        .map(|chunk| {
            let mut record = [0u8; PATHFIND_TYY_RECORD_B_LEN];
            record.copy_from_slice(chunk);
            record
        })
        .collect();
    let records_c = bytes[off_c..off_markers]
        .chunks_exact(PATHFIND_TYY_RECORD_C_LEN)
        .map(|chunk| {
            let mut record = [0u8; PATHFIND_TYY_RECORD_C_LEN];
            record.copy_from_slice(chunk);
            record
        })
        .collect();
    let markers = read_u32_vec(&bytes[off_markers..off_grid0]);
    let grid0 = read_u32_vec(&bytes[off_grid0..off_grid1]);
    let grid1 = read_u32_vec(&bytes[off_grid1..expected]);
    Ok(PathfindTyy {
        header: PathfindTyyHeader {
            a,
            b,
            c,
            width,
            height,
        },
        records_b,
        records_c,
        markers,
        grid0,
        grid1,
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
    let nodes = read_u32_le(bytes, 0);
    let edges = read_u32_le(bytes, 4);
    if nodes == 0 {
        return Err(PathfindError::InvalidHeader {
            file: TYZ_FILE,
            message: "node count N must be positive".to_owned(),
        });
    }
    let nodes_usize = usize::try_from(nodes).map_err(|_| PathfindError::SizeOverflow {
        file: TYZ_FILE,
        message: format!("node count {nodes} overflows usize"),
    })?;
    let edges_usize = usize::try_from(edges).map_err(|_| PathfindError::SizeOverflow {
        file: TYZ_FILE,
        message: format!("edge count {edges} overflows usize"),
    })?;
    let neighbors_bytes =
        edges_usize
            .checked_mul(2)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYZ_FILE,
                message: format!("neighbor table overflow for E={edges}"),
            })?;
    let weights_bytes = edges_usize
        .checked_mul(4)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYZ_FILE,
            message: format!("weight table overflow for E={edges}"),
        })?;
    let table_entries = nodes_usize
        .checked_mul(4)
        .and_then(|value| value.checked_sub(4))
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYZ_FILE,
            message: format!("table entry count overflow for N={nodes}"),
        })?;
    let table_bytes = table_entries
        .checked_mul(2)
        .ok_or_else(|| PathfindError::SizeOverflow {
            file: TYZ_FILE,
            message: format!("table byte size overflow for N={nodes}"),
        })?;
    let off_neighbors = PATHFIND_TYZ_HEADER_LEN;
    let off_weights =
        off_neighbors
            .checked_add(neighbors_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYZ_FILE,
                message: "offset overflow after neighbor table".to_owned(),
            })?;
    let off_table =
        off_weights
            .checked_add(weights_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYZ_FILE,
                message: "offset overflow after weight table".to_owned(),
            })?;
    let expected =
        off_table
            .checked_add(table_bytes)
            .ok_or_else(|| PathfindError::SizeOverflow {
                file: TYZ_FILE,
                message: "total file size overflow".to_owned(),
            })?;
    if bytes.len() < expected {
        return Err(PathfindError::TruncatedSection {
            file: TYZ_FILE,
            section: "navigation tables",
            needed: expected,
            available: bytes.len(),
        });
    }
    if bytes.len() > expected {
        return Err(PathfindError::UnexpectedLength {
            file: TYZ_FILE,
            expected,
            actual: bytes.len(),
        });
    }
    let neighbors = bytes[off_neighbors..off_weights]
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();
    let weights = read_u32_vec(&bytes[off_weights..off_table]);
    let table = bytes[off_table..expected]
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();
    Ok(PathfindTyz {
        first: nodes,
        second: edges,
        neighbors,
        weights,
        table,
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

fn read_u32_vec(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect()
}
