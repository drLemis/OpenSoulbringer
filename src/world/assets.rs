//! Parsers for the per-level binary support files: `.rom`, `hcoll.dat`,
//! `invis.dat`, `areas.dat`, `.spg`, and `.spt`.

use std::path::Path;

use super::error::WorldError;

/// One per-cell render override from optional `invis.dat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvisOverride {
    /// True when byte 0 is nonzero.
    pub active: bool,
    /// Override tile shape type (renderer clamps to `0..=9`).
    pub shape: u8,
    /// Override bound A.
    pub bound_a: u8,
    /// Override bound B.
    pub bound_b: u8,
}

/// Axis-aligned trigger rectangle in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaRect {
    pub x1: u16,
    pub y1: u16,
    pub x2: u16,
    pub y2: u16,
}

impl AreaRect {
    /// Inclusive rectangle containment in world units, matching the EXE
    /// `minX <= x <= maxX && minY <= y <= maxY` check (`0x00688f40`).
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let x1 = self.x1 as i32;
        let y1 = self.y1 as i32;
        let x2 = self.x2 as i32;
        let y2 = self.y2 as i32;
        x >= x1 && x <= x2 && y >= y1 && y <= y2
    }
}

/// Named trigger area from `areas.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    pub name: String,
    pub rectangles: Vec<AreaRect>,
}

/// One 36-byte `.spg` static polygon UV record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpgRecord {
    pub us: [u32; 4],
    pub vs: [u32; 4],
    pub tpage: u32,
}

/// One 40-byte `.spt` special tile record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SptRecord {
    pub refs: [u16; 8],
    pub corner_dy: [i16; 4],
    pub extra_heights: [u16; 2],
    pub reserved: u32,
    pub secondary_height: u16,
    pub shape_type: u8,
    pub reserved2: u8,
    pub bound_a: u16,
    pub bound_b: u16,
}

/// Parse `.rom` room bytes. The file must contain at least `width * height`
/// bytes; bytes after that region are ignored.
pub fn parse_rom(
    path: &Path,
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Result<Vec<u8>, WorldError> {
    let needed = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| WorldError::invalid_map(path, "room grid size overflow"))?;
    if bytes.len() < needed {
        return Err(WorldError::invalid_map(
            path,
            format!(
                ".rom file is {} bytes, expected at least {needed} for {width}x{height} cells",
                bytes.len()
            ),
        ));
    }
    Ok(bytes[..needed].to_vec())
}

/// Parse `hcoll.dat` hard collision bytes. The file must contain at least
/// `width * height` bytes; values should be `0` or `1`.
pub fn parse_hcoll(
    path: &Path,
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Result<Vec<u8>, WorldError> {
    let needed = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| WorldError::invalid_map(path, "collision grid size overflow"))?;
    if bytes.len() < needed {
        return Err(WorldError::invalid_map(
            path,
            format!(
                "hcoll.dat is {} bytes, expected at least {needed} for {width}x{height} cells",
                bytes.len()
            ),
        ));
    }
    let grid = &bytes[..needed];
    if let Some((index, value)) = grid
        .iter()
        .copied()
        .enumerate()
        .find(|(_, value)| *value > 1)
    {
        return Err(WorldError::invalid_map(
            path,
            format!("hcoll cell {index} has invalid value {value}; only 0 and 1 are valid"),
        ));
    }
    Ok(grid.to_vec())
}

