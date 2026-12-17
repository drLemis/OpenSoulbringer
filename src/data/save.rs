//! Read-only `s_main.sav` save reader.
//!
//! Phase 1.4 recovered the structural layout of `s_main.sav` from the retail
//! save under `data\save\save-1\s_main.sav`. The file is an uncompressed,
//! little-endian, marker-delimited dump:
//!
//! - `HEADERSTART` / `HEADEREND`: area name and world-map name buffers.
//! - `LASTTELE_START` / `LASTTELE_END`: last teleport target.
//! - `*RELEASE*`: 256-byte release marker block.
//! - `ISTART` / `IEND`: counted 192-byte object/item slots, an `IMID` marker,
//!   and a 65,536-byte table.
//! - `PSTART` / `PEND`: `PBODY`, counted 532-byte character records, and a
//!   48-byte trailer.
//! - `DSTART` / `DEND`: `DBODY`, counted 224-byte door records.
//! - Smaller `CAM`, `MISC`, `EM`, `L`, `MAC`, `MINE`, `LINTER`, `SHOPS`, and
//!   `AD` sections.
//!
//! Only fields with direct evidence are named as decoded fields. Unconfirmed
//! bytes stay accessible through `SaveFile::raw`, the record `raw` buffers,
//! and `SaveFile::unknown_ranges`.

use std::fs;
use std::path::Path;

use super::{DataError, DataResult, FileSummary};

/// Size of one I-section record.
pub const I_RECORD_SIZE: usize = 192;
/// Size of the trailing `IMID` table.
pub const IMID_TABLE_SIZE: usize = 65_536;
/// Size of one P-section character record.
pub const P_RECORD_SIZE: usize = 532;
/// Size of the P-section trailer after the character records.
pub const P_TRAILER_SIZE: usize = 48;
/// Size of one D-section door record.
pub const D_RECORD_SIZE: usize = 224;
/// Size of one door component inside a D-section record.
pub const DOOR_COMPONENT_SIZE: usize = 36;
/// Size of one shop record.
pub const SHOP_RECORD_SIZE: usize = 4056;
/// Maximum number of item IDs stored in one shop record.
pub const SHOP_ITEM_CAPACITY: usize = 1000;

/// Fixed byte sizes observed for the remaining sections.
pub const CAMERA_BYTES: usize = 80;
pub const MISC_BYTES: usize = 84;
pub const EM_BYTES: usize = 56;
pub const L_BYTES: usize = 236;
pub const MAC_BYTES: usize = 15_204;
pub const MINE_BYTES: usize = 1052;
pub const LINTER_BYTES: usize = 4100;
pub const AD_BYTES: usize = 60;

/// A byte range whose meaning is not decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownRange {
    pub offset: usize,
    pub len: usize,
    pub section: &'static str,
    pub note: &'static str,
}

/// Header strings between `HEADERSTART` and `HEADEREND`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveHeader {
    /// 256-byte NUL-terminated buffer at file offset `0x0B`.
    pub area: String,
    /// 20-byte NUL-terminated buffer at file offset `0x10B`.
    pub world_map: String,
}

/// Last teleport location between `LASTTELE_START` and `LASTTELE_END`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastTeleport {
    /// `u16` length at record offset `+0x05`.
    pub declared_length: u16,
    /// NUL-terminated name at record offset `+0x07`.
    pub name: String,
    /// Raw 16-byte payload.
    pub raw: Vec<u8>,
}

/// One 192-byte I-section slot (`ISTART` .. `IMID`).
///
/// Field semantics are only partly confirmed. Names and tags are decoded
/// strings; the numeric fields keep their observed widths and offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSlot {
    pub index: usize,
    pub id_a: u32,
    pub id_b: u32,
    pub value: u32,
    pub pad_0c: u16,
    pub word_0e: u16,
    pub word_10: u16,
    pub word_12: u16,
    pub field_14: i32,
    pub name: String,
    pub tag: String,
    pub byte_48: u8,
    pub byte_49: u8,
    pub byte_4a: u8,
    pub byte_4b: u8,
    pub raw: Vec<u8>,
}

/// One 532-byte P-section character record.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterRecord {
    pub index: usize,
    /// String at offset `+0x00` in the 24-byte name buffer.
    pub name: String,
    /// Raw 24-byte name buffer. Record 0 contains `P\0name\0...`.
    pub name_bytes: Vec<u8>,
    /// Ten `u16` values at offset `+0x18`.
    pub stats: [u16; 10],
    /// Four `u16` values at offset `+0x2C`.
    pub words_2c: [u16; 4],
    /// `u32` at offset `+0x34`.
    pub field_34: u32,
    /// `u32` at offset `+0x38`.
    pub field_38: u32,
    /// 25 floats at offset `+0x40`.
    pub floats_40: [f32; 25],
    pub field_a4: u32,
    pub field_a8: u32,
    pub field_ac: u32,
    pub field_b0: u32,
    /// Twenty `i32` values at offset `+0x100`; `-1` marks an empty slot.
    pub refs: [i32; 20],
    /// `u32` at offset `+0x1CC` (`10000..=10003` in the sample save).
    pub seq: u32,
    pub raw: Vec<u8>,
}

/// One 36-byte door component inside a D-section record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorComponent {
    pub id: u32,
    /// First three raw `u32` position words at block offset `+0x04`.
    /// Division by 256 gives plausible map coordinates, but that scale is
    /// not confirmed.
    pub pos_a: [u32; 3],
    /// Second three raw `u32` position words at block offset `+0x10`.
    pub pos_b: [u32; 3],
    /// `f32` at block offset `+0x1C`.
    pub angle_a: f32,
    /// `f32` at block offset `+0x20`.
    pub angle_b: f32,
}

/// Door state byte at record offset `+0x91`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorState {
    Open,
    Closed,
    Locked,
}

impl DoorState {
    pub fn from_byte(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Open),
            1 => Some(Self::Closed),
            2 => Some(Self::Locked),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Locked => "locked",
        }
    }
}

/// One 224-byte D-section door record.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorRecord {
    pub index: usize,
    /// Four 36-byte component slots at offsets `0x00`, `0x24`, `0x48`,
    /// `0x6C`. Unused slots are all zero.
    pub components: [DoorComponent; 4],
    /// `u8` at `+0x90`. Values observed: `0, 1, 2, 4`. Equals the number of
    /// populated component slots in 179 of 182 records.
    pub component_slots: u8,
    /// `u8` at `+0x91`, decoded as 0=open, 1=closed, 2=locked.
    pub state: DoorState,
    /// `u16` at `+0x92`, always zero in the sample.
    pub pad_92: u16,
    /// NUL-terminated door id at `+0x94` (32-byte buffer).
    pub name: String,
    /// `f32` at `+0xB4`. `0.03` for 181 doors, `0.003` for `guild_door`;
    /// matches the `doors.s` speed values `300` and `30` scaled by 1/10000.
    pub speed: f32,
    /// `f32` at `+0xB8`; exactly `0.0` when open and `1.0` otherwise.
    pub closed_flag: f32,
    /// `u8` at `+0xBC`, always zero in the sample.
    pub reserved_bc: u8,
    /// NUL-terminated level/map name at `+0xBD` (32-byte buffer).
    pub map: String,
    pub raw: Vec<u8>,
}

