//! `data\save.dat`: five 136-byte slot metadata records.

use std::path::Path;

use super::bytes::{Cursor, corrupt};
use super::error::SaveError;

const FILE: &str = "save.dat";

/// Size of one `save.dat` record.
pub const SAVE_DAT_RECORD_SIZE: usize = 136;
/// Number of records in `save.dat`.
pub const SAVE_DAT_SLOT_COUNT: usize = 5;
/// `slot` value that marks an unused record.
pub const SLOT_EMPTY: u16 = 0xFFFF;
/// Number of UTF-16 code units in the display-name buffer.
pub const SLOT_NAME_WCHARS: usize = 64;

/// One 136-byte `save.dat` slot metadata record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotRecord {
    /// Slot validity dword: the menu slot index (`0..=4`) or `0xFFFF` when
    /// empty.
    pub slot: u16,
    /// Raw UTF-16LE display-name buffer. Bytes after the first NUL are
    /// preserved because the original game leaves stale characters there.
    pub name_raw: [u16; SLOT_NAME_WCHARS],
    /// Character level/class byte (`i16` on disk).
    pub level: i16,
    /// CRT `mktime`-style timestamp.
    pub timestamp: u32,
}

impl SlotRecord {
    /// Empty slot record (`slot = 0xFFFF`, zeros everywhere).
    pub fn empty() -> Self {
        Self {
            slot: SLOT_EMPTY,
            name_raw: [0; SLOT_NAME_WCHARS],
            level: 0,
            timestamp: 0,
        }
    }

    /// Build a populated record with a cleared name buffer.
    pub fn new(slot: u16, name: &str, level: i16, timestamp: u32) -> Self {
        let mut record = Self {
            slot,
            name_raw: [0; SLOT_NAME_WCHARS],
            level,
            timestamp,
        };
        record.set_name(name);
        record
    }

    pub fn is_empty(&self) -> bool {
        self.slot == SLOT_EMPTY
    }

    /// Decode the display name up to the first UTF-16 NUL.
    pub fn name(&self) -> String {
        let end = self
            .name_raw
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(SLOT_NAME_WCHARS);
        char::decode_utf16(self.name_raw[..end].iter().copied())
            .map(|item| item.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    }

    /// Mimic the menu name update: copy the new UTF-16 name and write a NUL
    /// after it, leaving the rest of the 64-unit buffer unchanged.
    pub fn set_name(&mut self, name: &str) {
        let mut units: Vec<u16> = name.encode_utf16().take_while(|&unit| unit != 0).collect();
        if units.len() > SLOT_NAME_WCHARS - 1 {
            units.truncate(SLOT_NAME_WCHARS - 1);
        }
        if units
            .last()
            .is_some_and(|&unit| (0xD800..=0xDBFF).contains(&unit))
        {
            units.pop();
        }
        let len = units.len();
        self.name_raw[..len].copy_from_slice(&units);
        self.name_raw[len] = 0;
    }

    /// Replace the display name and clear any stale characters after the NUL.
    pub fn replace_name(&mut self, name: &str) {
        self.name_raw = [0; SLOT_NAME_WCHARS];
        self.set_name(name);
    }

    fn validate_slot(&self, offset: usize) -> Result<(), SaveError> {
        if self.slot != SLOT_EMPTY && self.slot as usize >= SAVE_DAT_SLOT_COUNT {
            return Err(corrupt(
                FILE,
                offset,
                format!("invalid slot index 0x{:04X}", self.slot),
            ));
        }
        Ok(())
    }

    fn parse(bytes: &[u8], offset: usize) -> Result<Self, SaveError> {
        if bytes.len() != SAVE_DAT_RECORD_SIZE {
            return Err(corrupt(FILE, offset, "slot record has wrong size"));
        }
        let slot = u16::from_le_bytes([bytes[0], bytes[1]]);
        let mut name_raw = [0u16; SLOT_NAME_WCHARS];
        for (index, unit) in name_raw.iter_mut().enumerate() {
            let pos = 0x02 + index * 2;
            *unit = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
        }
        let level = i16::from_le_bytes([bytes[0x82], bytes[0x83]]);
        let timestamp = u32::from_le_bytes([bytes[0x84], bytes[0x85], bytes[0x86], bytes[0x87]]);
        let record = Self {
            slot,
            name_raw,
            level,
            timestamp,
        };
        record.validate_slot(offset)?;
        Ok(record)
    }

    pub fn to_bytes(&self) -> Result<[u8; SAVE_DAT_RECORD_SIZE], SaveError> {
        self.validate_slot(0)?;
        let mut out = [0u8; SAVE_DAT_RECORD_SIZE];
        out[0..2].copy_from_slice(&self.slot.to_le_bytes());
        for (index, unit) in self.name_raw.iter().enumerate() {
            let pos = 0x02 + index * 2;
            out[pos..pos + 2].copy_from_slice(&unit.to_le_bytes());
        }
        out[0x82..0x84].copy_from_slice(&self.level.to_le_bytes());
        out[0x84..0x88].copy_from_slice(&self.timestamp.to_le_bytes());
        Ok(out)
    }
}

/// Parsed `save.dat` table: exactly five slot records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveDat {
    pub slots: [SlotRecord; SAVE_DAT_SLOT_COUNT],
}

