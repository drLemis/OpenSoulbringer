//! Parser and writer for `s_script.sav`.
//!
//! The header, the `CFlags` table (`FLAGS_START`), and the loaded script file
//! list (`SCRIPT_START`) are decoded into typed values. Every other section is
//! structurally validated and preserved byte-for-byte as its payload between
//! the matching start and end markers.

use std::path::Path;

use super::bytes::{Cursor, corrupt, decode_fixed_lossy, write_i16, write_u16, write_u32};
use super::error::SaveError;

const FILE: &str = "s_script.sav";

/// Supported `s_script.sav` format version.
pub const SCRIPT_FORMAT_VERSION: u32 = 3;
/// Engine `CFlags` capacity from `ghidra/notes/vm-runtime.md`.
pub const MAX_SCRIPT_FLAGS: usize = 2000;
/// Number of flag entries in the shipped save's `FLAGS_START` section.
pub const SHIPPED_SCRIPT_FLAG_COUNT: usize = 128;

const GREG_LOGIC_START: &[u8] = b"GREG_LOGIC_START\0";
const FLAGS_START: &[u8] = b"FLAGS_START\0";
const FLAGS_END: &[u8] = b"FLAGS_END\0";
const CHAR_WOBJ_MAN_START: &[u8] = b"CHAR_WOBJ_MAN_START\0";
const CHAR_WOBJ_MAN_END: &[u8] = b"CHAR_WOBJ_MAN_END\0";
const CHARSET_START: &[u8] = b"CHARSET_START\0";
const CHARSET_END: &[u8] = b"CHARSET_END\0";
const CHARINFO_START: &[u8] = b"CHARINFO_START\0";
const CHARINFO_END: &[u8] = b"CHARINFO_END\0";
const CHAR_START: &[u8] = b"CHAR_START\0";
const CHAR_END: &[u8] = b"CHAR_END\0";
const SCRIPT_START: &[u8] = b"SCRIPT_START\0";
const SCRIPT_END: &[u8] = b"SCRIPT_END\0";
const DOORKEY_START: &[u8] = b"DOORKEY_START\0";
const DOORKEY_END: &[u8] = b"DOORKEY_END\0";
const CHAR_PROFMAN_START: &[u8] = b"CHAR_PROFMAN_START\0";
const CHAR_PROFMAN_END: &[u8] = b"CHAR_PROFMAN_END\0";
const CHAR_PROF_START: &[u8] = b"CHAR_PROF_START\0";
const CHAR_PROF_END: &[u8] = b"CHAR_PROF_END\0";
const CHAR_MACRO_MAN_START: &[u8] = b"CHAR_MACRO_MAN_START\0";
const CHAR_MACRO_MAN_END: &[u8] = b"CHAR_MACRO_MAN_END\0";
const CHAR_MACRO_START: &[u8] = b"CHAR_MACRO_START\0";
const CHAR_MACRO_END: &[u8] = b"CHAR_MACRO_END\0";
const QUESTLOG_START: &[u8] = b"QUESTLOG_START\0";
const QUESTLOG_END: &[u8] = b"QUESTLOG_END\0";
const HEX_STONE_START: &[u8] = b"HEX_STONE_START\0";
const HEX_STONE_END: &[u8] = b"HEX_STONE_END\0";
const HEXCOMPLIST_START: &[u8] = b"HEXCOMPLIST_START\0";
const HEXCOMPLIST_END: &[u8] = b"HEXCOMPLIST_END\0";
const HEXCOMP_START: &[u8] = b"HEXCOMP_START\0";
const HEXCOMP_END: &[u8] = b"HEXCOMP_END\0";
const MESSAGEPUMP_START: &[u8] = b"MESSAGEPUMP_START\0";
const MESSAGEPUMP_END: &[u8] = b"MESSAGEPUMP_END\0";
const MESSAGEPUMPNODE_START: &[u8] = b"MESSAGEPUMPNODE_START\0";
const MESSAGEPUMPNODE_END: &[u8] = b"MESSAGEPUMPNODE_END\0";
const CSWAPMODELLIST_START: &[u8] = b"CSWAPMODELLIST_START\0";
const CSWAPMODELLIST_END: &[u8] = b"CSWAPMODELLIST_END\0";
const CSWAPMODEL_START: &[u8] = b"CSWAPMODEL_START\0";
const CSWAPMODEL_END: &[u8] = b"CSWAPMODEL_END\0";
const GREG_LOGIC_END: &[u8] = b"GREG_LOGIC_END\0";

