//! Typed script bookkeeping state matching the `s_script.sav` opaque sections.
//!
//! The original save keeps `CHAR_MACRO_MAN`, `CHARSET`, `QUESTLOG`,
//! `HEX_STONE`, and `HEXCOMPLIST` as marker-delimited payloads. This module
//! decodes the fields needed by runtime script commands and re-encodes the
//! same layout when the session state changes; untouched baseline payloads
//! are preserved byte-for-byte by the persistence layer.

use std::collections::BTreeMap;

/// One `CHAR_MACRO_MAN` entry.
///
/// Field meanings beyond the name/sequence data are open in the original.
/// This model uses `field_a` for the `AddMacroEntryLoop` start id (zero when
/// unused) and `field_b` for the number of appended animation ids; the three
/// fixed-size arrays preserve the save record layout verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroEntry {
    pub name: Option<String>,
    pub field_a: u32,
    pub field_b: u32,
    pub dwords: [u32; 15],
    pub bytes: [u8; 15],
    pub words: [u16; 15],
}

impl Default for MacroEntry {
    fn default() -> Self {
        Self {
            name: None,
            field_a: 0,
            field_b: 0,
            dwords: [u32::MAX; 15],
            bytes: [0; 15],
            words: [0; 15],
        }
    }
}

impl MacroEntry {
    pub fn name_str(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }

    /// Recorded animation ids in slot order.
    pub fn animation_ids(&self) -> Vec<i32> {
        let count = (self.field_b as usize).min(15);
        self.dwords[..count]
            .iter()
            .map(|value| *value as i32)
            .collect()
    }
}

/// Marker byte in [`MacroEntry::bytes`] distinguishing typed action-sidebar
/// combo definitions from legacy script `AddMacroEntry` animation rows.
pub const COMBO_ENTRY_MARKER: u8 = 1;

/// Typed `CHAR_MACRO_MAN` store in insertion order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MacroStore {
    entries: Vec<MacroEntry>,
}

impl MacroStore {
    pub fn entries(&self) -> &[MacroEntry] {
        &self.entries
    }

    /// Decode combo definitions stored in marked macro rows.
    ///
    /// The returned tuple is `(name, action IDs, loop-start index)`. A
    /// `None` action ID is stored as the `u32::MAX` sentinel.
    pub fn combo_entries(&self) -> Vec<(String, Vec<Option<i32>>, Option<usize>)> {
        self.entries
            .iter()
            .filter(|entry| entry.bytes[0] == COMBO_ENTRY_MARKER)
            .map(|entry| {
                let count = (entry.field_b as usize).min(15);
                let actions = entry.dwords[..count]
                    .iter()
                    .map(|value| (*value != u32::MAX).then_some(*value as i32))
                    .collect();
                let loop_start = entry.field_a.checked_sub(1).map(|index| index as usize);
                let name = match entry.name.as_deref() {
                    Some(name) if !name.trim().is_empty() => name.to_owned(),
                    _ => "Combo1".to_owned(),
                };
                (name, actions, loop_start)
            })
            .collect()
    }

    /// Replace only marked combo rows while preserving legacy script macro
    /// rows byte-for-byte.
    pub fn sync_combo_entries(&mut self, combos: &[crate::app::parity::ComboDefinition]) {
        self.entries
            .retain(|entry| entry.bytes[0] != COMBO_ENTRY_MARKER);
        for combo in combos {
            let mut entry = MacroEntry {
                name: Some(combo.name.clone()),
                field_a: combo
                    .loop_start
                    .map(|index| index as u32 + 1)
                    .unwrap_or(0),
                field_b: combo.actions.len().min(15) as u32,
                dwords: [u32::MAX; 15],
                bytes: [0; 15],
                words: [0; 15],
            };
            entry.bytes[0] = COMBO_ENTRY_MARKER;
            for (slot, action) in combo.actions.iter().take(15).enumerate() {
                entry.dwords[slot] = action
                    .action_id
                    .map(|id| id as u32)
                    .unwrap_or(u32::MAX);
            }
            self.entries.push(entry);
        }
    }

