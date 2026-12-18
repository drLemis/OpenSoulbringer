//! `.map` cell records and `.map` file parsing.
//!
//! The `.map` file is a row-major grid of 56-byte records with linear index
//! `y * width + x`. See `docs/notes/map-format.md` for the field evidence.

use std::path::Path;

use super::error::WorldError;

/// Bytes per `.map` cell record.
pub const CELL_RECORD_BYTES: usize = 56;
/// Fixed-point scale where `0x400000` is 1.0.
pub const FIXED_POINT_ONE: f32 = 4_194_304.0;
/// `cell_flags` bit (`0x08`) that hides the cell's rendered terrain and
/// `.spt` geometry. Height, walkability, and collision still use the cell.
pub const HIDDEN_CELL_FLAG: i32 = 0x08;

/// One 56-byte map cell record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapCell {
    /// Corner U coordinates in 24-bit-ish fixed point (`0x400000` = 1.0).
    pub us: [u32; 4],
    /// Corner V coordinates in the same fixed-point encoding.
    pub vs: [u32; 4],
    /// Texture page id at offset `0x20`.
    pub tpage: u8,
    /// Legacy/reserved bytes at `0x21..0x23`.
    pub reserved: [u8; 3],
    /// Cell corner height in world units at offset `0x24`.
    pub height: i32,
    /// Lighting/render byte at offset `0x28`.
    pub lighting: u8,
    /// Flags at offset `0x29`. Bit `0x02` selects the alternate diagonal.
    pub flags: u8,
    /// Nonzero when `.spt` record `spt_id` controls height/geometry.
    pub has_spt: u8,
    /// Padding byte at `0x2B`.
    pub padding: u8,
    /// `.spt` record index at `0x2C` when `has_spt != 0`.
    pub spt_id: u16,
    /// Unknown `u16` at `0x2E`.
    pub unknown_u16: u16,
    /// Head object index into `<code>.dat`, or `-1` when empty.
    pub object_head: i32,
    /// Cell flags at `0x34`.
    pub cell_flags: i32,
}

impl MapCell {
    /// Decode one 56-byte record.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != CELL_RECORD_BYTES {
            return Err(format!(
                "cell record is {} bytes, expected {CELL_RECORD_BYTES}",
                bytes.len()
            ));
        }
        let u32_at = |offset: usize| {
            u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        let i32_at = |offset: usize| {
            i32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ])
        };
        let u16_at = |offset: usize| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        Ok(Self {
            us: [u32_at(0x00), u32_at(0x04), u32_at(0x08), u32_at(0x0C)],
            vs: [u32_at(0x10), u32_at(0x14), u32_at(0x18), u32_at(0x1C)],
            tpage: bytes[0x20],
            reserved: [bytes[0x21], bytes[0x22], bytes[0x23]],
            height: i32_at(0x24),
            lighting: bytes[0x28],
            flags: bytes[0x29],
            has_spt: bytes[0x2A],
            padding: bytes[0x2B],
            spt_id: u16_at(0x2C),
            unknown_u16: u16_at(0x2E),
            object_head: i32_at(0x30),
            cell_flags: i32_at(0x34),
        })
    }

    /// True when this cell uses an `.spt` special record.
    pub fn has_spt(&self) -> bool {
        self.has_spt != 0
    }

    /// True when the alternate quad diagonal is selected.
    pub fn alternate_diagonal(&self) -> bool {
        self.flags & 0x02 != 0
    }

    /// True when `cell_flags` bit `0x08` hides this cell from terrain
    /// rendering while keeping its height and collision data.
    pub fn is_hidden(&self) -> bool {
        self.cell_flags & HIDDEN_CELL_FLAG != 0
    }
}

/// Parse a full `.map` file into cells. The file length must equal
/// `width * height * 56` bytes.
pub fn parse_map_cells(
    path: &Path,
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Result<Vec<MapCell>, WorldError> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|cells| cells.checked_mul(CELL_RECORD_BYTES))
        .ok_or_else(|| WorldError::invalid_map(path, "cell byte count overflow"))?;
    if bytes.len() != expected {
        return Err(WorldError::invalid_map(
            path,
            format!(
                "map file is {} bytes, expected {expected} for {width}x{height} cells of {CELL_RECORD_BYTES} bytes",
                bytes.len()
            ),
        ));
    }
    let mut cells = Vec::with_capacity((width as usize) * (height as usize));
    for (index, chunk) in bytes.chunks_exact(CELL_RECORD_BYTES).enumerate() {
        cells.push(MapCell::parse(chunk).map_err(|message| {
            WorldError::invalid_map(path, format!("cell {index}: {message}"))
        })?);
    }
    Ok(cells)
}