/// One `CFlags` entry (name and signed 16-bit value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptFlag {
    pub name: String,
    pub value: i16,
}

impl ScriptFlag {
    pub fn new(name: &str, value: i16) -> Self {
        Self {
            name: name.to_owned(),
            value,
        }
    }
}

/// Parsed `GREG_LOGIC_START` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptHeader {
    pub version: u32,
    /// Unused/reserved dword at header `+0x15` (`DAT_01E786A0`).
    pub unknown: u32,
    /// Seven saved timer deltas (`counter - timeGetTime()`).
    pub timer_deltas: [i32; 7],
    /// Six timer atom flags (`TENTHSEC` .. `ONEMIN`).
    pub timer_atoms: [u32; 6],
    /// Stage/player script name (`PCstage1` in the retail save).
    pub player_script: String,
    /// Nonzero when a current script file follows.
    pub script_flag: u32,
    /// Current script file (`eriv.s` in the retail save), present when
    /// `script_flag` is nonzero.
    pub current_script: Option<String>,
}

impl Default for ScriptHeader {
    fn default() -> Self {
        Self {
            version: SCRIPT_FORMAT_VERSION,
            unknown: 0,
            timer_deltas: [0; 7],
            timer_atoms: [0; 6],
            player_script: String::new(),
            script_flag: 0,
            current_script: None,
        }
    }
}

impl ScriptHeader {
    /// Set the current script file and update the presence flag.
    pub fn set_current_script(&mut self, name: Option<&str>) {
        self.current_script = name.map(str::to_owned);
        self.script_flag = if name.is_some() { 1 } else { 0 };
    }
}

/// One `DOORKEY` entry: a door id and the key object id added to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoorKeyEntry {
    pub door: String,
    pub key: String,
}

impl DoorKeyEntry {
    pub fn new(door: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            door: door.into(),
            key: key.into(),
        }
    }
}

/// Opaque payloads of the script sections that are validated but not decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptOpaqueSections {
    /// `CHAR_WOBJ_MAN` payload (between its markers).
    pub char_wobj_man: Vec<u8>,
    /// `CHARSET` payload.
    pub charset: Vec<u8>,
    /// `CHARINFO` payload (including `CHAR_START`/`CHAR_END` markers).
    pub char_info: Vec<u8>,
    /// `DOORKEY` payload.
    pub door_keys: Vec<u8>,
    /// `CHAR_PROFMAN` payload.
    pub char_profman: Vec<u8>,
    /// `CHAR_MACRO_MAN` payload.
    pub char_macros: Vec<u8>,
    /// `QUESTLOG` payload.
    pub questlog: Vec<u8>,
    /// `HEX_STONE` payload.
    pub hex_stones: Vec<u8>,
    /// `HEXCOMPLIST` payload.
    pub hex_comp_list: Vec<u8>,
    /// `MESSAGEPUMP` payload.
    pub message_pump: Vec<u8>,
    /// `CSWAPMODELLIST` payload.
    pub cswap_model_list: Vec<u8>,
}

impl Default for ScriptOpaqueSections {
    fn default() -> Self {
        Self {
            char_wobj_man: vec![0; 4],
            charset: vec![0; 4],
            char_info: vec![0; 2],
            door_keys: vec![0; 2],
            char_profman: vec![0; 4],
            char_macros: vec![0; 4],
            questlog: vec![0; 4],
            hex_stones: vec![0; 4],
            hex_comp_list: vec![0; 4],
            message_pump: vec![1, 0, 0, 0, 0, 0, 0, 0],
            cswap_model_list: vec![0; 4],
        }
    }
}