/// One 4056-byte shop record.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopRecord {
    pub index: usize,
    /// NUL-terminated shop name at offset `+0x00` (32-byte buffer).
    pub name: String,
    /// `u16` at `+0x20` (`0x7FFF` or `0x00FF` in the sample save).
    pub field_20: u16,
    /// `u16` at `+0x22`.
    pub field_22: u16,
    /// `f32` at `+0x24`, constant `0.6666667` in the sample save.
    pub scalar_24: f32,
    /// `f32` at `+0x28`, constant `1.0` in the sample save.
    pub scalar_28: f32,
    /// First `item_count` entries of the 1000-entry `u32` array at `+0x2C`.
    pub items: Vec<u32>,
    /// `u8` at `+0xFCC`; count of item IDs in the `+0x2C` array.
    pub item_count: u8,
    /// Eleven reserved bytes at `+0xFCD..+0xFD8`, all zero in the sample.
    pub reserved_tail: [u8; 11],
    pub raw: Vec<u8>,
}

/// Parsed `s_main.sav` in owned form.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveFile {
    pub raw: Vec<u8>,
    pub header: SaveHeader,
    pub last_teleport: LastTeleport,
    /// NUL-terminated string at the start of the 256-byte `*RELEASE*` block.
    pub release_marker: String,
    pub items: Vec<ItemSlot>,
    pub imid_table: Vec<u8>,
    pub characters: Vec<CharacterRecord>,
    pub p_trailer: Vec<u8>,
    pub doors: Vec<DoorRecord>,
    /// Four raw float triples at the start of the `CAM` section.
    pub camera_triples: [[f32; 3]; 4],
    pub camera_raw: Vec<u8>,
    pub misc_raw: Vec<u8>,
    pub em_raw: Vec<u8>,
    pub l_raw: Vec<u8>,
    /// UTF-16LE strings observed in the `MAC` section.
    pub mac_strings: Vec<String>,
    pub mac_raw: Vec<u8>,
    pub mine_raw: Vec<u8>,
    pub linter_raw: Vec<u8>,
    pub shops: Vec<ShopRecord>,
    pub ad_raw: Vec<u8>,
    pub unknown_ranges: Vec<UnknownRange>,
}

impl SaveFile {
    /// Borrow a byte range from the original file image.
    pub fn raw_slice(&self, offset: usize, len: usize) -> Option<&[u8]> {
        self.raw.get(offset..offset.checked_add(len)?)
    }

    /// Borrow the bytes of one listed unknown range.
    pub fn unknown_bytes(&self, range: &UnknownRange) -> Option<&[u8]> {
        self.raw_slice(range.offset, range.len)
    }

    /// Count bytes in the `IMID` table that differ from `0xFF`.
    pub fn imid_non_ff_bytes(&self) -> usize {
        self.imid_table.iter().filter(|&&b| b != 0xFF).count()
    }
}

fn err(path: &Path, message: impl Into<String>) -> DataError {
    DataError::new(path, message)
}

fn take<'a>(bytes: &'a [u8], pos: &mut usize, len: usize, what: &str) -> Result<&'a [u8], String> {
    let end = pos
        .checked_add(len)
        .ok_or_else(|| format!("invalid size for {what} at offset 0x{:X}", *pos))?;
    if end > bytes.len() {
        return Err(format!(
            "truncated file: {what} needs {len} byte(s) at offset 0x{:X}, file ends at 0x{:X}",
            *pos,
            bytes.len()
        ));
    }
    let slice = &bytes[*pos..end];
    *pos = end;
    Ok(slice)
}

fn expect(bytes: &[u8], pos: &mut usize, token: &[u8], what: &str) -> Result<(), String> {
    let end = pos.checked_add(token.len());
    match end {
        Some(end) if end <= bytes.len() => {
            let actual = &bytes[*pos..end];
            if actual == token {
                *pos = end;
                Ok(())
            } else {
                Err(format!(
                    "invalid {what} marker at offset 0x{:X}: found {}",
                    *pos,
                    hex_preview(actual)
                ))
            }
        }
        _ => Err(format!(
            "truncated file: expected {what} marker at offset 0x{:X}, file ends at 0x{:X}",
            *pos,
            bytes.len()
        )),
    }
}