impl Default for SaveDat {
    fn default() -> Self {
        Self::empty()
    }
}

impl SaveDat {
    /// Five empty records, matching the file the game creates when absent.
    pub fn empty() -> Self {
        Self {
            slots: [
                SlotRecord::empty(),
                SlotRecord::empty(),
                SlotRecord::empty(),
                SlotRecord::empty(),
                SlotRecord::empty(),
            ],
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, SaveError> {
        parse_save_dat(bytes)
    }

    pub fn read(path: &Path) -> Result<Self, SaveError> {
        read_save_dat(path)
    }

    /// Read `save.dat`, returning all-empty records when the file is missing
    /// (the behavior of the original menu).
    pub fn read_or_default(path: &Path) -> Result<Self, SaveError> {
        match read_save_dat(path) {
            Ok(value) => Ok(value),
            Err(SaveError::MissingFile { .. }) => Ok(Self::empty()),
            Err(error) => Err(error),
        }
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        let mut out = Vec::with_capacity(SAVE_DAT_RECORD_SIZE * SAVE_DAT_SLOT_COUNT);
        for record in &self.slots {
            out.extend_from_slice(&record.to_bytes()?);
        }
        Ok(out)
    }

    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        self.write_with_options(path, &super::hardening::WriteOptions::default())
    }

    /// Write `save.dat` with explicit hardening options.
    pub fn write_with_options(
        &self,
        path: &Path,
        options: &super::hardening::WriteOptions,
    ) -> Result<(), SaveError> {
        let bytes = self.to_bytes()?;
        super::write_file_with_options(path, &bytes, options)
    }

    /// Write `save.dat` atomically with rolling backups.
    pub fn write_atomic(&self, path: &Path) -> Result<(), SaveError> {
        self.write(path)
    }

    pub fn record(&self, index: usize) -> Option<&SlotRecord> {
        self.slots.get(index)
    }

    pub fn record_mut(&mut self, index: usize) -> Option<&mut SlotRecord> {
        self.slots.get_mut(index)
    }

    /// Update one of the five menu slot records.
    pub fn update_slot(
        &mut self,
        index: usize,
        name: &str,
        level: i16,
        timestamp: u32,
    ) -> Result<(), SaveError> {
        let Some(record) = self.slots.get_mut(index) else {
            return Err(corrupt(
                FILE,
                index * SAVE_DAT_RECORD_SIZE,
                format!("slot record index {index} is out of range"),
            ));
        };
        record.slot = index as u16;
        record.level = level;
        record.timestamp = timestamp;
        record.set_name(name);
        Ok(())
    }

    /// Mark one menu slot record empty while preserving its other bytes.
    pub fn clear_slot(&mut self, index: usize) -> Result<(), SaveError> {
        let Some(record) = self.slots.get_mut(index) else {
            return Err(corrupt(
                FILE,
                index * SAVE_DAT_RECORD_SIZE,
                format!("slot record index {index} is out of range"),
            ));
        };
        record.slot = SLOT_EMPTY;
        Ok(())
    }
}

/// Parse a `save.dat` byte buffer.
pub fn parse_save_dat(bytes: &[u8]) -> Result<SaveDat, SaveError> {
    let mut cur = Cursor::new(bytes, FILE);
    let table = cur.take(
        SAVE_DAT_RECORD_SIZE * SAVE_DAT_SLOT_COUNT,
        "save.dat slot table",
    )?;
    if !cur.is_empty() {
        return Err(corrupt(
            FILE,
            cur.pos,
            format!("{} trailing byte(s) after save.dat table", cur.remaining()),
        ));
    }
    let mut slots: [SlotRecord; SAVE_DAT_SLOT_COUNT] = [
        SlotRecord::empty(),
        SlotRecord::empty(),
        SlotRecord::empty(),
        SlotRecord::empty(),
        SlotRecord::empty(),
    ];
    for (index, slot) in slots.iter_mut().enumerate() {
        let start = index * SAVE_DAT_RECORD_SIZE;
        *slot = SlotRecord::parse(&table[start..start + SAVE_DAT_RECORD_SIZE], start)?;
    }
    Ok(SaveDat { slots })
}

/// Read and parse a `save.dat` file.
pub fn read_save_dat(path: &Path) -> Result<SaveDat, SaveError> {
    let bytes = super::read_file(path)?;
    parse_save_dat(&bytes)
}

/// Write a `save.dat` file with the default hardening policy.
pub fn write_save_dat(path: &Path, table: &SaveDat) -> Result<(), SaveError> {
    table.write(path)
}

/// Write a `save.dat` file with explicit hardening options.
pub fn write_save_dat_with_options(
    path: &Path,
    table: &SaveDat,
    options: &super::hardening::WriteOptions,
) -> Result<(), SaveError> {
    table.write_with_options(path, options)
}