/// Parsed `s_script.sav`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptSave {
    pub header: ScriptHeader,
    pub flags: Vec<ScriptFlag>,
    pub script_files: Vec<String>,
    pub opaque: ScriptOpaqueSections,
}

impl ScriptSave {
    pub fn empty() -> Self {
        Self {
            header: ScriptHeader::default(),
            flags: Vec::new(),
            script_files: Vec::new(),
            opaque: ScriptOpaqueSections::default(),
        }
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, SaveError> {
        parse_script_save(bytes)
    }

    pub fn read(path: &Path) -> Result<Self, SaveError> {
        read_script_save(path)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        write_script_save_bytes(self)
    }

    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        write_script_save(path, self)
    }

    /// Write `s_script.sav` with explicit hardening options.
    pub fn write_with_options(
        &self,
        path: &Path,
        options: &super::hardening::WriteOptions,
    ) -> Result<(), SaveError> {
        write_script_save_with_options(path, self, options)
    }

    /// Write `s_script.sav` atomically with rolling backups.
    pub fn write_atomic(&self, path: &Path) -> Result<(), SaveError> {
        self.write(path)
    }

    /// Look up a flag value by name (case-insensitive).
    pub fn get_flag(&self, name: &str) -> Option<i16> {
        self.flags
            .iter()
            .find(|flag| flag.name.eq_ignore_ascii_case(name))
            .map(|flag| flag.value)
    }

    /// Update an existing flag by name (case-insensitive), or append it.
    pub fn set_flag(&mut self, name: &str, value: i16) {
        if let Some(flag) = self
            .flags
            .iter_mut()
            .find(|flag| flag.name.eq_ignore_ascii_case(name))
        {
            flag.value = value;
        } else {
            self.flags.push(ScriptFlag::new(name, value));
        }
    }

    /// Remove all flags (the serialized result of `ClearFlags`).
    pub fn clear_flags(&mut self) {
        self.flags.clear();
    }
}

fn skip_counted_string<'a>(cur: &mut Cursor<'a>, what: &str) -> Result<&'a [u8], SaveError> {
    let start = cur.pos;
    let len = cur.u16(what)? as usize;
    if len == 0 {
        return Err(corrupt(
            FILE,
            start,
            format!("zero-length counted string in {what}"),
        ));
    }
    let bytes = cur.take(len, what)?;
    if bytes[len - 1] != 0 {
        return Err(corrupt(
            FILE,
            cur.pos - 1,
            format!("counted string in {what} is missing its NUL terminator"),
        ));
    }
    Ok(bytes)
}

fn skip_optional_counted_string(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let start = cur.pos;
    let len = cur.u16(what)? as usize;
    if len == 0 {
        return Ok(());
    }
    let bytes = cur.take(len, what)?;
    if bytes[len - 1] != 0 {
        return Err(corrupt(
            FILE,
            cur.pos - 1,
            format!("counted string in {what} is missing its NUL terminator"),
        ));
    }
    let _ = start;
    Ok(())
}

fn read_counted_name(cur: &mut Cursor<'_>, what: &str) -> Result<String, SaveError> {
    let bytes = skip_counted_string(cur, what)?;
    Ok(decode_fixed_lossy(&bytes[..bytes.len() - 1]))
}

fn write_counted_string(out: &mut Vec<u8>, text: &str, what: &str) -> Result<(), SaveError> {
    let bytes = text.as_bytes();
    if bytes.contains(&0) {
        return Err(corrupt(FILE, 0, format!("{what} contains an embedded NUL")));
    }
    let len = bytes
        .len()
        .checked_add(1)
        .and_then(|value| u16::try_from(value).ok())
        .ok_or_else(|| corrupt(FILE, 0, format!("{what} is too long")))?;
    write_u16(out, len);
    out.extend_from_slice(bytes);
    out.push(0);
    Ok(())
}

fn expect_counted_nul(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let nul = cur.u8(what)?;
    if nul != 0 {
        return Err(corrupt(
            FILE,
            cur.pos - 1,
            format!("{what} is missing its NUL terminator"),
        ));
    }
    Ok(())
}