/// Parse optional `invis.dat`. The file length must equal
/// `width * height * 4` bytes.
pub fn parse_invis(
    path: &Path,
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Result<Vec<InvisOverride>, WorldError> {
    let needed = (width as usize)
        .checked_mul(height as usize)
        .and_then(|cells| cells.checked_mul(4))
        .ok_or_else(|| WorldError::invalid_map(path, "invis.dat size overflow"))?;
    if bytes.len() != needed {
        return Err(WorldError::invalid_map(
            path,
            format!(
                "invis.dat is {} bytes, expected exactly {needed} for {width}x{height} cells",
                bytes.len()
            ),
        ));
    }
    let mut overrides = Vec::with_capacity(needed / 4);
    for chunk in bytes.chunks_exact(4) {
        let active = chunk[0] != 0;
        overrides.push(InvisOverride {
            active,
            // Bytes 1..3 are uninitialized for inactive cells; zero them.
            shape: if active { chunk[1] } else { 0 },
            bound_a: if active { chunk[2] } else { 0 },
            bound_b: if active { chunk[3] } else { 0 },
        });
    }
    Ok(overrides)
}

/// Record size for `areas.dat`.
pub const AREA_RECORD_BYTES: usize = 296;

/// Parse `areas.dat`. The file length must be a multiple of 296 bytes.
pub fn parse_areas(path: &Path, bytes: &[u8]) -> Result<Vec<Area>, WorldError> {
    if bytes.len() % AREA_RECORD_BYTES != 0 {
        return Err(WorldError::bad_record(
            path,
            format!(
                "areas.dat is {} bytes; expected a multiple of {AREA_RECORD_BYTES}",
                bytes.len()
            ),
        ));
    }
    let mut areas = Vec::with_capacity(bytes.len() / AREA_RECORD_BYTES);
    for (index, record) in bytes.chunks_exact(AREA_RECORD_BYTES).enumerate() {
        let count =
            u32::from_le_bytes([record[0x100], record[0x101], record[0x102], record[0x103]]);
        if count > 32 {
            return Err(WorldError::bad_record(
                path,
                format!("area record {index} has rectangle count {count}; maximum is 32"),
            ));
        }
        let mut rectangles = Vec::with_capacity(count as usize);
        for rect_index in 0..count as usize {
            let offset = rect_index * 8;
            let u16_at = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
            rectangles.push(AreaRect {
                x1: u16_at(offset),
                y1: u16_at(offset + 2),
                x2: u16_at(offset + 4),
                y2: u16_at(offset + 6),
            });
        }
        let name_bytes = &record[0x108..0x128];
        let end = name_bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(name_bytes.len());
        let name = String::from_utf8_lossy(&name_bytes[..end]).into_owned();
        areas.push(Area { name, rectangles });
    }
    Ok(areas)
}

/// Parse `<code>.spg`. The file length must be a multiple of 36 bytes.
pub fn parse_spg(path: &Path, bytes: &[u8]) -> Result<Vec<SpgRecord>, WorldError> {
    if bytes.len() % 36 != 0 {
        return Err(WorldError::bad_record(
            path,
            format!(
                ".spg file is {} bytes; expected a multiple of 36",
                bytes.len()
            ),
        ));
    }
    let mut records = Vec::with_capacity(bytes.len() / 36);
    for record in bytes.chunks_exact(36) {
        let value = |at: usize| -> u32 {
            let o = at * 4;
            u32::from_le_bytes([record[o], record[o + 1], record[o + 2], record[o + 3]])
        };
        records.push(SpgRecord {
            us: [value(0), value(1), value(2), value(3)],
            vs: [value(4), value(5), value(6), value(7)],
            tpage: value(8),
        });
    }
    Ok(records)
}

/// Parse `<code>.spt`. The file length must be a multiple of 40 bytes.
pub fn parse_spt(path: &Path, bytes: &[u8]) -> Result<Vec<SptRecord>, WorldError> {
    if bytes.len() % 40 != 0 {
        return Err(WorldError::bad_record(
            path,
            format!(
                ".spt file is {} bytes; expected a multiple of 40",
                bytes.len()
            ),
        ));
    }
    let mut records = Vec::with_capacity(bytes.len() / 40);
    for record in bytes.chunks_exact(40) {
        let mut refs = [0u16; 8];
        for (i, slot) in refs.iter_mut().enumerate() {
            let o = i * 2;
            *slot = u16::from_le_bytes([record[o], record[o + 1]]);
        }
        let mut corner_dy = [0i16; 4];
        for (i, slot) in corner_dy.iter_mut().enumerate() {
            let o = 0x10 + i * 2;
            *slot = i16::from_le_bytes([record[o], record[o + 1]]);
        }
        let u16_at = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        records.push(SptRecord {
            refs,
            corner_dy,
            extra_heights: [u16_at(0x18), u16_at(0x1A)],
            reserved: u32::from_le_bytes([record[0x1C], record[0x1D], record[0x1E], record[0x1F]]),
            secondary_height: u16_at(0x20),
            shape_type: record[0x22],
            reserved2: record[0x23],
            bound_a: u16_at(0x24),
            bound_b: u16_at(0x26),
        });
    }
    Ok(records)
}