    pub fn get(&self, name: &str) -> Option<&MacroEntry> {
        self.entries
            .iter()
            .find(|entry| entry.name_str().eq_ignore_ascii_case(name))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    fn entry_mut_or_insert(&mut self, name: &str) -> &mut MacroEntry {
        let key = name.to_ascii_lowercase();
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.name_str().to_ascii_lowercase() == key)
        {
            return &mut self.entries[index];
        }
        self.entries.push(MacroEntry {
            name: Some(name.to_owned()),
            field_a: 0,
            field_b: 0,
            dwords: [u32::MAX; 15],
            bytes: [0; 15],
            words: [0; 15],
        });
        self.entries.last_mut().expect("entry was just pushed")
    }

    /// Apply `AddMacroEntry` or `AddMacroEntryLoop`.
    pub fn add_entry(&mut self, name: &str, animation: i32, loop_entry: bool) {
        let entry = self.entry_mut_or_insert(name);
        if loop_entry {
            entry.field_a = animation as u32;
        }
        let count = entry.field_b as usize;
        if count < 15 {
            entry.dwords[count] = animation as u32;
            entry.field_b = (count + 1) as u32;
        }
    }

    pub(crate) fn from_entries(entries: Vec<MacroEntry>) -> Self {
        Self { entries }
    }
}

/// One `HEX_STONE` record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HexStoneEntry {
    pub name: String,
    pub element: String,
    pub coord_x: u32,
    pub coord_y: u16,
    /// The extra u16 before the id string in the save record.
    pub state_u16: u16,
    pub id: String,
    /// Nonzero after `ActivateHexStone`; read by `HSACTIVE-<name>`.
    pub active_flag: u32,
    pub position: String,
}

impl HexStoneEntry {
    pub fn is_active(&self) -> bool {
        self.active_flag != 0
    }
}

/// Typed `HEX_STONE` store in insertion order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HexStoneStore {
    stones: Vec<HexStoneEntry>,
}

impl HexStoneStore {
    pub fn entries(&self) -> &[HexStoneEntry] {
        &self.stones
    }

    pub fn len(&self) -> usize {
        self.stones.len()
    }

    pub fn is_empty(&self) -> bool {
        self.stones.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&HexStoneEntry> {
        self.stones
            .iter()
            .find(|stone| stone.name.eq_ignore_ascii_case(name))
    }

    pub fn is_active(&self, name: &str) -> bool {
        self.get(name).is_some_and(HexStoneEntry::is_active)
    }

    pub fn add(
        &mut self,
        name: &str,
        element: &str,
        coord_x: u32,
        coord_y: u16,
        id: &str,
        position: &str,
    ) {
        let entry = HexStoneEntry {
            name: name.to_owned(),
            element: element.to_owned(),
            coord_x,
            coord_y,
            state_u16: 0,
            id: id.to_owned(),
            active_flag: 0,
            position: position.to_owned(),
        };
        if let Some(existing) = self
            .stones
            .iter_mut()
            .find(|stone| stone.name.eq_ignore_ascii_case(name))
        {
            *existing = entry;
        } else {
            self.stones.push(entry);
        }
    }

    pub fn activate(&mut self, name: &str) -> bool {
        if let Some(stone) = self
            .stones
            .iter_mut()
            .find(|stone| stone.name.eq_ignore_ascii_case(name))
        {
            stone.active_flag = 1;
            true
        } else {
            false
        }
    }

    pub fn mark_done(&mut self, name: &str) -> bool {
        if let Some(stone) = self
            .stones
            .iter_mut()
            .find(|stone| stone.name.eq_ignore_ascii_case(name))
        {
            stone.state_u16 = stone.state_u16.saturating_add(1);
            true
        } else {
            false
        }
    }

    pub(crate) fn from_entries(stones: Vec<HexStoneEntry>) -> Self {
        Self { stones }
    }
}

/// Typed `HEXCOMPLIST` string list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HexCompassList {
    entries: Vec<String>,
}

impl HexCompassList {
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, entry: &str) -> bool {
        self.entries
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(entry))
    }

    /// Add a compass destination, ignoring duplicates by case-insensitive id.
    pub fn add(&mut self, entry: &str) {
        if !self.contains(entry) {
            self.entries.push(entry.to_owned());
        }
    }

    /// Remove all entries matching `entry`; returns the removed count.
    pub fn remove(&mut self, entry: &str) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|candidate| !candidate.eq_ignore_ascii_case(entry));
        before - self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn from_entries(entries: Vec<String>) -> Self {
        Self { entries }
    }
}

/// Typed `CHARSET` map/key-value pairs preserving insertion order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CharsetTable {
    pairs: Vec<(String, String)>,
}