fn read_strlen_counted(cur: &mut Cursor<'_>, what: &str) -> Result<String, SaveError> {
    let len = cur.u16(what)? as usize;
    let bytes = cur.take(len, what)?;
    expect_counted_nul(cur, what)?;
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

fn validate_char_wobj(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 14, what)?;
    for _ in 0..count {
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
        cur.u32(what)?;
        cur.u32(what)?;
    }
    Ok(())
}

fn validate_charset(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 6, what)?;
    for _ in 0..count {
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
    }
    Ok(())
}

fn validate_char_info(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u16(what)? as u32;
    let count = cur.check_records(count, 20, what)?;
    for _ in 0..count {
        cur.expect(CHAR_START, "CHAR_START")?;
        let rest = cur
            .bytes
            .get(cur.pos..)
            .ok_or_else(|| corrupt(FILE, cur.pos, "invalid CHARINFO cursor"))?;
        let Some(relative) = rest
            .windows(CHAR_END.len())
            .position(|window| window == CHAR_END)
        else {
            return Err(corrupt(
                FILE,
                cur.pos,
                format!("missing CHAR_END marker in {what}"),
            ));
        };
        cur.take(relative + CHAR_END.len(), "CHARINFO record")?;
    }
    Ok(())
}

fn validate_door_keys(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u16(what)? as u32;
    let count = cur.check_records(count, 6, what)?;
    for _ in 0..count {
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
    }
    Ok(())
}

/// Decode a `DOORKEY` opaque payload into `(door, key)` entries.
pub fn decode_door_keys_payload(payload: &[u8]) -> Result<Vec<DoorKeyEntry>, SaveError> {
    let mut cur = Cursor::new(payload, FILE);
    let count = cur.u16("DOORKEY count")? as u32;
    let count = cur.check_records(count, 6, "DOORKEY entry")?;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let door = read_counted_name(&mut cur, "DOORKEY door name")?;
        let key = read_counted_name(&mut cur, "DOORKEY key name")?;
        entries.push(DoorKeyEntry { door, key });
    }
    if !cur.is_empty() {
        return Err(corrupt(
            FILE,
            cur.pos,
            format!("{} trailing byte(s) in DOORKEY payload", cur.remaining()),
        ));
    }
    Ok(entries)
}

/// Encode `(door, key)` entries into the `DOORKEY` payload layout.
pub fn encode_door_keys_payload(entries: &[DoorKeyEntry]) -> Result<Vec<u8>, SaveError> {
    let count = u16::try_from(entries.len())
        .map_err(|_| corrupt(FILE, 0, "DOORKEY count exceeds 65535 entries"))?;
    let mut out = Vec::new();
    write_u16(&mut out, count);
    for entry in entries {
        write_counted_string(&mut out, &entry.door, "DOORKEY door name")?;
        write_counted_string(&mut out, &entry.key, "DOORKEY key name")?;
    }
    Ok(out)
}

fn validate_char_profman(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 43, what)?;
    for _ in 0..count {
        skip_counted_string(cur, what)?;
        cur.expect(CHAR_PROF_START, "CHAR_PROF_START")?;
        cur.u32(what)?;
        skip_optional_counted_string(cur, what)?;
        cur.u32(what)?;
        cur.expect(CHAR_PROF_END, "CHAR_PROF_END")?;
    }
    Ok(())
}

fn validate_char_macros(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 148, what)?;
    for _ in 0..count {
        cur.expect(CHAR_MACRO_START, "CHAR_MACRO_START")?;
        skip_counted_string(cur, what)?;
        cur.u32(what)?;
        cur.u32(what)?;
        cur.take(60, what)?;
        cur.take(15, what)?;
        cur.take(30, what)?;
        cur.expect(CHAR_MACRO_END, "CHAR_MACRO_END")?;
    }
    Ok(())
}

fn validate_questlog(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 17, what)?;
    for _ in 0..count {
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
        cur.u32(what)?;
        cur.u32(what)?;
    }
    Ok(())
}