fn hex_preview(bytes: &[u8]) -> String {
    let mut out = String::from("[");
    for (i, byte) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{byte:02X}"));
    }
    out.push(']');
    out
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_f64(bytes: &[u8], offset: usize) -> f64 {
    f64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

fn c_string(bytes: &[u8], what: &str) -> Result<String, String> {
    let Some(end) = bytes.iter().position(|&b| b == 0) else {
        return Err(format!(
            "invalid {what}: missing NUL terminator in {}-byte buffer",
            bytes.len()
        ));
    };
    Ok(String::from_utf8_lossy(&bytes[..end]).into_owned())
}

fn fixed_c_string(bytes: &[u8], offset: usize, len: usize, what: &str) -> Result<String, String> {
    c_string(&bytes[offset..offset + len], what)
}

fn validate_finite(value: f32, what: &str) -> Result<(), String> {
    if value.is_finite() {
        Ok(())
    } else {
        Err(format!("invalid {what}: non-finite float"))
    }
}

fn check_count(
    count: usize,
    record_size: usize,
    available: usize,
    what: &str,
) -> Result<usize, String> {
    let total = count
        .checked_mul(record_size)
        .ok_or_else(|| format!("invalid {what} count {count}: size overflow"))?;
    if total > available {
        return Err(format!(
            "truncated file: {what} count {count} needs {total} byte(s), only {available} remain"
        ));
    }
    Ok(total)
}

fn parse_header(bytes: &[u8], pos: &mut usize) -> Result<SaveHeader, String> {
    expect(bytes, pos, b"HEADERSTART", "HEADERSTART")?;
    let area_raw = take(bytes, pos, 256, "header area buffer")?;
    let area = c_string(area_raw, "header area string")?;
    let map_raw = take(bytes, pos, 20, "header world-map buffer")?;
    let world_map = c_string(map_raw, "header world-map string")?;
    expect(bytes, pos, b"HEADEREND", "HEADEREND")?;
    Ok(SaveHeader { area, world_map })
}

fn parse_last_teleport(
    bytes: &[u8],
    pos: &mut usize,
    unknown: &mut Vec<UnknownRange>,
) -> Result<LastTeleport, String> {
    expect(bytes, pos, b"LASTTELE_START", "LASTTELE_START")?;
    let payload_start = *pos;
    let raw = take(bytes, pos, 16, "last-teleport payload")?;
    let declared_length = read_u16(raw, 5);
    let name = fixed_c_string(raw, 7, 9, "last-teleport name")?;
    if raw[0..5].iter().any(|&b| b != 0) {
        return Err(format!(
            "invalid last-teleport prefix at offset 0x{payload_start:X}: expected five zero bytes"
        ));
    }
    unknown.push(UnknownRange {
        offset: payload_start,
        len: 5,
        section: "LASTTELE",
        note: "unconfirmed zero prefix before u16 length",
    });
    expect(bytes, pos, b"LASTTELE_END", "LASTTELE_END")?;
    Ok(LastTeleport {
        declared_length,
        name,
        raw: raw.to_vec(),
    })
}

fn parse_release(
    bytes: &[u8],
    pos: &mut usize,
    unknown: &mut Vec<UnknownRange>,
) -> Result<String, String> {
    // The sample save has one zero byte between LASTTELE_END and the literal
    // "*RELEASE*". Keep any skipped bytes as an unknown range.
    let gap_start = *pos;
    let mut scan = *pos;
    let mut skipped = 0usize;
    while scan < bytes.len() && bytes[scan] == 0 && skipped < 64 {
        scan += 1;
        skipped += 1;
    }
    if scan + b"*RELEASE*".len() > bytes.len() {
        return Err(format!(
            "truncated file: expected *RELEASE* block near offset 0x{gap_start:X}, file ends at 0x{:X}",
            bytes.len()
        ));
    }
    if &bytes[scan..scan + b"*RELEASE*".len()] != b"*RELEASE*" {
        return Err(format!(
            "invalid release block at offset 0x{scan:X}: expected *RELEASE*"
        ));
    }
    if skipped > 0 {
        unknown.push(UnknownRange {
            offset: gap_start,
            len: skipped,
            section: "RELEASE",
            note: "padding/NUL between LASTTELE_END and release buffer",
        });
    }
    *pos = scan;
    let block_start = *pos;
    let block = take(bytes, pos, 256, "release block")?;
    let marker = c_string(block, "release marker string")?;
    if marker != "*RELEASE*" {
        return Err(format!(
            "invalid release marker at offset 0x{block_start:X}: found {marker:?}"
        ));
    }
    let string_len = marker.len() + 1;
    unknown.push(UnknownRange {
        offset: block_start + string_len,
        len: 256 - string_len,
        section: "RELEASE",
        note: "zero padding after *RELEASE* marker string",
    });
    Ok(marker)
}

fn parse_item_slot(index: usize, record: &[u8], offset: usize) -> Result<ItemSlot, String> {
    let name = fixed_c_string(record, 0x18, 32, "I-record name")?;
    let tag = fixed_c_string(record, 0x38, 32, "I-record tag")?;
    Ok(ItemSlot {
        index,
        id_a: read_u32(record, 0x00),
        id_b: read_u32(record, 0x04),
        value: read_u32(record, 0x08),
        pad_0c: read_u16(record, 0x0C),
        word_0e: read_u16(record, 0x0E),
        word_10: read_u16(record, 0x10),
        word_12: read_u16(record, 0x12),
        field_14: read_i32(record, 0x14),
        name,
        tag,
        byte_48: record[0x48],
        byte_49: record[0x49],
        byte_4a: record[0x4A],
        byte_4b: record[0x4B],
        raw: record.to_vec(),
    })
    .map_err(|e: String| format!("{e} (I record {index} at offset 0x{offset:X})"))
}

fn parse_i_section(
    bytes: &[u8],
    pos: &mut usize,
    unknown: &mut Vec<UnknownRange>,
) -> Result<(Vec<ItemSlot>, Vec<u8>), String> {
    expect(bytes, pos, b"ISTART", "ISTART")?;
    let count_raw = take(bytes, pos, 4, "I record count")?;
    let count = read_u32(count_raw, 0) as usize;
    let available = bytes.len().saturating_sub(*pos);
    check_count(count, I_RECORD_SIZE, available, "I record")?;
    let mut items = Vec::with_capacity(count);
    for index in 0..count {
        let offset = *pos;
        let record = take(bytes, pos, I_RECORD_SIZE, "I record")?;
        items.push(parse_item_slot(index, record, offset)?);
        unknown.push(UnknownRange {
            offset: offset + 0x4C,
            len: I_RECORD_SIZE - 0x4C,
            section: "I",
            note: "unconfirmed I-record tail bytes (zero or 0xFF in sample save)",
        });
    }
    expect(bytes, pos, b"IMID", "IMID")?;
    let table_start = *pos;
    let table = take(bytes, pos, IMID_TABLE_SIZE, "IMID table")?;
    unknown.push(UnknownRange {
        offset: table_start,
        len: IMID_TABLE_SIZE,
        section: "IMID",
        note: "65536-byte table, mostly 0xFF; semantics unconfirmed",
    });
    expect(bytes, pos, b"IEND", "IEND")?;
    Ok((items, table.to_vec()))
}

fn parse_character_record(
    index: usize,
    record: &[u8],
    offset: usize,
) -> Result<CharacterRecord, String> {
    let name_bytes = record[0x00..0x18].to_vec();
    let name = c_string(&name_bytes, "P-record name")?;
    let mut stats = [0u16; 10];
    for (i, slot) in stats.iter_mut().enumerate() {
        *slot = read_u16(record, 0x18 + i * 2);
    }
    let mut words_2c = [0u16; 4];
    for (i, slot) in words_2c.iter_mut().enumerate() {
        *slot = read_u16(record, 0x2C + i * 2);
    }
    let mut floats_40 = [0.0f32; 25];
    for (i, slot) in floats_40.iter_mut().enumerate() {
        *slot = read_f32(record, 0x40 + i * 4);
        validate_finite(*slot, "P-record float field")?;
    }
    let mut refs = [0i32; 20];
    for (i, slot) in refs.iter_mut().enumerate() {
        *slot = read_i32(record, 0x100 + i * 4);
    }
    Ok(CharacterRecord {
        index,
        name,
        name_bytes,
        stats,
        words_2c,
        field_34: read_u32(record, 0x34),
        field_38: read_u32(record, 0x38),
        floats_40,
        field_a4: read_u32(record, 0xA4),
        field_a8: read_u32(record, 0xA8),
        field_ac: read_u32(record, 0xAC),
        field_b0: read_u32(record, 0xB0),
        refs,
        seq: read_u32(record, 0x1CC),
        raw: record.to_vec(),
    })
    .map_err(|e: String| format!("{e} (P record {index} at offset 0x{offset:X})"))
}

fn parse_p_section(
    bytes: &[u8],
    pos: &mut usize,
    unknown: &mut Vec<UnknownRange>,
) -> Result<(Vec<CharacterRecord>, Vec<u8>), String> {
    expect(bytes, pos, b"PSTART", "PSTART")?;
    let count_raw = take(bytes, pos, 4, "P record count")?;
    let count = read_u32(count_raw, 0) as usize;
    expect(bytes, pos, b"PBODY", "PBODY")?;
    let available = bytes.len().saturating_sub(*pos);
    check_count(count, P_RECORD_SIZE, available, "P record")?;
    let mut characters = Vec::with_capacity(count);
    for index in 0..count {
        let offset = *pos;
        let record = take(bytes, pos, P_RECORD_SIZE, "P record")?;
        characters.push(parse_character_record(index, record, offset)?);
        unknown.push(UnknownRange {
            offset: offset + 0xB4,
            len: 0x100 - 0xB4,
            section: "P",
            note: "unconfirmed per-character bytes between floats and reference array",
        });
        unknown.push(UnknownRange {
            offset: offset + 0x150,
            len: 0x1CC - 0x150,
            section: "P",
            note: "unconfirmed per-character bytes before sequence field",
        });
        unknown.push(UnknownRange {
            offset: offset + 0x1D0,
            len: P_RECORD_SIZE - 0x1D0,
            section: "P",
            note: "unconfirmed per-character trailing bytes",
        });
    }
    let trailer_start = *pos;
    let trailer = take(bytes, pos, P_TRAILER_SIZE, "P trailer")?;
    if bytes.get(*pos..*pos + 4) != Some(&b"PEND"[..]) {
        return Err(format!(
            "invalid P section: expected PEND marker after {P_TRAILER_SIZE}-byte trailer at offset 0x{:X}",
            *pos
        ));
    }
    expect(bytes, pos, b"PEND", "PEND")?;
    unknown.push(UnknownRange {
        offset: trailer_start,
        len: P_TRAILER_SIZE,
        section: "P",
        note: "48-byte P trailer (10 x 1, 3430, 0 in sample save); semantics unconfirmed",
    });
    Ok((characters, trailer.to_vec()))
}

fn parse_door_component(block: &[u8], base: usize) -> Result<DoorComponent, String> {
    let angle_a = read_f32(block, 0x1C);
    let angle_b = read_f32(block, 0x20);
    validate_finite(angle_a, "door angle_a")?;
    validate_finite(angle_b, "door angle_b")?;
    Ok(DoorComponent {
        id: read_u32(block, 0x00),
        pos_a: [
            read_u32(block, 0x04),
            read_u32(block, 0x08),
            read_u32(block, 0x0C),
        ],
        pos_b: [
            read_u32(block, 0x10),
            read_u32(block, 0x14),
            read_u32(block, 0x18),
        ],
        angle_a,
        angle_b,
    })
    .map_err(|e: String| format!("{e} near door component offset 0x{base:X}"))
}

fn parse_door_record(index: usize, record: &[u8], offset: usize) -> Result<DoorRecord, String> {
    let mut components = [DoorComponent {
        id: 0,
        pos_a: [0; 3],
        pos_b: [0; 3],
        angle_a: 0.0,
        angle_b: 0.0,
    }; 4];
    for (slot, component) in components.iter_mut().enumerate() {
        let block_offset = slot * DOOR_COMPONENT_SIZE;
        *component = parse_door_component(
            &record[block_offset..block_offset + DOOR_COMPONENT_SIZE],
            offset + block_offset,
        )?;
    }
    let component_slots = record[0x90];
    if component_slots > 4 {
        return Err(format!(
            "invalid door record {index} at offset 0x{offset:X}: component slot value {component_slots} exceeds 4"
        ));
    }
    let state = DoorState::from_byte(record[0x91]).ok_or_else(|| {
        format!(
            "invalid door record {index} at offset 0x{offset:X}: unknown door state {}",
            record[0x91]
        )
    })?;
    let name = fixed_c_string(record, 0x94, 32, "door name")?;
    let speed = read_f32(record, 0xB4);
    let closed_flag = read_f32(record, 0xB8);
    validate_finite(speed, "door speed")?;
    validate_finite(closed_flag, "door closed flag")?;
    let map = fixed_c_string(record, 0xBD, 32, "door map")?;
    Ok(DoorRecord {
        index,
        components,
        component_slots,
        state,
        pad_92: read_u16(record, 0x92),
        name,
        speed,
        closed_flag,
        reserved_bc: record[0xBC],
        map,
        raw: record.to_vec(),
    })
}

fn parse_d_section(bytes: &[u8], pos: &mut usize) -> Result<Vec<DoorRecord>, String> {
    expect(bytes, pos, b"DSTART", "DSTART")?;
    let count_raw = take(bytes, pos, 4, "D record count")?;
    let count = read_u32(count_raw, 0) as usize;
    expect(bytes, pos, b"DBODY", "DBODY")?;
    let available = bytes.len().saturating_sub(*pos);
    check_count(count, D_RECORD_SIZE, available, "D record")?;
    let mut doors = Vec::with_capacity(count);
    for index in 0..count {
        let offset = *pos;
        let record = take(bytes, pos, D_RECORD_SIZE, "D record")?;
        doors.push(parse_door_record(index, record, offset)?);
    }
    expect(bytes, pos, b"DEND", "DEND")?;
    Ok(doors)
}

fn parse_fixed_section<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
    start_marker: &[u8],
    end_marker: &[u8],
    len: usize,
    what: &str,
) -> Result<&'a [u8], String> {
    expect(bytes, pos, start_marker, what)?;
    let data = take(bytes, pos, len, what)?;
    expect(bytes, pos, end_marker, what)?;
    Ok(data)
}

