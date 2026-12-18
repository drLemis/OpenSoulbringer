//! Minimal validation and lossless wrapper for `s_ai.sav`.
//!
//! The AI subsystem body is polymorphic and not decoded. This module keeps the
//! complete file image and validates the fixed format marker, grid dimensions,
//! header end-offset word, and two-word footer.
//!
//! Generated session saves write [`AiSave::minimal`] for `s_ai.sav` and store
//! live AI actors, controller stacks, combat slots, and related session state
//! in the `s_live.json` sidecar (schema 2, see `live_state.rs`). Loaded
//! original saves keep their opaque `s_ai.sav` bytes unchanged.

use std::path::Path;

use super::bytes::{Cursor, corrupt};
use super::error::SaveError;

const FILE: &str = "s_ai.sav";

/// First dword of a valid `s_ai.sav`.
pub const AI_FORMAT_CONSTANT: u32 = 12;
/// Offset of the grid width dword in the header.
pub const AI_GRID_WIDTH_OFFSET: usize = 0xCC0;
/// Offset of the grid height dword in the header.
pub const AI_GRID_HEIGHT_OFFSET: usize = 0xCC4;
/// Offset where the three grids start.
pub const AI_GRID_DATA_OFFSET: usize = 0xCC8;

/// Opaque AI save image with its minimally validated header fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiSave {
    pub raw: Vec<u8>,
    pub format: u32,
    pub field_04: u32,
    pub grid_width: u32,
    pub grid_height: u32,
    /// File offset of the dword that records the header end (and the start of
    /// the body).
    pub header_end: usize,
}

impl AiSave {
    /// Build a minimal valid AI save with a 1 x 1 grid and empty body.
    pub fn minimal() -> Self {
        let header_end = AI_GRID_DATA_OFFSET + 3 * 1 * 1 * 4;
        let footer_offset = header_end + 4;
        let total = footer_offset + 8;
        let mut raw = vec![0u8; total];
        raw[0..4].copy_from_slice(&AI_FORMAT_CONSTANT.to_le_bytes());
        raw[4..8].copy_from_slice(&7u32.to_le_bytes());
        raw[AI_GRID_WIDTH_OFFSET..AI_GRID_WIDTH_OFFSET + 4].copy_from_slice(&1u32.to_le_bytes());
        raw[AI_GRID_HEIGHT_OFFSET..AI_GRID_HEIGHT_OFFSET + 4].copy_from_slice(&1u32.to_le_bytes());
        raw[header_end..header_end + 4].copy_from_slice(&(header_end as u32).to_le_bytes());
        raw[footer_offset..footer_offset + 4]
            .copy_from_slice(&(footer_offset as u32).to_le_bytes());
        // Final four bytes remain zero.
        Self {
            raw,
            format: AI_FORMAT_CONSTANT,
            field_04: 7,
            grid_width: 1,
            grid_height: 1,
            header_end,
        }
    }

    /// Parse and minimally validate an `s_ai.sav` byte buffer.
    pub fn parse(bytes: &[u8]) -> Result<Self, SaveError> {
        parse_ai_save(bytes)
    }

    /// Read and validate an `s_ai.sav` file.
    pub fn read(path: &Path) -> Result<Self, SaveError> {
        read_ai_save(path)
    }

    /// Return the preserved raw bytes after re-validating the image.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        validate_ai_bytes(&self.raw)?;
        Ok(self.raw.clone())
    }

    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        write_ai_save(path, self)
    }

    /// Write `s_ai.sav` with explicit hardening options.
    pub fn write_with_options(
        &self,
        path: &Path,
        options: &super::hardening::WriteOptions,
    ) -> Result<(), SaveError> {
        write_ai_save_with_options(path, self, options)
    }

    /// Write `s_ai.sav` atomically with rolling backups.
    pub fn write_atomic(&self, path: &Path) -> Result<(), SaveError> {
        self.write(path)
    }

    /// Bytes between the header end-offset word and the two footer dwords.
    pub fn body(&self) -> &[u8] {
        let start = self.header_end.saturating_add(4);
        let end = self.raw.len().saturating_sub(8);
        if start <= end && end <= self.raw.len() {
            &self.raw[start..end]
        } else {
            &[]
        }
    }
}