fn validate_hex_stones(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 24, what)?;
    for _ in 0..count {
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
        cur.u32(what)?;
        cur.u16(what)?;
        cur.u16(what)?;
        skip_counted_string(cur, what)?;
        cur.u32(what)?;
        skip_counted_string(cur, what)?;
    }
    Ok(())
}

fn validate_hex_comp_list(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 29, what)?;
    for _ in 0..count {
        cur.expect(HEXCOMP_START, "HEXCOMP_START")?;
        skip_counted_string(cur, what)?;
        cur.expect(HEXCOMP_END, "HEXCOMP_END")?;
    }
    Ok(())
}

fn validate_message_pump(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    cur.u32(what)?;
    let count = cur.u32(what)?;
    for _ in 0..count {
        cur.expect(MESSAGEPUMPNODE_START, "MESSAGEPUMPNODE_START")?;
        cur.u32(what)?;
        cur.u32(what)?;
        cur.u32(what)?;
        let chars = cur.u16(what)? as usize;
        let text_len = chars
            .checked_mul(2)
            .and_then(|value| value.checked_add(2))
            .ok_or_else(|| corrupt(FILE, cur.pos, "message-pump string length overflow"))?;
        cur.take(text_len, "MESSAGEPUMP text")?;
        cur.u32(what)?;
        cur.expect(MESSAGEPUMPNODE_END, "MESSAGEPUMPNODE_END")?;
    }
    Ok(())
}

fn validate_cswap_models(cur: &mut Cursor<'_>, what: &str) -> Result<(), SaveError> {
    let count = cur.u32(what)?;
    let count = cur.check_records(count, 38, what)?;
    for _ in 0..count {
        cur.expect(CSWAPMODEL_START, "CSWAPMODEL_START")?;
        skip_counted_string(cur, what)?;
        skip_counted_string(cur, what)?;
        cur.expect(CSWAPMODEL_END, "CSWAPMODEL_END")?;
    }
    Ok(())
}