impl CharsetTable {
    pub fn pairs(&self) -> &[(String, String)] {
        &self.pairs
    }

    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.pairs
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, key: &str, value: &str) {
        if let Some((_, existing)) = self
            .pairs
            .iter_mut()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        {
            *existing = value.to_owned();
        } else {
            self.pairs.push((key.to_owned(), value.to_owned()));
        }
    }

    pub(crate) fn from_pairs(pairs: Vec<(String, String)>) -> Self {
        Self { pairs }
    }
}

/// Typed script bookkeeping exposed in snapshots and persisted in `s_script`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScriptMetaState {
    pub macros: MacroStore,
    pub hex_stones: HexStoneStore,
    pub hex_compass: HexCompassList,
    pub charsets: CharsetTable,
    pub mcap_overrides: BTreeMap<String, super::presentation::McapOverride>,
    pub profile_flags: BTreeMap<String, bool>,
}

impl ScriptMetaState {
    /// Refresh compatibility counter values from the typed stores.
    pub(crate) fn refresh_counts(&self, hooks: &mut super::ScriptHookState) {
        hooks.macro_entries = self.macros.len() as u64;
        hooks.hex_stones = self.hex_stones.len() as u64;
        hooks.hex_compass_entries = self.hex_compass.len() as u64;
        hooks.charsets = self
            .charsets
            .pairs()
            .iter()
            .map(|(key, value)| (key.to_ascii_lowercase(), value.clone()))
            .collect();
    }
}

// ---------------------------------------------------------------------------
// Section codecs
// ---------------------------------------------------------------------------

const CHAR_MACRO_START: &[u8] = b"CHAR_MACRO_START\0";
const CHAR_MACRO_END: &[u8] = b"CHAR_MACRO_END\0";
const HEXCOMP_START: &[u8] = b"HEXCOMP_START\0";
const HEXCOMP_END: &[u8] = b"HEXCOMP_END\0";

fn read_u16(data: &[u8], pos: &mut usize) -> Result<u16, String> {
    let end = pos
        .checked_add(2)
        .ok_or_else(|| "offset overflow".to_owned())?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| "truncated u16".to_owned())?;
    *pos = end;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], pos: &mut usize) -> Result<u32, String> {
    let end = pos
        .checked_add(4)
        .ok_or_else(|| "offset overflow".to_owned())?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| "truncated u32".to_owned())?;
    *pos = end;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_counted(data: &[u8], pos: &mut usize) -> Result<String, String> {
    let len = read_u16(data, pos)? as usize;
    if len == 0 {
        return Err("zero-length counted string".to_owned());
    }
    let end = pos
        .checked_add(len)
        .ok_or_else(|| "counted string overflow".to_owned())?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| "truncated counted string".to_owned())?;
    if bytes[len - 1] != 0 {
        return Err("counted string is missing its NUL terminator".to_owned());
    }
    *pos = end;
    Ok(String::from_utf8_lossy(&bytes[..len - 1]).into_owned())
}

fn read_optional_counted(data: &[u8], pos: &mut usize) -> Result<Option<String>, String> {
    let len = read_u16(data, pos)? as usize;
    if len == 0 {
        return Ok(None);
    }
    let end = pos
        .checked_add(len)
        .ok_or_else(|| "counted string overflow".to_owned())?;
    let bytes = data
        .get(*pos..end)
        .ok_or_else(|| "truncated counted string".to_owned())?;
    if bytes[len - 1] != 0 {
        return Err("counted string is missing its NUL terminator".to_owned());
    }
    *pos = end;
    Ok(Some(
        String::from_utf8_lossy(&bytes[..len - 1]).into_owned(),
    ))
}

fn expect_marker(data: &[u8], pos: &mut usize, marker: &[u8]) -> Result<(), String> {
    let end = pos
        .checked_add(marker.len())
        .ok_or_else(|| "marker offset overflow".to_owned())?;
    if data.get(*pos..end) != Some(marker) {
        return Err("missing section marker".to_owned());
    }
    *pos = end;
    Ok(())
}

fn write_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn write_counted(out: &mut Vec<u8>, text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    if bytes.contains(&0) {
        return Err("string contains an embedded NUL".to_owned());
    }
    let len = bytes
        .len()
        .checked_add(1)
        .and_then(|value| u16::try_from(value).ok())
        .ok_or_else(|| "string is too long for a counted string".to_owned())?;
    write_u16(out, len);
    out.extend_from_slice(bytes);
    out.push(0);
    Ok(())
}