fn parse_shop_record(index: usize, record: &[u8], offset: usize) -> Result<ShopRecord, String> {
    let name = fixed_c_string(record, 0x00, 32, "shop name")?;
    let scalar_24 = read_f32(record, 0x24);
    let scalar_28 = read_f32(record, 0x28);
    validate_finite(scalar_24, "shop scalar_24")?;
    validate_finite(scalar_28, "shop scalar_28")?;
    let item_count = record[0xFCC];
    if item_count as usize > SHOP_ITEM_CAPACITY {
        return Err(format!(
            "invalid shop record {index} at offset 0x{offset:X}: item count {item_count} exceeds {SHOP_ITEM_CAPACITY}"
        ));
    }
    let mut items = Vec::with_capacity(item_count as usize);
    for item_index in 0..item_count as usize {
        items.push(read_u32(record, 0x2C + item_index * 4));
    }
    let mut reserved_tail = [0u8; 11];
    reserved_tail.copy_from_slice(&record[0xFCD..0xFD8]);
    Ok(ShopRecord {
        index,
        name,
        field_20: read_u16(record, 0x20),
        field_22: read_u16(record, 0x22),
        scalar_24,
        scalar_28,
        items,
        item_count,
        reserved_tail,
        raw: record.to_vec(),
    })
}

fn parse_shops(bytes: &[u8], pos: &mut usize) -> Result<Vec<ShopRecord>, String> {
    expect(bytes, pos, b"SHOPSSTART", "SHOPSSTART")?;
    let count_raw = take(bytes, pos, 4, "shop count")?;
    let count = read_u32(count_raw, 0) as usize;
    let available = bytes.len().saturating_sub(*pos);
    check_count(count, SHOP_RECORD_SIZE, available, "shop record")?;
    let mut shops = Vec::with_capacity(count);
    for index in 0..count {
        let offset = *pos;
        let record = take(bytes, pos, SHOP_RECORD_SIZE, "shop record")?;
        shops.push(parse_shop_record(index, record, offset)?);
    }
    expect(bytes, pos, b"SHOPSEND", "SHOPSEND")?;
    Ok(shops)
}

fn extract_utf16_strings(data: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    let mut index = 0usize;
    while index + 1 < data.len() {
        let start = index;
        let mut units = Vec::new();
        while index + 1 < data.len() {
            let unit = u16::from_le_bytes([data[index], data[index + 1]]);
            let is_printable = unit >= 0x20 && unit < 0x7F;
            if !is_printable {
                break;
            }
            units.push(unit);
            index += 2;
        }
        if units.len() >= 2 {
            let text: String = units
                .iter()
                .map(|&u| char::from_u32(u as u32).unwrap_or('?'))
                .collect();
            found.push(text);
        } else {
            index = start + 2;
        }
    }
    found
}

fn parse_mac(data: &[u8]) -> (Vec<String>, Vec<u8>) {
    (extract_utf16_strings(data), data.to_vec())
}

/// Parse an `s_main.sav` byte buffer without modifying it.
pub fn parse_save_bytes(path: &Path, bytes: &[u8]) -> DataResult<SaveFile> {
    parse_save_inner(bytes).map_err(|message| err(path, message))
}

