//! Byte cursor and fixed-width field helpers shared by the save readers.

use super::error::SaveError;

/// A bounds-checked little-endian cursor over a save byte buffer.
pub(crate) struct Cursor<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
    pub(crate) file: &'static str,
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(bytes: &'a [u8], file: &'static str) -> Self {
        Self {
            bytes,
            pos: 0,
            file,
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    pub(crate) fn take(&mut self, len: usize, what: &str) -> Result<&'a [u8], SaveError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| SaveError::Corrupt {
                file: self.file,
                offset: self.pos,
                message: format!("size overflow reading {what}"),
            })?;
        if end > self.bytes.len() {
            return Err(SaveError::Truncated {
                file: self.file,
                offset: self.pos,
                needed: len,
                available: self.remaining(),
            });
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub(crate) fn expect(&mut self, marker: &[u8], what: &str) -> Result<(), SaveError> {
        let end = self
            .pos
            .checked_add(marker.len())
            .ok_or_else(|| SaveError::Corrupt {
                file: self.file,
                offset: self.pos,
                message: format!("size overflow reading {what}"),
            })?;
        if end > self.bytes.len() {
            return Err(SaveError::Truncated {
                file: self.file,
                offset: self.pos,
                needed: marker.len(),
                available: self.remaining(),
            });
        }
        let found = &self.bytes[self.pos..end];
        if found != marker {
            return Err(SaveError::BadMarker {
                file: self.file,
                offset: self.pos,
                expected: String::from_utf8_lossy(marker).into_owned(),
                found: preview_bytes(found),
            });
        }
        self.pos = end;
        Ok(())
    }

    pub(crate) fn peek_starts_with(&self, marker: &[u8]) -> bool {
        self.bytes
            .get(self.pos..)
            .is_some_and(|rest| rest.starts_with(marker))
    }

    pub(crate) fn u8(&mut self, what: &str) -> Result<u8, SaveError> {
        let bytes = self.take(1, what)?;
        Ok(bytes[0])
    }

    pub(crate) fn u16(&mut self, what: &str) -> Result<u16, SaveError> {
        let bytes = self.take(2, what)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub(crate) fn i16(&mut self, what: &str) -> Result<i16, SaveError> {
        Ok(self.u16(what)? as i16)
    }

    pub(crate) fn u32(&mut self, what: &str) -> Result<u32, SaveError> {
        let bytes = self.take(4, what)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub(crate) fn i32(&mut self, what: &str) -> Result<i32, SaveError> {
        Ok(self.u32(what)? as i32)
    }

    pub(crate) fn f64(&mut self, what: &str) -> Result<f64, SaveError> {
        let bytes = self.take(8, what)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(f64::from_le_bytes(array))
    }

    pub(crate) fn array<const N: usize>(&mut self, what: &str) -> Result<[u8; N], SaveError> {
        let bytes = self.take(N, what)?;
        let mut out = [0u8; N];
        out.copy_from_slice(bytes);
        Ok(out)
    }

    /// Read `count` elements of a fixed byte size after checking that the
    /// remaining bytes can hold them.
    pub(crate) fn check_records(
        &self,
        count: u32,
        size: usize,
        what: &str,
    ) -> Result<usize, SaveError> {
        let count = count as usize;
        let total = count.checked_mul(size).ok_or_else(|| SaveError::Corrupt {
            file: self.file,
            offset: self.pos,
            message: format!("{what} count {count} overflows size {size}"),
        })?;
        if total > self.remaining() {
            return Err(SaveError::Truncated {
                file: self.file,
                offset: self.pos,
                needed: total,
                available: self.remaining(),
            });
        }
        Ok(count)
    }

    pub(crate) fn slice_from(&self, start: usize) -> Result<&'a [u8], SaveError> {
        self.bytes
            .get(start..self.pos)
            .ok_or_else(|| SaveError::Corrupt {
                file: self.file,
                offset: start,
                message: "invalid section slice".to_owned(),
            })
    }
}

pub(crate) fn preview_bytes(bytes: &[u8]) -> String {
    let limit = bytes.len().min(24);
    let mut out = String::from("[");
    for (index, byte) in bytes[..limit].iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{byte:02X}"));
    }
    if bytes.len() > limit {
        out.push_str(" ...");
    }
    out.push(']');
    out
}

pub(crate) fn corrupt(file: &'static str, offset: usize, message: impl Into<String>) -> SaveError {
    SaveError::Corrupt {
        file,
        offset,
        message: message.into(),
    }
}

pub(crate) fn validate_finite(
    value: f32,
    file: &'static str,
    offset: usize,
    what: &str,
) -> Result<(), SaveError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(corrupt(file, offset, format!("non-finite float in {what}")))
    }
}

pub(crate) fn validate_finite_f64(
    value: f64,
    file: &'static str,
    offset: usize,
    what: &str,
) -> Result<(), SaveError> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(corrupt(file, offset, format!("non-finite float in {what}")))
    }
}

/// Decode a fixed-size NUL-terminated byte buffer. Bytes after the first NUL
/// are ignored for the string value and preserved separately when needed.
pub(crate) fn decode_fixed_cstr(
    buf: &[u8],
    file: &'static str,
    offset: usize,
    field: &str,
) -> Result<String, SaveError> {
    let Some(nul) = buf.iter().position(|&b| b == 0) else {
        return Err(corrupt(
            file,
            offset,
            format!("missing NUL terminator in {field}"),
        ));
    };
    Ok(String::from_utf8_lossy(&buf[..nul]).into_owned())
}

/// Best-effort decode used only to detect whether a public string field was
/// edited relative to its preserved raw buffer.
pub(crate) fn decode_fixed_lossy(buf: &[u8]) -> String {
    match buf.iter().position(|&b| b == 0) {
        Some(nul) => String::from_utf8_lossy(&buf[..nul]).into_owned(),
        None => String::from_utf8_lossy(buf).into_owned(),
    }
}

/// Build a NUL-terminated fixed buffer from a string, truncating to `N - 1`
/// bytes on a UTF-8 character boundary.
pub(crate) fn make_fixed<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0u8; N];
    if N == 0 {
        return out;
    }
    let max = N - 1;
    let bytes = text.as_bytes();
    let mut take = bytes.len().min(max);
    while take > 0 && !text.is_char_boundary(take) {
        take -= 1;
    }
    out[..take].copy_from_slice(&bytes[..take]);
    out[take] = 0;
    out
}

/// Keep the preserved raw buffer byte-for-byte when the decoded string has not
/// changed; otherwise rebuild the NUL-terminated buffer from the new string.
pub(crate) fn sync_fixed<const N: usize>(
    name: &str,
    raw: &[u8; N],
    file: &'static str,
    field: &str,
) -> Result<[u8; N], SaveError> {
    if raw.contains(&0) && decode_fixed_lossy(raw) == name {
        return Ok(*raw);
    }
    let bytes = name.as_bytes();
    if bytes.len() >= N {
        return Err(corrupt(
            file,
            0,
            format!("{field} is too long for a {N}-byte buffer"),
        ));
    }
    let mut out = [0u8; N];
    out[..bytes.len()].copy_from_slice(bytes);
    out[bytes.len()] = 0;
    Ok(out)
}

pub(crate) fn write_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_i16(out: &mut Vec<u8>, value: i16) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn write_f64(out: &mut Vec<u8>, value: f64) {
    out.extend_from_slice(&value.to_le_bytes());
}