fn write_optional_counted(out: &mut Vec<u8>, text: Option<&str>) -> Result<(), String> {
    match text {
        Some(text) if !text.is_empty() => write_counted(out, text),
        Some(text) => write_counted(out, text),
        None => {
            write_u16(out, 0);
            Ok(())
        }
    }
}

/// Decode the `QUESTLOG` payload.
pub(crate) fn decode_quest_log(payload: &[u8]) -> Result<super::QuestLog, String> {
    let mut pos = 0usize;
    let count = read_u32(payload, &mut pos)? as usize;
    if count > 100_000 {
        return Err("quest log count is unreasonable".to_owned());
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let id = read_counted(payload, &mut pos)?;
        let title = read_counted(payload, &mut pos)?;
        let body = read_counted(payload, &mut pos)?;
        let field_a = read_u32(payload, &mut pos)?;
        let field_b = read_u32(payload, &mut pos)?;
        entries.push(super::QuestEntry::new(id, title, body, field_a, field_b));
    }
    if pos != payload.len() {
        return Err("trailing bytes in QUESTLOG".to_owned());
    }
    let mut log = super::QuestLog::default();
    for entry in entries {
        log.add(entry);
    }
    Ok(log)
}

/// Encode `quest_log` into the `QUESTLOG` payload layout.
pub(crate) fn encode_quest_log(quest_log: &super::QuestLog) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let count = u32::try_from(quest_log.len()).map_err(|_| "quest count overflow".to_owned())?;
    write_u32(&mut out, count);
    for entry in quest_log.entries() {
        write_counted(&mut out, &entry.id)?;
        write_counted(&mut out, &entry.title)?;
        write_counted(&mut out, &entry.body)?;
        write_u32(&mut out, entry.field_a);
        write_u32(&mut out, entry.field_b);
    }
    Ok(out)
}

/// Decode the `CHAR_MACRO_MAN` payload.
pub(crate) fn decode_macros(payload: &[u8]) -> Result<MacroStore, String> {
    let mut pos = 0usize;
    let count = read_u32(payload, &mut pos)? as usize;
    if count > 10_000 {
        return Err("macro count is unreasonable".to_owned());
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        expect_marker(payload, &mut pos, CHAR_MACRO_START)?;
        let name = read_optional_counted(payload, &mut pos)?;
        let field_a = read_u32(payload, &mut pos)?;
        let field_b = read_u32(payload, &mut pos)?;
        let mut dwords = [0u32; 15];
        for slot in &mut dwords {
            *slot = read_u32(payload, &mut pos)?;
        }
        let byte_start = pos;
        let byte_end = byte_start
            .checked_add(15)
            .ok_or_else(|| "macro bytes offset overflow".to_owned())?;
        let byte_slice = payload
            .get(byte_start..byte_end)
            .ok_or_else(|| "truncated macro bytes".to_owned())?;
        let mut bytes = [0u8; 15];
        bytes.copy_from_slice(byte_slice);
        pos = byte_end;
        let mut words = [0u16; 15];
        for slot in &mut words {
            *slot = read_u16(payload, &mut pos)?;
        }
        expect_marker(payload, &mut pos, CHAR_MACRO_END)?;
        entries.push(MacroEntry {
            name,
            field_a,
            field_b,
            dwords,
            bytes,
            words,
        });
    }
    if pos != payload.len() {
        return Err("trailing bytes in CHAR_MACRO_MAN".to_owned());
    }
    Ok(MacroStore::from_entries(entries))
}

/// Encode `macros` into the `CHAR_MACRO_MAN` payload layout.
pub(crate) fn encode_macros(macros: &MacroStore) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let count = u32::try_from(macros.len()).map_err(|_| "macro count overflow".to_owned())?;
    write_u32(&mut out, count);
    for entry in macros.entries() {
        out.extend_from_slice(CHAR_MACRO_START);
        write_optional_counted(&mut out, entry.name.as_deref())?;
        write_u32(&mut out, entry.field_a);
        write_u32(&mut out, entry.field_b);
        for value in entry.dwords {
            write_u32(&mut out, value);
        }
        out.extend_from_slice(&entry.bytes);
        for value in entry.words {
            write_u16(&mut out, value);
        }
        out.extend_from_slice(CHAR_MACRO_END);
    }
    Ok(out)
}