fn validate_payload(
    payload: &[u8],
    validator: fn(&mut Cursor<'_>, &str) -> Result<(), SaveError>,
    what: &str,
) -> Result<(), SaveError> {
    let mut cur = Cursor::new(payload, FILE);
    validator(&mut cur, what)?;
    if !cur.is_empty() {
        return Err(corrupt(
            FILE,
            cur.pos,
            format!("{} trailing byte(s) in {what} payload", cur.remaining()),
        ));
    }
    Ok(())
}

fn capture_section(
    cur: &mut Cursor<'_>,
    start_marker: &[u8],
    end_marker: &[u8],
    start_name: &str,
    end_name: &str,
    validator: fn(&mut Cursor<'_>, &str) -> Result<(), SaveError>,
    what: &str,
) -> Result<Vec<u8>, SaveError> {
    cur.expect(start_marker, start_name)?;
    let start = cur.pos;
    validator(cur, what)?;
    let payload = cur.slice_from(start)?.to_vec();
    cur.expect(end_marker, end_name)?;
    Ok(payload)
}

/// Parse an `s_script.sav` byte buffer.
pub fn parse_script_save(bytes: &[u8]) -> Result<ScriptSave, SaveError> {
    let mut cur = Cursor::new(bytes, FILE);
    cur.expect(GREG_LOGIC_START, "GREG_LOGIC_START")?;
    let version_offset = cur.pos;
    let version = cur.u32("script version")?;
    if version != SCRIPT_FORMAT_VERSION {
        return Err(SaveError::UnsupportedVersion {
            file: FILE,
            found: version,
            expected: SCRIPT_FORMAT_VERSION,
        });
    }
    let unknown = cur.u32("script header reserved word")?;
    let mut timer_deltas = [0i32; 7];
    for slot in &mut timer_deltas {
        *slot = cur.i32("script timer delta")?;
    }
    let mut timer_atoms = [0u32; 6];
    for slot in &mut timer_atoms {
        *slot = cur.u32("script timer atom")?;
    }
    let player_script = read_strlen_counted(&mut cur, "script stage name")?;
    let script_flag = cur.u32("script presence flag")?;
    let current_script = if script_flag != 0 {
        let offset = cur.pos;
        let raw = cur.array::<32>("current script name")?;
        let name = super::bytes::decode_fixed_cstr(&raw, FILE, offset, "current script name")?;
        Some(name)
    } else {
        None
    };
    let _ = version_offset;

    // FLAGS
    cur.expect(FLAGS_START, "FLAGS_START")?;
    let flag_count_offset = cur.pos;
    let flag_count = cur.u32("FLAGS count")?;
    if flag_count as usize > MAX_SCRIPT_FLAGS {
        return Err(corrupt(
            FILE,
            flag_count_offset,
            format!("FLAGS count {flag_count} exceeds {MAX_SCRIPT_FLAGS}"),
        ));
    }
    let flag_count = cur.check_records(flag_count, 5, "FLAGS entry")?;
    let mut flags = Vec::with_capacity(flag_count);
    for _ in 0..flag_count {
        let name = read_counted_name(&mut cur, "FLAGS entry name")?;
        let value = cur.i16("FLAGS entry value")?;
        flags.push(ScriptFlag { name, value });
    }
    cur.expect(FLAGS_END, "FLAGS_END")?;

    let char_wobj_man = capture_section(
        &mut cur,
        CHAR_WOBJ_MAN_START,
        CHAR_WOBJ_MAN_END,
        "CHAR_WOBJ_MAN_START",
        "CHAR_WOBJ_MAN_END",
        validate_char_wobj,
        "CHAR_WOBJ_MAN",
    )?;
    let charset = capture_section(
        &mut cur,
        CHARSET_START,
        CHARSET_END,
        "CHARSET_START",
        "CHARSET_END",
        validate_charset,
        "CHARSET",
    )?;
    let char_info = capture_section(
        &mut cur,
        CHARINFO_START,
        CHARINFO_END,
        "CHARINFO_START",
        "CHARINFO_END",
        validate_char_info,
        "CHARINFO",
    )?;

    // SCRIPT names
    cur.expect(SCRIPT_START, "SCRIPT_START")?;
    let script_count = cur.u16("SCRIPT count")? as u32;
    let script_count = cur.check_records(script_count, 3, "SCRIPT entry")?;
    let mut script_files = Vec::with_capacity(script_count);
    for _ in 0..script_count {
        script_files.push(read_counted_name(&mut cur, "SCRIPT file name")?);
    }
    cur.expect(SCRIPT_END, "SCRIPT_END")?;

    let door_keys = capture_section(
        &mut cur,
        DOORKEY_START,
        DOORKEY_END,
        "DOORKEY_START",
        "DOORKEY_END",
        validate_door_keys,
        "DOORKEY",
    )?;
    let char_profman = capture_section(
        &mut cur,
        CHAR_PROFMAN_START,
        CHAR_PROFMAN_END,
        "CHAR_PROFMAN_START",
        "CHAR_PROFMAN_END",
        validate_char_profman,
        "CHAR_PROFMAN",
    )?;
    let char_macros = capture_section(
        &mut cur,
        CHAR_MACRO_MAN_START,
        CHAR_MACRO_MAN_END,
        "CHAR_MACRO_MAN_START",
        "CHAR_MACRO_MAN_END",
        validate_char_macros,
        "CHAR_MACRO_MAN",
    )?;
    let questlog = capture_section(
        &mut cur,
        QUESTLOG_START,
        QUESTLOG_END,
        "QUESTLOG_START",
        "QUESTLOG_END",
        validate_questlog,
        "QUESTLOG",
    )?;
    let hex_stones = capture_section(
        &mut cur,
        HEX_STONE_START,
        HEX_STONE_END,
        "HEX_STONE_START",
        "HEX_STONE_END",
        validate_hex_stones,
        "HEX_STONE",
    )?;
    let hex_comp_list = capture_section(
        &mut cur,
        HEXCOMPLIST_START,
        HEXCOMPLIST_END,
        "HEXCOMPLIST_START",
        "HEXCOMPLIST_END",
        validate_hex_comp_list,
        "HEXCOMPLIST",
    )?;
    let message_pump = capture_section(
        &mut cur,
        MESSAGEPUMP_START,
        MESSAGEPUMP_END,
        "MESSAGEPUMP_START",
        "MESSAGEPUMP_END",
        validate_message_pump,
        "MESSAGEPUMP",
    )?;
    let cswap_model_list = capture_section(
        &mut cur,
        CSWAPMODELLIST_START,
        CSWAPMODELLIST_END,
        "CSWAPMODELLIST_START",
        "CSWAPMODELLIST_END",
        validate_cswap_models,
        "CSWAPMODELLIST",
    )?;
    cur.expect(GREG_LOGIC_END, "GREG_LOGIC_END")?;
    if !cur.is_empty() {
        return Err(corrupt(
            FILE,
            cur.pos,
            format!("{} trailing byte(s) after GREG_LOGIC_END", cur.remaining()),
        ));
    }

    Ok(ScriptSave {
        header: ScriptHeader {
            version,
            unknown,
            timer_deltas,
            timer_atoms,
            player_script,
            script_flag,
            current_script,
        },
        flags,
        script_files,
        opaque: ScriptOpaqueSections {
            char_wobj_man,
            charset,
            char_info,
            door_keys,
            char_profman,
            char_macros,
            questlog,
            hex_stones,
            hex_comp_list,
            message_pump,
            cswap_model_list,
        },
    })
}

fn write_script_save_bytes(save: &ScriptSave) -> Result<Vec<u8>, SaveError> {
    if save.header.version != SCRIPT_FORMAT_VERSION {
        return Err(SaveError::UnsupportedVersion {
            file: FILE,
            found: save.header.version,
            expected: SCRIPT_FORMAT_VERSION,
        });
    }
    if save.header.player_script.as_bytes().contains(&0) {
        return Err(corrupt(FILE, 0, "stage name contains an embedded NUL"));
    }
    let mut out = Vec::new();
    out.extend_from_slice(GREG_LOGIC_START);
    write_u32(&mut out, save.header.version);
    write_u32(&mut out, save.header.unknown);
    for value in save.header.timer_deltas {
        write_u32(&mut out, value as u32);
    }
    for value in save.header.timer_atoms {
        write_u32(&mut out, value);
    }
    let stage = save.header.player_script.as_bytes();
    let stage_len =
        u16::try_from(stage.len()).map_err(|_| corrupt(FILE, 0, "stage name is too long"))?;
    write_u16(&mut out, stage_len);
    out.extend_from_slice(stage);
    out.push(0);
    write_u32(&mut out, save.header.script_flag);
    if save.header.script_flag != 0 {
        let Some(current) = save.header.current_script.as_deref() else {
            return Err(corrupt(
                FILE,
                0,
                "script flag is nonzero but current_script is missing",
            ));
        };
        let current_bytes = current.as_bytes();
        if current_bytes.len() >= 32 {
            return Err(corrupt(FILE, 0, "current script name exceeds 31 bytes"));
        }
        if current_bytes.contains(&0) {
            return Err(corrupt(FILE, 0, "current script name contains a NUL"));
        }
        let mut raw = [0u8; 32];
        raw[..current_bytes.len()].copy_from_slice(current_bytes);
        out.extend_from_slice(&raw);
    } else if save.header.current_script.is_some() {
        return Err(corrupt(
            FILE,
            0,
            "current_script is present while the script flag is zero",
        ));
    }

    // FLAGS
    out.extend_from_slice(FLAGS_START);
    if save.flags.len() > MAX_SCRIPT_FLAGS {
        return Err(corrupt(
            FILE,
            0,
            format!(
                "FLAGS count {} exceeds {MAX_SCRIPT_FLAGS}",
                save.flags.len()
            ),
        ));
    }
    let flag_count =
        u32::try_from(save.flags.len()).map_err(|_| corrupt(FILE, 0, "FLAGS count overflow"))?;
    write_u32(&mut out, flag_count);
    for flag in &save.flags {
        write_counted_string(&mut out, &flag.name, "FLAGS entry name")?;
        write_i16(&mut out, flag.value);
    }
    out.extend_from_slice(FLAGS_END);

    write_opaque(
        &mut out,
        CHAR_WOBJ_MAN_START,
        CHAR_WOBJ_MAN_END,
        &save.opaque.char_wobj_man,
        validate_char_wobj,
        "CHAR_WOBJ_MAN",
    )?;
    write_opaque(
        &mut out,
        CHARSET_START,
        CHARSET_END,
        &save.opaque.charset,
        validate_charset,
        "CHARSET",
    )?;
    write_opaque(
        &mut out,
        CHARINFO_START,
        CHARINFO_END,
        &save.opaque.char_info,
        validate_char_info,
        "CHARINFO",
    )?;

    // SCRIPT names
    out.extend_from_slice(SCRIPT_START);
    let script_count = u16::try_from(save.script_files.len())
        .map_err(|_| corrupt(FILE, 0, "SCRIPT file count overflow"))?;
    write_u16(&mut out, script_count);
    for name in &save.script_files {
        write_counted_string(&mut out, name, "SCRIPT file name")?;
    }
    out.extend_from_slice(SCRIPT_END);

    write_opaque(
        &mut out,
        DOORKEY_START,
        DOORKEY_END,
        &save.opaque.door_keys,
        validate_door_keys,
        "DOORKEY",
    )?;
    write_opaque(
        &mut out,
        CHAR_PROFMAN_START,
        CHAR_PROFMAN_END,
        &save.opaque.char_profman,
        validate_char_profman,
        "CHAR_PROFMAN",
    )?;
    write_opaque(
        &mut out,
        CHAR_MACRO_MAN_START,
        CHAR_MACRO_MAN_END,
        &save.opaque.char_macros,
        validate_char_macros,
        "CHAR_MACRO_MAN",
    )?;
    write_opaque(
        &mut out,
        QUESTLOG_START,
        QUESTLOG_END,
        &save.opaque.questlog,
        validate_questlog,
        "QUESTLOG",
    )?;
    write_opaque(
        &mut out,
        HEX_STONE_START,
        HEX_STONE_END,
        &save.opaque.hex_stones,
        validate_hex_stones,
        "HEX_STONE",
    )?;
    write_opaque(
        &mut out,
        HEXCOMPLIST_START,
        HEXCOMPLIST_END,
        &save.opaque.hex_comp_list,
        validate_hex_comp_list,
        "HEXCOMPLIST",
    )?;
    write_opaque(
        &mut out,
        MESSAGEPUMP_START,
        MESSAGEPUMP_END,
        &save.opaque.message_pump,
        validate_message_pump,
        "MESSAGEPUMP",
    )?;
    write_opaque(
        &mut out,
        CSWAPMODELLIST_START,
        CSWAPMODELLIST_END,
        &save.opaque.cswap_model_list,
        validate_cswap_models,
        "CSWAPMODELLIST",
    )?;
    out.extend_from_slice(GREG_LOGIC_END);
    Ok(out)
}

fn write_opaque(
    out: &mut Vec<u8>,
    start_marker: &[u8],
    end_marker: &[u8],
    payload: &[u8],
    validator: fn(&mut Cursor<'_>, &str) -> Result<(), SaveError>,
    what: &str,
) -> Result<(), SaveError> {
    validate_payload(payload, validator, what)?;
    out.extend_from_slice(start_marker);
    out.extend_from_slice(payload);
    out.extend_from_slice(end_marker);
    Ok(())
}

/// Read and parse an `s_script.sav` file.
pub fn read_script_save(path: &Path) -> Result<ScriptSave, SaveError> {
    let bytes = super::read_file(path)?;
    parse_script_save(&bytes)
}

/// Write an `s_script.sav` file with the default hardening policy.
pub fn write_script_save(path: &Path, save: &ScriptSave) -> Result<(), SaveError> {
    write_script_save_with_options(path, save, &super::hardening::WriteOptions::default())
}

/// Write an `s_script.sav` file with explicit hardening options.
pub fn write_script_save_with_options(
    path: &Path,
    save: &ScriptSave,
    options: &super::hardening::WriteOptions,
) -> Result<(), SaveError> {
    let bytes = save.to_bytes()?;
    super::write_file_with_options(path, &bytes, options)
}