fn parse_save_inner(bytes: &[u8]) -> Result<SaveFile, String> {
    if bytes.len() < b"HEADERSTART".len() {
        return Err(format!(
            "truncated file: {} byte(s), shorter than HEADERSTART marker",
            bytes.len()
        ));
    }
    let mut pos = 0usize;
    let mut unknown = Vec::new();

    let header = parse_header(bytes, &mut pos)?;
    let last_teleport = parse_last_teleport(bytes, &mut pos, &mut unknown)?;
    let release_marker = parse_release(bytes, &mut pos, &mut unknown)?;

    let (items, imid_table) = parse_i_section(bytes, &mut pos, &mut unknown)?;
    let (characters, p_trailer) = parse_p_section(bytes, &mut pos, &mut unknown)?;
    let doors = parse_d_section(bytes, &mut pos)?;

    let camera_start = pos;
    let camera_raw = parse_fixed_section(
        bytes,
        &mut pos,
        b"CAMSTART",
        b"CAMEND",
        CAMERA_BYTES,
        "CAM section",
    )?;
    let mut camera_triples = [[0.0f32; 3]; 4];
    for (i, triple) in camera_triples.iter_mut().enumerate() {
        for (axis, value) in triple.iter_mut().enumerate() {
            *value = read_f32(camera_raw, i * 12 + axis * 4);
            validate_finite(*value, "camera float")?;
        }
    }
    unknown.push(UnknownRange {
        offset: camera_start,
        len: CAMERA_BYTES,
        section: "CAM",
        note: "four float triples plus 32-byte tail; camera semantics unconfirmed",
    });

    let misc_start = pos;
    let misc_raw = parse_fixed_section(
        bytes,
        &mut pos,
        b"MISCSTART",
        b"MISCEND",
        MISC_BYTES,
        "MISC section",
    )?
    .to_vec();
    // Decode a few observed scalar fields for validation and Phase 4.7 use.
    let _misc_i32_a = read_i32(&misc_raw, 6);
    let _misc_i32_b = read_i32(&misc_raw, 10);
    let _misc_f64 = read_f64(&misc_raw, 14);
    let _misc_byte = misc_raw[0x27];
    let _misc_u32 = read_u32(&misc_raw, 0x30);
    unknown.push(UnknownRange {
        offset: misc_start,
        len: MISC_BYTES,
        section: "MISC",
        note: "misc scalar block; semantics unconfirmed",
    });

    let em_start = pos;
    let em_raw = parse_fixed_section(
        bytes,
        &mut pos,
        b"EMSTART",
        b"EMEND",
        EM_BYTES,
        "EM section",
    )?
    .to_vec();
    for i in 0..6 {
        validate_finite(read_f32(&em_raw, 4 + i * 4), "EM float")?;
    }
    unknown.push(UnknownRange {
        offset: em_start,
        len: EM_BYTES,
        section: "EM",
        note: "two float triples plus scalar flags; semantics unconfirmed",
    });

    let l_start = pos;
    let l_raw =
        parse_fixed_section(bytes, &mut pos, b"LSTART", b"LEND", L_BYTES, "L section")?.to_vec();
    unknown.push(UnknownRange {
        offset: l_start,
        len: L_BYTES,
        section: "L",
        note: "all-zero 236-byte section in sample save; semantics unknown",
    });

    let mac_start = pos;
    let mac_data = parse_fixed_section(
        bytes,
        &mut pos,
        b"MACSTART",
        b"MACEND",
        MAC_BYTES,
        "MAC section",
    )?;
    let (mac_strings, mac_raw) = parse_mac(mac_data);
    unknown.push(UnknownRange {
        offset: mac_start,
        len: MAC_BYTES,
        section: "MAC",
        note: "sparse 15204-byte section with UTF-16LE text fragments; semantics unconfirmed",
    });

    let mine_start = pos;
    let mine_raw = parse_fixed_section(
        bytes,
        &mut pos,
        b"MINESTART",
        b"MINEEND",
        MINE_BYTES,
        "MINE section",
    )?
    .to_vec();
    unknown.push(UnknownRange {
        offset: mine_start,
        len: MINE_BYTES,
        section: "MINE",
        note: "sparse i32 arrays; semantics unconfirmed",
    });

    let linter_start = pos;
    let linter_raw = parse_fixed_section(
        bytes,
        &mut pos,
        b"LINTERSTART",
        b"LINTEREND",
        LINTER_BYTES,
        "LINTER section",
    )?
    .to_vec();
    unknown.push(UnknownRange {
        offset: linter_start,
        len: LINTER_BYTES,
        section: "LINTER",
        note: "all-zero 4100-byte section in sample save; semantics unknown",
    });

    let shops = parse_shops(bytes, &mut pos)?;

    let ad_start = pos;
    let ad_raw = parse_fixed_section(
        bytes,
        &mut pos,
        b"ADSTART",
        b"ADEND",
        AD_BYTES,
        "AD section",
    )?
    .to_vec();
    unknown.push(UnknownRange {
        offset: ad_start,
        len: AD_BYTES,
        section: "AD",
        note: "15 little-endian u32 values; semantics unconfirmed",
    });

    if pos != bytes.len() {
        return Err(format!(
            "invalid file: {} trailing byte(s) after ADEND",
            bytes.len() - pos
        ));
    }

    Ok(SaveFile {
        raw: bytes.to_vec(),
        header,
        last_teleport,
        release_marker,
        items,
        imid_table,
        characters,
        p_trailer,
        doors,
        camera_triples,
        camera_raw: camera_raw.to_vec(),
        misc_raw,
        em_raw,
        l_raw,
        mac_strings,
        mac_raw,
        mine_raw,
        linter_raw,
        shops,
        ad_raw,
        unknown_ranges: unknown,
    })
}

fn sample_join<T>(iter: T, limit: usize) -> String
where
    T: IntoIterator<Item = String>,
{
    let mut parts = Vec::new();
    for (index, item) in iter.into_iter().enumerate() {
        if index >= limit {
            break;
        }
        parts.push(item);
    }
    parts.join("; ")
}