/// Decode the `HEX_STONE` payload.
pub(crate) fn decode_hex_stones(payload: &[u8]) -> Result<HexStoneStore, String> {
    let mut pos = 0usize;
    let count = read_u32(payload, &mut pos)? as usize;
    if count > 10_000 {
        return Err("hex stone count is unreasonable".to_owned());
    }
    let mut stones = Vec::with_capacity(count);
    for _ in 0..count {
        let name = read_counted(payload, &mut pos)?;
        let element = read_counted(payload, &mut pos)?;
        let coord_x = read_u32(payload, &mut pos)?;
        let coord_y = read_u16(payload, &mut pos)?;
        let state_u16 = read_u16(payload, &mut pos)?;
        let id = read_counted(payload, &mut pos)?;
        let active_flag = read_u32(payload, &mut pos)?;
        let position = read_counted(payload, &mut pos)?;
        stones.push(HexStoneEntry {
            name,
            element,
            coord_x,
            coord_y,
            state_u16,
            id,
            active_flag,
            position,
        });
    }
    if pos != payload.len() {
        return Err("trailing bytes in HEX_STONE".to_owned());
    }
    Ok(HexStoneStore::from_entries(stones))
}

/// Encode `hex_stones` into the `HEX_STONE` payload layout.
pub(crate) fn encode_hex_stones(stones: &HexStoneStore) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let count = u32::try_from(stones.len()).map_err(|_| "hex stone count overflow".to_owned())?;
    write_u32(&mut out, count);
    for stone in stones.entries() {
        write_counted(&mut out, &stone.name)?;
        write_counted(&mut out, &stone.element)?;
        write_u32(&mut out, stone.coord_x);
        write_u16(&mut out, stone.coord_y);
        write_u16(&mut out, stone.state_u16);
        write_counted(&mut out, &stone.id)?;
        write_u32(&mut out, stone.active_flag);
        write_counted(&mut out, &stone.position)?;
    }
    Ok(out)
}

/// Decode the `HEXCOMPLIST` payload.
pub(crate) fn decode_hex_compass(payload: &[u8]) -> Result<HexCompassList, String> {
    let mut pos = 0usize;
    let count = read_u32(payload, &mut pos)? as usize;
    if count > 100_000 {
        return Err("hex compass count is unreasonable".to_owned());
    }
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        expect_marker(payload, &mut pos, HEXCOMP_START)?;
        entries.push(read_counted(payload, &mut pos)?);
        expect_marker(payload, &mut pos, HEXCOMP_END)?;
    }
    if pos != payload.len() {
        return Err("trailing bytes in HEXCOMPLIST".to_owned());
    }
    Ok(HexCompassList::from_entries(entries))
}

/// Encode `hex_compass` into the `HEXCOMPLIST` payload layout.
pub(crate) fn encode_hex_compass(compass: &HexCompassList) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let count =
        u32::try_from(compass.len()).map_err(|_| "hex compass count overflow".to_owned())?;
    write_u32(&mut out, count);
    for entry in compass.entries() {
        out.extend_from_slice(HEXCOMP_START);
        write_counted(&mut out, entry)?;
        out.extend_from_slice(HEXCOMP_END);
    }
    Ok(out)
}

/// Decode the `CHARSET` payload.
pub(crate) fn decode_charsets(payload: &[u8]) -> Result<CharsetTable, String> {
    let mut pos = 0usize;
    let count = read_u32(payload, &mut pos)? as usize;
    if count > 100_000 {
        return Err("charset count is unreasonable".to_owned());
    }
    let mut pairs = Vec::with_capacity(count);
    for _ in 0..count {
        let key = read_counted(payload, &mut pos)?;
        let value = read_counted(payload, &mut pos)?;
        pairs.push((key, value));
    }
    if pos != payload.len() {
        return Err("trailing bytes in CHARSET".to_owned());
    }
    Ok(CharsetTable::from_pairs(pairs))
}

/// Encode `charsets` into the `CHARSET` payload layout.
pub(crate) fn encode_charsets(charsets: &CharsetTable) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let count = u32::try_from(charsets.len()).map_err(|_| "charset count overflow".to_owned())?;
    write_u32(&mut out, count);
    for (key, value) in charsets.pairs() {
        write_counted(&mut out, key)?;
        write_counted(&mut out, value)?;
    }
    Ok(out)
}