fn read_u32_checked(bytes: &[u8], offset: usize, context: &str) -> Result<u32, SaveError> {
    let Some(slice) = bytes.get(offset..offset + 4) else {
        return Err(SaveError::Truncated {
            file: FILE,
            offset,
            needed: 4,
            available: bytes.len().saturating_sub(offset),
        });
    };
    let _ = context;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn validate_ai_bytes(bytes: &[u8]) -> Result<(u32, u32, u32, u32, usize), SaveError> {
    if bytes.len() < AI_GRID_DATA_OFFSET {
        let mut cur = Cursor::new(bytes, FILE);
        let _ = cur.take(AI_GRID_DATA_OFFSET, "AI header")?;
    }
    let format = read_u32_checked(bytes, 0, "format constant")?;
    if format != AI_FORMAT_CONSTANT {
        return Err(SaveError::UnsupportedVersion {
            file: FILE,
            found: format,
            expected: AI_FORMAT_CONSTANT,
        });
    }
    let field_04 = read_u32_checked(bytes, 4, "header field")?;
    let width = read_u32_checked(bytes, AI_GRID_WIDTH_OFFSET, "grid width")?;
    let height = read_u32_checked(bytes, AI_GRID_HEIGHT_OFFSET, "grid height")?;
    if width == 0 || height == 0 {
        return Err(corrupt(
            FILE,
            AI_GRID_WIDTH_OFFSET,
            format!("invalid AI grid dimensions {width} x {height}"),
        ));
    }
    let cell_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| corrupt(FILE, AI_GRID_WIDTH_OFFSET, "AI grid size overflow"))?;
    let grid_bytes = cell_count
        .checked_mul(3)
        .and_then(|value| value.checked_mul(4))
        .ok_or_else(|| corrupt(FILE, AI_GRID_WIDTH_OFFSET, "AI grid byte size overflow"))?;
    let header_end = AI_GRID_DATA_OFFSET
        .checked_add(grid_bytes)
        .ok_or_else(|| corrupt(FILE, AI_GRID_WIDTH_OFFSET, "AI header end overflow"))?;
    let minimum_len = header_end
        .checked_add(4)
        .and_then(|value| value.checked_add(8))
        .ok_or_else(|| corrupt(FILE, AI_GRID_WIDTH_OFFSET, "AI file size overflow"))?;
    if bytes.len() < minimum_len {
        return Err(SaveError::Truncated {
            file: FILE,
            offset: bytes.len(),
            needed: minimum_len - bytes.len(),
            available: 0,
        });
    }
    let header_offset_word = read_u32_checked(bytes, header_end, "header end offset")?;
    if header_offset_word as usize != header_end {
        return Err(corrupt(
            FILE,
            header_end,
            format!("AI header end offset word is {header_offset_word}, expected {header_end}"),
        ));
    }
    let footer_offset = bytes.len() - 8;
    let footer_word = read_u32_checked(bytes, footer_offset, "footer offset")?;
    if footer_word as usize != footer_offset {
        return Err(corrupt(
            FILE,
            footer_offset,
            format!("AI footer offset word is {footer_word}, expected {footer_offset}"),
        ));
    }
    let footer_zero = read_u32_checked(bytes, footer_offset + 4, "footer terminator")?;
    if footer_zero != 0 {
        return Err(corrupt(
            FILE,
            footer_offset + 4,
            format!("AI footer terminator is {footer_zero}, expected 0"),
        ));
    }
    Ok((format, field_04, width, height, header_end))
}

/// Parse and minimally validate an `s_ai.sav` byte buffer.
pub fn parse_ai_save(bytes: &[u8]) -> Result<AiSave, SaveError> {
    let (format, field_04, grid_width, grid_height, header_end) = validate_ai_bytes(bytes)?;
    Ok(AiSave {
        raw: bytes.to_vec(),
        format,
        field_04,
        grid_width,
        grid_height,
        header_end,
    })
}

/// Read and validate an `s_ai.sav` file.
pub fn read_ai_save(path: &Path) -> Result<AiSave, SaveError> {
    let bytes = super::read_file(path)?;
    parse_ai_save(&bytes)
}

/// Write an `s_ai.sav` file with the default hardening policy.
pub fn write_ai_save(path: &Path, save: &AiSave) -> Result<(), SaveError> {
    write_ai_save_with_options(path, save, &super::hardening::WriteOptions::default())
}

/// Write an `s_ai.sav` file with explicit hardening options.
pub fn write_ai_save_with_options(
    path: &Path,
    save: &AiSave,
    options: &super::hardening::WriteOptions,
) -> Result<(), SaveError> {
    let bytes = save.to_bytes()?;
    super::write_file_with_options(path, &bytes, options)
}