/// Build stable summary lines for a parsed save file.
pub fn summary_lines(save: &SaveFile) -> FileSummary {
    let mut lines = Vec::new();
    lines.push("kind: soulbringer-save".to_owned());
    lines.push("parser: read-only".to_owned());
    lines.push(format!("file_bytes: {}", save.raw.len()));
    lines.push(format!("header_area: {}", save.header.area));
    lines.push(format!("header_world_map: {}", save.header.world_map));
    lines.push(format!("last_teleport: {}", save.last_teleport.name));
    lines.push(format!(
        "last_teleport_length: {}",
        save.last_teleport.declared_length
    ));
    lines.push(format!("release_marker: {}", save.release_marker));

    let i_named = save.items.iter().filter(|slot| slot.name != "err").count();
    lines.push(format!("i_record_count: {}", save.items.len()));
    lines.push(format!("i_record_size: {I_RECORD_SIZE}"));
    lines.push(format!("i_named_records: {i_named}"));
    lines.push(format!(
        "i_samples: {}",
        sample_join(
            save.items
                .iter()
                .filter(|slot| slot.name != "err" || slot.index < 4)
                .map(|slot| format!("[{}] {} -> {}", slot.index, slot.name, slot.tag)),
            6
        )
    ));
    lines.push(format!("imid_table_bytes: {}", save.imid_table.len()));
    lines.push(format!("imid_non_ff_bytes: {}", save.imid_non_ff_bytes()));

    lines.push(format!("p_record_count: {}", save.characters.len()));
    lines.push(format!("p_record_size: {P_RECORD_SIZE}"));
    lines.push(format!("p_trailer_bytes: {}", save.p_trailer.len()));
    lines.push(format!(
        "p_samples: {}",
        sample_join(
            save.characters.iter().map(|character| {
                let refs = character.refs.iter().filter(|&&r| r >= 0).count();
                format!(
                    "[{}] {} refs={} seq={}",
                    character.index, character.name, refs, character.seq
                )
            }),
            6
        )
    ));

    let open = save
        .doors
        .iter()
        .filter(|door| door.state == DoorState::Open)
        .count();
    let closed = save
        .doors
        .iter()
        .filter(|door| door.state == DoorState::Closed)
        .count();
    let locked = save
        .doors
        .iter()
        .filter(|door| door.state == DoorState::Locked)
        .count();
    lines.push(format!("d_record_count: {}", save.doors.len()));
    lines.push(format!("d_record_size: {D_RECORD_SIZE}"));
    lines.push(format!("d_state_open: {open}"));
    lines.push(format!("d_state_closed: {closed}"));
    lines.push(format!("d_state_locked: {locked}"));
    lines.push(format!(
        "d_samples: {}",
        sample_join(
            save.doors.iter().map(|door| format!(
                "[{}] {} state={} slots={} map={} speed={}",
                door.index,
                door.name,
                door.state.label(),
                door.component_slots,
                door.map,
                door.speed
            )),
            5
        )
    ));

    lines.push(format!("shop_count: {}", save.shops.len()));
    lines.push(format!("shop_record_size: {SHOP_RECORD_SIZE}"));
    lines.push(format!(
        "shop_samples: {}",
        sample_join(
            save.shops
                .iter()
                .map(|shop| format!("{} items={}", shop.name, shop.item_count)),
            5
        )
    ));

    lines.push(format!("camera_bytes: {}", save.camera_raw.len()));
    lines.push(format!("misc_bytes: {}", save.misc_raw.len()));
    lines.push(format!("em_bytes: {}", save.em_raw.len()));
    lines.push(format!("l_bytes: {}", save.l_raw.len()));
    lines.push(format!("mac_bytes: {}", save.mac_raw.len()));
    lines.push(format!("mac_utf16_strings: {}", save.mac_strings.len()));
    lines.push(format!("mine_bytes: {}", save.mine_raw.len()));
    lines.push(format!("linter_bytes: {}", save.linter_raw.len()));
    lines.push(format!("ad_bytes: {}", save.ad_raw.len()));

    lines.push(format!(
        "unknown_range_count: {}",
        save.unknown_ranges.len()
    ));
    let mut sorted: Vec<&UnknownRange> = save.unknown_ranges.iter().collect();
    sorted.sort_by_key(|range| (range.offset, range.len));
    for (index, range) in sorted.iter().take(8).enumerate() {
        lines.push(format!(
            "unknown_range[{}]: offset=0x{:X} len={} section={} note={}",
            index, range.offset, range.len, range.section, range.note
        ));
    }
    if sorted.len() > 8 {
        lines.push(format!("unknown_ranges_omitted: {}", sorted.len() - 8));
    }
    lines
}

/// Inspect an `s_main.sav` byte buffer and return stable summary lines.
pub fn inspect_bytes(path: &Path, bytes: &[u8]) -> DataResult<FileSummary> {
    let save = parse_save_bytes(path, bytes)?;
    Ok(summary_lines(&save))
}

