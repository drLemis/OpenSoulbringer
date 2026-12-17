//! Little-endian byte helpers for raw save records.

use std::fmt;

/// Opaque raw record buffer with concise `Debug` output.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct RawBytes {
    pub(crate) bytes: Vec<u8>,
}

impl RawBytes {
    pub(crate) fn zeroed(size: usize) -> Self {
        Self {
            bytes: vec![0; size],
        }
    }

    pub(crate) fn from_vec(bytes: Vec<u8>, size: usize) -> Option<Self> {
        if bytes.len() == size {
            Some(Self { bytes })
        } else {
            None
        }
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        &self.bytes
    }
}

impl fmt::Debug for RawBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RawBytes({} bytes)", self.bytes.len())
    }
}

pub(crate) fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

pub(crate) fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
    let data = value.to_le_bytes();
    bytes[offset..offset + 2].copy_from_slice(&data);
}

pub(crate) fn write_i16(bytes: &mut [u8], offset: usize, value: i16) {
    let data = value.to_le_bytes();
    bytes[offset..offset + 2].copy_from_slice(&data);
}

pub(crate) fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

pub(crate) fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
    let data = value.to_le_bytes();
    bytes[offset..offset + 4].copy_from_slice(&data);
}

pub(crate) fn write_i32(bytes: &mut [u8], offset: usize, value: i32) {
    let data = value.to_le_bytes();
    bytes[offset..offset + 4].copy_from_slice(&data);
}

pub(crate) fn write_f32(bytes: &mut [u8], offset: usize, value: f32) {
    let data = value.to_le_bytes();
    bytes[offset..offset + 4].copy_from_slice(&data);
}

/// Write a NUL-terminated ASCII string into a fixed-size field.
///
/// Text is truncated to `field.len() - 1` bytes so a NUL terminator remains.
pub(crate) fn write_cstr(field: &mut [u8], text: &str) {
    field.fill(0);
    if field.is_empty() {
        return;
    }
    let max_len = field.len() - 1;
    let bytes = text.as_bytes();
    let count = bytes.len().min(max_len);
    field[..count].copy_from_slice(&bytes[..count]);
}

/// Copy a fixed-size byte block from `source` into `target`.
///
/// # Panics
///
/// Panics if the source block is shorter than the target field. That condition
/// can occur only when internal length invariants are broken.
pub(crate) fn copy_fixed(target: &mut [u8], offset: usize, source: &[u8]) {
    let end = offset + source.len();
    target[offset..end].copy_from_slice(source);
}