/// Inspect one `s_main.sav` file read-only and return stable summary lines.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    let bytes =
        fs::read(path).map_err(|error| DataError::new(path, format!("read failed: {error}")))?;
    inspect_bytes(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn push_str(out: &mut Vec<u8>, text: &[u8]) {
        out.extend_from_slice(text);
    }

    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn build_item_slot(name: &str, tag: &str) -> Vec<u8> {
        let mut rec = vec![0u8; I_RECORD_SIZE];
        rec[0x00..0x04].copy_from_slice(&123u32.to_le_bytes());
        rec[0x04..0x08].copy_from_slice(&456u32.to_le_bytes());
        rec[0x08..0x0C].copy_from_slice(&80u32.to_le_bytes());
        rec[0x0E..0x10].copy_from_slice(&2800u16.to_le_bytes());
        rec[0x10..0x12].copy_from_slice(&5u16.to_le_bytes());
        rec[0x12..0x14].copy_from_slice(&16u16.to_le_bytes());
        rec[0x14..0x18].copy_from_slice(&(-1i32).to_le_bytes());
        rec[0x18..0x18 + name.len()].copy_from_slice(name.as_bytes());
        rec[0x38..0x38 + tag.len()].copy_from_slice(tag.as_bytes());
        rec[0x48] = 1;
        rec[0x49] = 3;
        rec[0x4A] = 2;
        rec
    }

    fn build_character(name: &[u8; 24], stats: [u16; 10], refs: [i32; 20], seq: u32) -> Vec<u8> {
        let mut rec = vec![0u8; P_RECORD_SIZE];
        rec[0x00..0x18].copy_from_slice(name);
        for (i, value) in stats.iter().enumerate() {
            rec[0x18 + i * 2..0x1A + i * 2].copy_from_slice(&value.to_le_bytes());
        }
        for i in 0..4 {
            rec[0x2C + i * 2..0x2E + i * 2].copy_from_slice(&(10u16 + i as u16).to_le_bytes());
        }
        for i in 0..25 {
            rec[0x40 + i * 4..0x44 + i * 4].copy_from_slice(&0.2f32.to_le_bytes());
        }
        for (i, value) in refs.iter().enumerate() {
            rec[0x100 + i * 4..0x104 + i * 4].copy_from_slice(&value.to_le_bytes());
        }
        rec[0x1CC..0x1D0].copy_from_slice(&seq.to_le_bytes());
        rec
    }

    fn build_door(name: &str, map: &str, state: u8, slots: u8, speed: f32) -> Vec<u8> {
        let mut rec = vec![0u8; D_RECORD_SIZE];
        for slot in 0..slots.min(4) as usize {
            let base = slot * DOOR_COMPONENT_SIZE;
            rec[base..base + 4].copy_from_slice(&(100u32 + slot as u32).to_le_bytes());
            for j in 0..6 {
                rec[base + 4 + j * 4..base + 8 + j * 4]
                    .copy_from_slice(&(0x1000u32 + j as u32 * 0x100).to_le_bytes());
            }
            rec[base + 0x1C..base + 0x20].copy_from_slice(&1.5f32.to_le_bytes());
            rec[base + 0x20..base + 0x24].copy_from_slice(&3.0f32.to_le_bytes());
        }
        rec[0x90] = slots;
        rec[0x91] = state;
        rec[0x94..0x94 + name.len()].copy_from_slice(name.as_bytes());
        rec[0xB4..0xB8].copy_from_slice(&speed.to_le_bytes());
        let closed = if state == 0 { 0.0f32 } else { 1.0f32 };
        rec[0xB8..0xBC].copy_from_slice(&closed.to_le_bytes());
        rec[0xBD..0xBD + map.len()].copy_from_slice(map.as_bytes());
        rec
    }

    fn build_shop(name: &str, items: &[u32]) -> Vec<u8> {
        let mut rec = vec![0u8; SHOP_RECORD_SIZE];
        rec[0x00..0x00 + name.len()].copy_from_slice(name.as_bytes());
        rec[0x20..0x22].copy_from_slice(&0x00FFu16.to_le_bytes());
        rec[0x22..0x24].copy_from_slice(&3u16.to_le_bytes());
        rec[0x24..0x28].copy_from_slice(&0.666_666_7f32.to_le_bytes());
        rec[0x28..0x2C].copy_from_slice(&1.0f32.to_le_bytes());
        for (i, item) in items.iter().enumerate() {
            rec[0x2C + i * 4..0x30 + i * 4].copy_from_slice(&item.to_le_bytes());
        }
        rec[0xFCC] = items.len() as u8;
        rec
    }

    fn synthetic_save() -> Vec<u8> {
        let mut out = Vec::new();
        push_str(&mut out, b"HEADERSTART");
        let mut area = [0u8; 256];
        area[..4].copy_from_slice(b"eriv");
        out.extend_from_slice(&area);
        let mut map = [0u8; 20];
        map[..8].copy_from_slice(b"east.map");
        out.extend_from_slice(&map);
        push_str(&mut out, b"HEADEREND");

        push_str(&mut out, b"LASTTELE_START");
        out.extend_from_slice(&[0, 0, 0, 0, 0]);
        push_u16(&mut out, 8);
        out.extend_from_slice(b"ER_JETTY");
        out.push(0);
        push_str(&mut out, b"LASTTELE_END");
        out.push(0);
        push_str(&mut out, b"*RELEASE*");
        out.resize(out.len() + (256 - "*RELEASE*".len()), 0);

        push_str(&mut out, b"ISTART");
        push_u32(&mut out, 2);
        out.extend_from_slice(&build_item_slot("erh1n3", "eriv"));
        out.extend_from_slice(&build_item_slot("comoro-letter", "new"));
        push_str(&mut out, b"IMID");
        let mut table = vec![0xFFu8; IMID_TABLE_SIZE];
        table[100] = 0;
        table[200] = 3;
        out.extend_from_slice(&table);
        push_str(&mut out, b"IEND");

        push_str(&mut out, b"PSTART");
        push_u32(&mut out, 2);
        push_str(&mut out, b"PBODY");
        let mut name0 = [0u8; 24];
        name0[..6].copy_from_slice(b"P\0name");
        let mut name1 = [0u8; 24];
        name1[..5].copy_from_slice(b"ALLIS");
        out.extend_from_slice(&build_character(
            &name0,
            [9; 10],
            [
                0, 1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
            ],
            10_000,
        ));
        out.extend_from_slice(&build_character(
            &name1,
            [10, 10, 10, 10, 10, 9, 9, 9, 9, 9],
            [-1; 20],
            10_001,
        ));
        out.extend_from_slice(&[0u8; P_TRAILER_SIZE]);
        push_str(&mut out, b"PEND");

        push_str(&mut out, b"DSTART");
        push_u32(&mut out, 2);
        push_str(&mut out, b"DBODY");
        out.extend_from_slice(&build_door("dash_1", "ash", 1, 2, 0.03));
        out.extend_from_slice(&build_door("dallis", "eriv", 0, 1, 0.03));
        push_str(&mut out, b"DEND");

        push_str(&mut out, b"CAMSTART");
        let mut camera = vec![0u8; CAMERA_BYTES];
        camera[0..4].copy_from_slice(&20102.0f32.to_le_bytes());
        camera[4..8].copy_from_slice(&6512.0f32.to_le_bytes());
        camera[8..12].copy_from_slice(&1340.0f32.to_le_bytes());
        camera[0x4C..0x50].copy_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&camera);
        push_str(&mut out, b"CAMEND");

        push_str(&mut out, b"MISCSTART");
        let mut misc = vec![0u8; MISC_BYTES];
        misc[6..10].copy_from_slice(&(-1i32).to_le_bytes());
        misc[14..22].copy_from_slice(&0.01f64.to_le_bytes());
        misc[0x27] = 1;
        misc[0x30..0x34].copy_from_slice(&10004u32.to_le_bytes());
        out.extend_from_slice(&misc);
        push_str(&mut out, b"MISCEND");

        push_str(&mut out, b"EMSTART");
        let mut em = vec![0u8; EM_BYTES];
        em[0..4].copy_from_slice(&1u32.to_le_bytes());
        em[4..8].copy_from_slice(&1366.0f32.to_le_bytes());
        out.extend_from_slice(&em);
        push_str(&mut out, b"EMEND");

        push_str(&mut out, b"LSTART");
        out.extend_from_slice(&vec![0u8; L_BYTES]);
        push_str(&mut out, b"LEND");

        push_str(&mut out, b"MACSTART");
        let mut mac = vec![0u8; MAC_BYTES];
        mac[..6].copy_from_slice(b"C\0u\0t\0");
        out.extend_from_slice(&mac);
        push_str(&mut out, b"MACEND");

        push_str(&mut out, b"MINESTART");
        out.extend_from_slice(&vec![0u8; MINE_BYTES]);
        push_str(&mut out, b"MINEEND");

        push_str(&mut out, b"LINTERSTART");
        out.extend_from_slice(&vec![0u8; LINTER_BYTES]);
        push_str(&mut out, b"LINTEREND");

        push_str(&mut out, b"SHOPSSTART");
        push_u32(&mut out, 2);
        out.extend_from_slice(&build_shop("HAMM_SHOP", &[15, 16, 17]));
        out.extend_from_slice(&build_shop("HEXK_SHOP", &[119]));
        push_str(&mut out, b"SHOPSEND");

        push_str(&mut out, b"ADSTART");
        out.extend_from_slice(&vec![0u8; AD_BYTES]);
        push_str(&mut out, b"ADEND");
        out
    }

    #[test]
    fn parses_synthetic_save_and_decodes_confirmed_fields() {
        let bytes = synthetic_save();
        let save = parse_save_bytes(Path::new("synthetic.sav"), &bytes).expect("parse save");
        assert_eq!(save.header.area, "eriv");
        assert_eq!(save.header.world_map, "east.map");
        assert_eq!(save.last_teleport.name, "ER_JETTY");
        assert_eq!(save.last_teleport.declared_length, 8);
        assert_eq!(save.release_marker, "*RELEASE*");
        assert_eq!(save.items.len(), 2);
        assert_eq!(save.items[0].name, "erh1n3");
        assert_eq!(save.items[0].tag, "eriv");
        assert_eq!(save.items[1].name, "comoro-letter");
        assert_eq!(save.items[1].tag, "new");
        assert_eq!(save.imid_table.len(), IMID_TABLE_SIZE);
        assert_eq!(save.imid_non_ff_bytes(), 2);
        assert_eq!(save.characters.len(), 2);
        assert_eq!(save.characters[0].name, "P");
        assert_eq!(save.characters[0].name_bytes[2..6], *b"name");
        assert_eq!(save.characters[0].stats, [9; 10]);
        assert_eq!(save.characters[0].refs[0], 0);
        assert_eq!(save.characters[0].refs[2], -1);
        assert_eq!(save.characters[0].seq, 10_000);
        assert_eq!(save.characters[1].name, "ALLIS");
        assert_eq!(save.p_trailer.len(), P_TRAILER_SIZE);
        assert_eq!(save.doors.len(), 2);
        assert_eq!(save.doors[0].name, "dash_1");
        assert_eq!(save.doors[0].state, DoorState::Closed);
        assert_eq!(save.doors[0].component_slots, 2);
        assert_eq!(save.doors[0].map, "ash");
        assert_eq!(save.doors[0].speed, 0.03);
        assert_eq!(save.doors[0].closed_flag, 1.0);
        assert_eq!(save.doors[1].name, "dallis");
        assert_eq!(save.doors[1].state, DoorState::Open);
        assert_eq!(save.doors[1].closed_flag, 0.0);
        assert_eq!(save.camera_triples[0], [20102.0, 6512.0, 1340.0]);
        assert_eq!(save.mac_strings, vec!["Cut".to_owned()]);
        assert_eq!(save.shops.len(), 2);
        assert_eq!(save.shops[0].name, "HAMM_SHOP");
        assert_eq!(save.shops[0].items, vec![15, 16, 17]);
        assert_eq!(save.shops[1].items, vec![119]);
        assert!(!save.unknown_ranges.is_empty());
        let first = &save.unknown_ranges[0];
        assert_eq!(save.unknown_bytes(first).unwrap().len(), first.len);
    }

    #[test]
    fn summary_lines_are_stable_and_do_not_include_path() {
        let bytes = synthetic_save();
        let lines = inspect_bytes(Path::new("C:/secret/s_main.sav"), &bytes).expect("summary");
        assert_eq!(lines[0], "kind: soulbringer-save");
        assert!(lines.contains(&format!("file_bytes: {}", bytes.len())));
        assert!(lines.contains(&"header_area: eriv".to_owned()));
        assert!(lines.contains(&"header_world_map: east.map".to_owned()));
        assert!(lines.contains(&"last_teleport: ER_JETTY".to_owned()));
        assert!(lines.contains(&"i_record_count: 2".to_owned()));
        assert!(lines.contains(&"p_record_count: 2".to_owned()));
        assert!(lines.contains(&"d_record_count: 2".to_owned()));
        assert!(lines.contains(&"shop_count: 2".to_owned()));
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("unknown_range_count: "))
        );
        assert!(lines.iter().any(|line| line.starts_with("d_samples: ")));
        for line in &lines {
            assert!(!line.contains("secret"), "path leaked in line: {line}");
            assert!(
                !line.contains("s_main.sav"),
                "filename leaked in line: {line}"
            );
        }
    }

    #[test]
    fn rejects_short_and_bad_header_files() {
        let err = inspect_bytes(Path::new("empty.sav"), &[]).expect_err("empty file");
        assert!(err.message.contains("truncated"));

        let err = inspect_bytes(Path::new("tiny.sav"), b"not a save").expect_err("tiny file");
        assert!(err.message.contains("truncated") || err.message.contains("invalid"));

        let mut bytes = synthetic_save();
        bytes[0] = b'X';
        let err = inspect_bytes(Path::new("bad-magic.sav"), &bytes).expect_err("bad magic");
        assert!(err.message.contains("invalid HEADERSTART"));

        let mut bytes = synthetic_save();
        bytes[11..11 + 256].fill(b'A');
        let err = inspect_bytes(Path::new("long-string.sav"), &bytes)
            .expect_err("unterminated header string");
        assert!(err.message.contains("missing NUL"));
    }

    #[test]
    fn rejects_truncated_files_at_many_lengths() {
        let bytes = synthetic_save();
        let lengths = [5, bytes.len() / 4, bytes.len() / 2, bytes.len() - 1];
        for len in lengths {
            let err = inspect_bytes(Path::new("cut.sav"), &bytes[..len])
                .expect_err("truncated file must fail");
            assert!(
                err.message.contains("truncated") || err.message.contains("invalid"),
                "len {len}: {}",
                err.message
            );
        }
    }

    #[test]
    fn rejects_trailing_bytes_and_bad_markers() {
        let mut bytes = synthetic_save();
        bytes.push(0);
        let err = inspect_bytes(Path::new("trail.sav"), &bytes).expect_err("trailing byte");
        assert!(err.message.contains("trailing"));

        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(4)
            .position(|window| window == b"IMID")
            .expect("IMID index");
        bytes[pos] = b'X';
        let err = inspect_bytes(Path::new("no-imid.sav"), &bytes).expect_err("bad IMID");
        assert!(err.message.contains("invalid IMID"));

        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(8)
            .position(|window| window == b"SHOPSEND")
            .expect("SHOPSEND index");
        bytes[pos] = b'X';
        let err = inspect_bytes(Path::new("no-shopsend.sav"), &bytes).expect_err("bad SHOPSEND");
        assert!(err.message.contains("invalid SHOPSEND"));
    }

    #[test]
    fn rejects_impossible_counts_and_bad_record_values() {
        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(6)
            .position(|window| window == b"ISTART")
            .expect("ISTART index");
        bytes[pos + 6..pos + 10].copy_from_slice(&1_000_000u32.to_le_bytes());
        let err = inspect_bytes(Path::new("bad-count.sav"), &bytes).expect_err("huge I count");
        assert!(err.message.contains("truncated") || err.message.contains("invalid"));
        assert!(err.message.contains("I record"));

        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(5)
            .position(|window| window == b"DBODY")
            .expect("DBODY index");
        // First door record starts right after DBODY; its state byte is +0x91.
        bytes[pos + 5 + 0x91] = 9;
        let err = inspect_bytes(Path::new("bad-state.sav"), &bytes).expect_err("bad state");
        assert!(err.message.contains("unknown door state"));

        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(5)
            .position(|window| window == b"DBODY")
            .expect("DBODY index");
        bytes[pos + 5 + 0x90] = 7;
        let err = inspect_bytes(Path::new("bad-slots.sav"), &bytes).expect_err("bad slots");
        assert!(err.message.contains("exceeds 4"));

        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(10)
            .position(|window| window == b"SHOPSSTART")
            .expect("SHOPSSTART index");
        // First shop name is a 32-byte NUL-terminated field after count 4.
        bytes[pos + 10 + 4..pos + 10 + 4 + 32].fill(b'A');
        let err = inspect_bytes(Path::new("bad-shop-name.sav"), &bytes)
            .expect_err("unterminated shop name");
        assert!(err.message.contains("missing NUL"));

        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(6)
            .position(|window| window == b"DSTART")
            .expect("DSTART index");
        bytes[pos..pos + 4].copy_from_slice(b"XART");
        let err = inspect_bytes(Path::new("bad-d-marker.sav"), &bytes).expect_err("bad DSTART");
        assert!(err.message.contains("invalid DSTART"));
    }

    #[test]
    fn accepts_large_shop_item_count_within_capacity() {
        let mut bytes = synthetic_save();
        let pos = bytes
            .windows(8)
            .position(|window| window == b"SHOPSEND")
            .expect("SHOPSEND index");
        // 0xFCC is the item count; the last record ends at pos.
        bytes[pos - (SHOP_RECORD_SIZE - 0xFCC)] = 0xFF;
        let save = parse_save_bytes(Path::new("shop255.sav"), &bytes).expect("count 255 is valid");
        assert_eq!(save.shops[1].item_count, 255);
        assert_eq!(save.shops[1].items.len(), 255);
        assert_eq!(save.shops[1].items[0], 119);
        assert_eq!(save.shops[1].items[1], 0);
    }

    #[test]
    fn missing_file_returns_read_error() {
        let err = inspect_file(Path::new("definitely-not-a-real-save-file.sav"))
            .expect_err("missing file must fail");
        assert!(err.message.contains("read failed"));
    }
}
