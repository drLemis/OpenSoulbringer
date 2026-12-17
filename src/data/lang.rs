//! Localization data readers. Phase 1.5 owns this module.
//!
//! Supported formats:
//! - `lang.dat`: one selector line `<language-directory> <key-prefix>` (shipped
//!   file: `english e`).
//! - `.uni`: UTF-16LE text resource with BOM and CRLF line endings. Entries
//!   associate a `<letter>_<suffix>` key with a quoted value. Keyed lines can
//!   split the key, speaker text, and opening quote across lines, and edited
//!   localized files can put more than one entry on one line.
//! - `.ppu`: binary index over a paired `.uni`: 8-byte timestamp, `u32` entry
//!   count, then 24-byte records `{ key[8], offset: u32, reserved[8], unused[4] }`.
//!
//! Parsers validate file structure only. One shipped localized `.ppu` file
//! (`i_obj.ppu`) has offsets that do not match its `.uni`, so callers that
//! resolve offsets must bounds-check them against the `.uni` bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use super::{DataError, DataResult, FileSummary};

const PPU_HEADER_LEN: usize = 12;
const PPU_RECORD_LEN: usize = 24;
const PREVIEW_CHARS: usize = 64;

/// Selector parsed from `lang.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LangSelector {
    /// Language directory name under `data/lang`.
    pub language: String,
    /// Single-letter filename/key prefix (for example `e` for `english`).
    pub prefix: String,
}

/// One keyed quoted entry parsed from a `.uni` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniEntry {
    /// Full key including the language prefix, for example `e_una012`.
    pub key: String,
    /// Text inside the quotes. Line breaks in multi-line entries are preserved.
    pub value: String,
    /// 1-based source line where the entry starts.
    pub line: usize,
    /// Byte offset in the file of the first character inside the opening quote.
    pub text_offset: usize,
}

/// Parsed `.uni` text resource.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UniFile {
    /// Number of source lines (a trailing newline does not add an empty line).
    pub lines: usize,
    /// Keyed entries in file order.
    pub entries: Vec<UniEntry>,
    /// Entry counts keyed by the one-letter prefix before the first `_`.
    pub key_prefixes: BTreeMap<String, usize>,
    /// Lines whose trimmed content starts with `//`.
    pub comment_lines: usize,
    /// Non-empty lines outside entries that are headings, notes, or unquoted
    /// keyed translator notes.
    pub unkeyed_lines: usize,
}

impl UniFile {
    /// Look up an exact key including its language prefix.
    pub fn lookup(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| entry.value.as_str())
    }

    /// Look up `<prefix>_<key>`, accepting a trailing underscore in `prefix`.
    pub fn lookup_suffix(&self, prefix: &str, key: &str) -> Option<&str> {
        let prefix = prefix.trim_end_matches('_');
        let full_key = format!("{prefix}_{key}");
        self.lookup(&full_key)
    }

    /// Return the entry whose value starts at `offset`, if any.
    pub fn entry_at_offset(&self, offset: usize) -> Option<&UniEntry> {
        self.entries
            .iter()
            .find(|entry| entry.text_offset == offset)
    }
}

/// One index record from a `.ppu` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PpuEntry {
    /// Six-character key without the language prefix, for example `una012`.
    pub key: String,
    /// Byte offset into the paired `.uni` file, pointing at the first character
    /// inside the entry's opening quote in valid shipped indexes.
    pub offset: u32,
}

/// Parsed `.ppu` index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PpuIndex {
    /// Little-endian 64-bit header value. Values decode as plausible Windows
    /// FILETIME timestamps; exact meaning is not confirmed.
    pub timestamp: u64,
    /// Index records in file order.
    pub entries: Vec<PpuEntry>,
}

impl PpuIndex {
    /// Look up a key without its language prefix.
    pub fn offset_of(&self, key: &str) -> Option<u32> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| entry.offset)
    }
}

/// Parse the selector file bytes.
///
/// The shipped `lang.dat` is `english e\r\n`. Blank lines are ignored. Exactly one
/// non-empty selector line is accepted; whether the game accepts multiple lines is
/// not confirmed.
pub fn parse_lang_dat(bytes: &[u8]) -> Result<LangSelector, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "selector text is not valid UTF-8/ASCII".to_owned())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut selectors = Vec::new();

    for (index, raw_line) in text.split('\n').enumerate() {
        let line_no = index + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let language = fields
            .next()
            .ok_or_else(|| format!("selector line {line_no}: missing language name"))?;
        let prefix = fields
            .next()
            .ok_or_else(|| format!("selector line {line_no}: missing key prefix"))?;
        if fields.next().is_some() {
            return Err(format!(
                "selector line {line_no}: expected '<language> <prefix>' with two fields"
            ));
        }
        if !language
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err(format!(
                "selector line {line_no}: invalid language name '{language}'"
            ));
        }
        if prefix.len() != 1 || !prefix.as_bytes()[0].is_ascii_alphabetic() {
            return Err(format!(
                "selector line {line_no}: key prefix '{prefix}' must be one ASCII letter"
            ));
        }
        selectors.push(LangSelector {
            language: language.to_owned(),
            prefix: prefix.to_owned(),
        });
    }

    match selectors.len() {
        0 => Err("selector file has no selector line".to_owned()),
        1 => Ok(selectors.into_iter().next().expect("one selector")),
        count => Err(format!("expected one selector line, found {count}")),
    }
}

/// Parse a `.uni` file from its raw bytes.
pub fn parse_uni(bytes: &[u8]) -> Result<UniFile, String> {
    if bytes.len() < 2 {
        return Err("missing UTF-16LE BOM (file is shorter than 2 bytes)".to_owned());
    }
    if bytes[0] != 0xFF || bytes[1] != 0xFE {
        return Err(format!(
            "missing UTF-16LE BOM (starts with {:02X} {:02X})",
            bytes[0], bytes[1]
        ));
    }
    if (bytes.len() - 2) % 2 != 0 {
        return Err("odd byte count after UTF-16LE BOM".to_owned());
    }
    let units: Vec<u16> = bytes[2..]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let text = String::from_utf16(&units)
        .map_err(|_| "invalid UTF-16 code unit sequence (unpaired surrogate)".to_owned())?;
    parse_uni_text(&text)
}

struct PendingHeader {
    key: String,
    line: usize,
    preamble_lines: usize,
}

fn parse_uni_text(text: &str) -> Result<UniFile, String> {
    let mut uni = UniFile::default();
    let mut units_before_line = 0usize;
    let mut header: Option<PendingHeader> = None;
    let mut in_value: Option<usize> = None;
    let mut unkeyed_quote = false;

    for segment in text.split_inclusive('\n') {
        let (content, newline) = split_line(segment);
        uni.lines += 1;
        let line_no = uni.lines;
        let line_units = segment.encode_utf16().count();

        let started_in_value = in_value.is_some();
        let mut had_key_on_line = false;
        let mut had_entry_touch = false;
        let mut had_comment = false;
        let mut pos = 0usize;

        while pos < content.len() {
            if let Some(entry_index) = in_value {
                if let Some(relative) = content[pos..].find('"') {
                    let close = pos + relative;
                    uni.entries[entry_index]
                        .value
                        .push_str(&content[pos..close]);
                    in_value = None;
                    had_entry_touch = true;
                    pos = close + 1;
                } else {
                    uni.entries[entry_index].value.push_str(&content[pos..]);
                    pos = content.len();
                }
                continue;
            }
            if unkeyed_quote {
                if let Some(relative) = content[pos..].find('"') {
                    pos += relative + 1;
                    unkeyed_quote = false;
                } else {
                    pos = content.len();
                }
                continue;
            }

            if content[pos..].starts_with("//") {
                had_comment = true;
                if let Some(pending) = header.take() {
                    uni.unkeyed_lines += 1 + pending.preamble_lines;
                }
                if content[..pos].trim().is_empty() && !started_in_value && !had_entry_touch {
                    uni.comment_lines += 1;
                }
                break;
            }

            let ch = content[pos..].chars().next().expect("char at boundary");
            if ch == '"' {
                if let Some(pending) = header.take() {
                    let units_through_quote = content[..pos + 1].encode_utf16().count();
                    let text_offset = 2 + 2 * (units_before_line + units_through_quote);
                    let key = pending.key;
                    *uni.key_prefixes.entry(key[..1].to_owned()).or_insert(0) += 1;
                    let entry_index = uni.entries.len();
                    uni.entries.push(UniEntry {
                        key,
                        value: String::new(),
                        line: pending.line,
                        text_offset,
                    });
                    in_value = Some(entry_index);
                    had_entry_touch = true;
                    pos += 1;
                } else {
                    unkeyed_quote = true;
                    pos += 1;
                }
                continue;
            }

            let at_boundary = if pos == 0 {
                true
            } else {
                content[..pos]
                    .chars()
                    .next_back()
                    .is_some_and(|prev| !(prev.is_ascii_alphanumeric() || prev == '_'))
            };
            if at_boundary && ch.is_ascii_alphabetic() {
                if let Some((token, _rest)) = split_key_token(&content[pos..]) {
                    if let Some(old) = header.take() {
                        uni.unkeyed_lines += 1 + old.preamble_lines;
                    }
                    header = Some(PendingHeader {
                        key: token.to_owned(),
                        line: line_no,
                        preamble_lines: 0,
                    });
                    had_key_on_line = true;
                    pos += token.len();
                    continue;
                }
            }
            pos += ch.len_utf8();
        }

        if let Some(entry_index) = in_value {
            uni.entries[entry_index].value.push_str(newline);
        }

        if started_in_value || had_entry_touch || had_comment {
            // This line belongs to an entry or comment and is not unkeyed text.
        } else if let Some(pending) = header.as_mut() {
            if had_key_on_line || pending.line == line_no {
                // Header line: wait for the quoted value on a later line.
            } else if !content.trim().is_empty() {
                pending.preamble_lines += 1;
            }
        } else if !content.trim().is_empty() {
            uni.unkeyed_lines += 1;
        }

        units_before_line += line_units;
    }

    if let Some(entry_index) = in_value {
        let entry = &uni.entries[entry_index];
        return Err(format!(
            "unterminated quoted value for key '{}' starting at line {}",
            entry.key, entry.line
        ));
    }
    if let Some(pending) = header {
        uni.unkeyed_lines += 1 + pending.preamble_lines;
    }

    Ok(uni)
}

fn split_line(segment: &str) -> (&str, &str) {
    if let Some(no_lf) = segment.strip_suffix('\n') {
        if let Some(no_cr) = no_lf.strip_suffix('\r') {
            (no_cr, "\r\n")
        } else {
            (no_lf, "\n")
        }
    } else {
        (segment, "")
    }
}

fn split_key_token(text: &str) -> Option<(&str, &str)> {
    let mut end = 0usize;
    for (index, ch) in text.char_indices() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let token = &text[..end];
    let rest = &text[end..];
    if let Some(next) = rest.chars().next() {
        if !(next.is_whitespace() || next == '-' || next == '"' || next == ':') {
            return None;
        }
    }
    let mut chars = token.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() || chars.next()? != '_' {
        return None;
    }
    if chars.next().is_none() || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        return None;
    }
    Some((token, rest))
}

/// Parse a `.ppu` index from its raw bytes.
pub fn parse_ppu(bytes: &[u8]) -> Result<PpuIndex, String> {
    if bytes.len() < PPU_HEADER_LEN {
        return Err(format!(
            "ppu header is truncated: need {PPU_HEADER_LEN} bytes, got {}",
            bytes.len()
        ));
    }
    let timestamp = u64::from_le_bytes(bytes[0..8].try_into().expect("8 bytes"));
    let count = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes")) as usize;
    let records_len = count
        .checked_mul(PPU_RECORD_LEN)
        .ok_or_else(|| "ppu entry count overflows record table size".to_owned())?;
    let expected_len = PPU_HEADER_LEN
        .checked_add(records_len)
        .ok_or_else(|| "ppu entry count overflows file size".to_owned())?;
    if bytes.len() != expected_len {
        return Err(format!(
            "ppu size mismatch: header count {count} implies {expected_len} bytes, file has {}",
            bytes.len()
        ));
    }

    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let base = PPU_HEADER_LEN + index * PPU_RECORD_LEN;
        let record = &bytes[base..base + PPU_RECORD_LEN];
        let key_field = &record[0..8];
        let key_len = key_field
            .iter()
            .position(|&byte| byte == 0)
            .ok_or_else(|| format!("ppu record {index}: key field has no NUL terminator"))?;
        if key_len == 0 {
            return Err(format!("ppu record {index}: empty key"));
        }
        if !key_field[..key_len]
            .iter()
            .all(|&byte| (0x21..=0x7E).contains(&byte))
        {
            return Err(format!("ppu record {index}: key is not printable ASCII"));
        }
        let key = std::str::from_utf8(&key_field[..key_len])
            .expect("ASCII bytes are UTF-8")
            .to_owned();
        let offset = u32::from_le_bytes(record[8..12].try_into().expect("4 bytes"));
        entries.push(PpuEntry { key, offset });
    }

    Ok(PpuIndex { timestamp, entries })
}

fn read_bytes(path: &Path) -> DataResult<Vec<u8>> {
    fs::read(path).map_err(|err| DataError::new(path, format!("read failed: {err}")))
}

/// Read and parse a `lang.dat` selector file.
pub fn load_lang_dat(path: &Path) -> DataResult<LangSelector> {
    let bytes = read_bytes(path)?;
    parse_lang_dat(&bytes).map_err(|message| DataError::new(path, message))
}

/// Read and parse a `.uni` text resource.
pub fn load_uni(path: &Path) -> DataResult<UniFile> {
    let bytes = read_bytes(path)?;
    parse_uni(&bytes).map_err(|message| DataError::new(path, message))
}

/// Read and parse a `.ppu` index file.
pub fn load_ppu(path: &Path) -> DataResult<PpuIndex> {
    let bytes = read_bytes(path)?;
    parse_ppu(&bytes).map_err(|message| DataError::new(path, message))
}

/// Build stable summary lines for a `lang.dat` selector.
pub fn lang_selector_summary_lines(selector: &LangSelector) -> FileSummary {
    vec![
        "format: lang-selector".to_owned(),
        "encoding: ASCII".to_owned(),
        "selectors: 1".to_owned(),
        format!("language: {}", selector.language),
        format!("key_prefix: {}", selector.prefix),
    ]
}

/// Build stable summary lines for a `.uni` resource.
pub fn uni_summary_lines(uni: &UniFile) -> FileSummary {
    let mut lines = vec![
        "format: uni-text".to_owned(),
        "encoding: UTF-16LE (BOM)".to_owned(),
        format!("lines: {}", uni.lines),
        format!("entries: {}", uni.entries.len()),
        format!("key_prefixes: {}", format_prefix_counts(&uni.key_prefixes)),
        format!("comment_lines: {}", uni.comment_lines),
        format!("unkeyed_lines: {}", uni.unkeyed_lines),
    ];
    for entry in uni.entries.iter().take(3) {
        lines.push(format!(
            "sample: {} = \"{}\"",
            entry.key,
            preview(&entry.value)
        ));
    }
    lines
}

/// Build stable summary lines for a `.ppu` index.
pub fn ppu_summary_lines(index: &PpuIndex) -> FileSummary {
    let sorted_keys = index
        .entries
        .windows(2)
        .all(|pair| pair[0].key <= pair[1].key);
    let unique_keys: BTreeSet<&str> = index
        .entries
        .iter()
        .map(|entry| entry.key.as_str())
        .collect();
    let duplicate_keys = index.entries.len().saturating_sub(unique_keys.len());
    let max_offset = index
        .entries
        .iter()
        .map(|entry| entry.offset)
        .max()
        .unwrap_or(0);

    let mut lines = vec![
        "format: ppu-index".to_owned(),
        "encoding: ASCII keys, binary little-endian".to_owned(),
        format!("timestamp_filetime: 0x{:016X}", index.timestamp),
        format!("entries: {}", index.entries.len()),
        format!("record_size: {PPU_RECORD_LEN}"),
        format!("sorted_keys: {}", if sorted_keys { "yes" } else { "no" }),
        format!("duplicate_keys: {duplicate_keys}"),
        format!("max_offset: {max_offset}"),
    ];
    for entry in index.entries.iter().take(3) {
        lines.push(format!("sample: {} @ 0x{:X}", entry.key, entry.offset));
    }
    lines
}

fn format_prefix_counts(prefixes: &BTreeMap<String, usize>) -> String {
    if prefixes.is_empty() {
        "none".to_owned()
    } else {
        prefixes
            .iter()
            .map(|(prefix, count)| format!("{prefix}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn preview(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    let mut truncated = false;
    for _ in 0..PREVIEW_CHARS {
        let Some(ch) = chars.next() else {
            break;
        };
        match ch {
            '\r' => {}
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            other => out.push(other),
        }
    }
    if chars.next().is_some() {
        truncated = true;
    }
    if truncated {
        out.push_str("...");
    }
    out
}

/// Inspect one localization file for the `inspect` command.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if file_name == "lang.dat" {
        let selector = load_lang_dat(path)?;
        Ok(lang_selector_summary_lines(&selector))
    } else if ext == "uni" {
        let uni = load_uni(path)?;
        Ok(uni_summary_lines(&uni))
    } else if ext == "ppu" {
        let index = load_ppu(path)?;
        Ok(ppu_summary_lines(&index))
    } else {
        Err(DataError::new(
            path,
            "unsupported lang file type (expected lang.dat, .uni, or .ppu)",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn utf16le_bom(text: &str) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    fn ppu_bytes(timestamp: u64, records: &[(&str, u32)]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&timestamp.to_le_bytes());
        bytes.extend_from_slice(&(records.len() as u32).to_le_bytes());
        for (key, offset) in records {
            let mut record = [0u8; PPU_RECORD_LEN];
            record[..key.len()].copy_from_slice(key.as_bytes());
            record[8..12].copy_from_slice(&offset.to_le_bytes());
            bytes.extend_from_slice(&record);
        }
        bytes
    }

    fn encode_utf16le(text: &str) -> Vec<u8> {
        text.encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect()
    }

    #[test]
    fn lang_dat_parses_shipped_selector() {
        let selector = parse_lang_dat(b"english e\r\n").expect("valid selector");
        assert_eq!(
            selector,
            LangSelector {
                language: "english".to_owned(),
                prefix: "e".to_owned(),
            }
        );
        let summary = lang_selector_summary_lines(&selector);
        assert!(summary.contains(&"selectors: 1".to_owned()));
        assert!(summary.contains(&"language: english".to_owned()));
        assert!(summary.contains(&"key_prefix: e".to_owned()));
    }

    #[test]
    fn lang_dat_accepts_blank_lines_and_lf() {
        let selector = parse_lang_dat(b"\xef\xbb\xbf\ndutch d\n\n").expect("valid selector");
        assert_eq!(selector.language, "dutch");
        assert_eq!(selector.prefix, "d");
    }

    #[test]
    fn lang_dat_rejects_malformed_input() {
        let cases: [(&[u8], &str); 6] = [
            (b"", "no selector line"),
            (b"english\r\n", "missing key prefix"),
            (b"english ee\r\n", "must be one ASCII letter"),
            (b"english 1\r\n", "must be one ASCII letter"),
            (b"english e extra\r\n", "two fields"),
            (b"english e\ndutch d\n", "expected one selector line"),
        ];
        for (bytes, expected) in cases {
            let err = parse_lang_dat(bytes).expect_err("malformed selector must fail");
            assert!(
                err.contains(expected),
                "error '{err}' should contain '{expected}'"
            );
        }
        let err = parse_lang_dat(&[0xFF, 0xFE]).expect_err("non-UTF-8 selector must fail");
        assert!(err.contains("not valid UTF-8"));
    }

    #[test]
    fn uni_parses_entries_comments_headings_and_offsets() {
        let text = concat!(
            "HEADING LINE\r\n",
            "\r\n",
            "// comment\r\n",
            "e_una012 - \"Leather Boots\"\r\n",
            "e_ude999 - \"*\"\t\t// inline comment\r\n",
            "e_ad0001 - Arad Dhom Vo: \"Hello\"\r\n",
            "e_pan004 \"Strength\"\r\n",
            "e_noquote - Translator note\r\n",
        );
        let bytes = utf16le_bom(text);
        let uni = parse_uni(&bytes).expect("valid uni");

        assert_eq!(uni.lines, 8);
        assert_eq!(uni.entries.len(), 4);
        assert_eq!(uni.entries[0].key, "e_una012");
        assert_eq!(uni.entries[0].value, "Leather Boots");
        assert_eq!(uni.entries[0].line, 4);
        assert_eq!(uni.entries[1].value, "*");
        assert_eq!(uni.entries[2].value, "Hello");
        assert_eq!(uni.entries[3].key, "e_pan004");
        assert_eq!(uni.entries[3].value, "Strength");
        assert_eq!(uni.key_prefixes.get("e"), Some(&4));
        assert_eq!(uni.comment_lines, 1);
        assert_eq!(uni.unkeyed_lines, 2);

        let expected_text_offset = 2 + 2 * text[..text.find("Leather Boots").unwrap()]
            .encode_utf16()
            .count();
        assert_eq!(uni.entries[0].text_offset, expected_text_offset);
        assert_eq!(
            &bytes[expected_text_offset
                ..expected_text_offset + encode_utf16le("Leather Boots").len()],
            encode_utf16le("Leather Boots").as_slice()
        );
        assert_eq!(uni.lookup("e_una012"), Some("Leather Boots"));
        assert_eq!(uni.lookup_suffix("e", "una012"), Some("Leather Boots"));
        assert_eq!(
            uni.entry_at_offset(expected_text_offset)
                .map(|entry| entry.key.as_str()),
            Some("e_una012")
        );

        let summary = uni_summary_lines(&uni);
        assert!(summary.contains(&"encoding: UTF-16LE (BOM)".to_owned()));
        assert!(summary.contains(&"entries: 4".to_owned()));
        assert!(summary.contains(&"key_prefixes: e=4".to_owned()));
        assert!(summary.contains(&"comment_lines: 1".to_owned()));
        assert!(summary.contains(&"unkeyed_lines: 2".to_owned()));
        assert!(summary.contains(&"sample: e_una012 = \"Leather Boots\"".to_owned()));
        assert!(!summary.iter().any(|line| line.contains("e_noquote")));
    }

    #[test]
    fn uni_parses_colon_keys_and_split_header_entries() {
        let text = concat!(
            "e_faf204: \"Corn supply\"\r\n",
            "e_eplog0 - Epilogue Heading\r\n",
            "\"Epilogue\"\r\n",
            "e_el007a\r\n",
            " Elric\r\n",
            "\"Manuscript\"\r\n",
            "e_note - Unquoted note\r\n",
            "e_real - \"Real\"\r\n",
        );
        let bytes = utf16le_bom(text);
        let uni = parse_uni(&bytes).expect("valid split entries");

        assert_eq!(
            uni.entries
                .iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            vec!["e_faf204", "e_eplog0", "e_el007a", "e_real"]
        );
        assert_eq!(uni.entries[0].value, "Corn supply");
        assert_eq!(uni.entries[1].value, "Epilogue");
        assert_eq!(uni.entries[1].line, 2);
        assert_eq!(uni.entries[2].value, "Manuscript");
        assert_eq!(uni.entries[2].line, 4);
        assert_eq!(uni.key_prefixes.get("e"), Some(&4));
        assert_eq!(uni.unkeyed_lines, 1);

        for (entry, needle) in [
            (&uni.entries[1], "Epilogue"),
            (&uni.entries[2], "Manuscript"),
        ] {
            let encoded = encode_utf16le(needle);
            let offset = entry.text_offset;
            assert_eq!(&bytes[offset..offset + encoded.len()], encoded.as_slice());
        }
    }

    #[test]
    fn uni_handles_multiple_entries_per_line_and_trailing_headers() {
        let text = concat!(
            "e_one - \"First\" f_two - \"Deux\"\r\n",
            "e_three - Speaker:\r\n",
            "\"English text\" d_four - Speaker:\r\n",
            "\"Dutch text\"\r\n",
            "e_five - Speaker: (stage)\r\n",
            "Stage direction\r\n",
            "\"Final\"\r\n",
        );
        let bytes = utf16le_bom(text);
        let uni = parse_uni(&bytes).expect("valid concatenated entries");

        assert_eq!(uni.entries.len(), 5);
        assert_eq!(
            uni.entries
                .iter()
                .map(|entry| (entry.key.as_str(), entry.value.as_str(), entry.line))
                .collect::<Vec<_>>(),
            vec![
                ("e_one", "First", 1),
                ("f_two", "Deux", 1),
                ("e_three", "English text", 2),
                ("d_four", "Dutch text", 3),
                ("e_five", "Final", 5),
            ]
        );
        assert_eq!(uni.key_prefixes.get("e"), Some(&3));
        assert_eq!(uni.key_prefixes.get("f"), Some(&1));
        assert_eq!(uni.key_prefixes.get("d"), Some(&1));
        assert_eq!(uni.unkeyed_lines, 0);

        let dutch = encode_utf16le("Dutch text");
        let offset = uni.entries[3].text_offset;
        assert_eq!(&bytes[offset..offset + dutch.len()], dutch.as_slice());
    }

    #[test]
    fn uni_handles_multiline_values_and_multiple_prefixes() {
        let text = concat!(
            "e_det001 - \"Day four.  \r\n",
            "\r\n",
            "Credo.\"\r\n",
            "e_after - \"ok\"\r\n",
            "d_ad0001 - Speaker: \"Bonjour\"\r\n",
            "e_At0001 - \"Case key\"\r\n",
        );
        let uni = parse_uni(&utf16le_bom(text)).expect("valid multi-line uni");

        assert_eq!(uni.entries.len(), 4);
        assert_eq!(uni.entries[0].value, "Day four.  \r\n\r\nCredo.");
        assert_eq!(uni.entries[1].value, "ok");
        assert_eq!(uni.entries[2].key, "d_ad0001");
        assert_eq!(uni.entries[2].value, "Bonjour");
        assert_eq!(uni.entries[3].key, "e_At0001");
        assert_eq!(uni.key_prefixes.get("e"), Some(&3));
        assert_eq!(uni.key_prefixes.get("d"), Some(&1));

        let summary = uni_summary_lines(&uni);
        assert!(summary.contains(&"key_prefixes: d=1, e=3".to_owned()));
        assert!(summary.contains(&"sample: e_det001 = \"Day four.  \\n\\nCredo.\"".to_owned()));
    }

    #[test]
    fn uni_rejects_malformed_input() {
        let err = parse_uni(b"e_x - \"y\"").expect_err("missing BOM must fail");
        assert!(err.contains("missing UTF-16LE BOM"), "error: {err}");

        let err = parse_uni(&[0xFF, 0xFE, 0x65]).expect_err("odd byte count must fail");
        assert!(err.contains("odd byte count"), "error: {err}");

        let lone_surrogate = [0xFF_u8, 0xFE, 0x00, 0xD8];
        let err = parse_uni(&lone_surrogate).expect_err("lone surrogate must fail");
        assert!(err.contains("invalid UTF-16"), "error: {err}");

        let err = parse_uni(&utf16le_bom("e_x - \"oops\r\n")).expect_err("open quote must fail");
        assert!(err.contains("unterminated quoted value"), "error: {err}");
        assert!(err.contains("e_x"), "error: {err}");

        let err = parse_uni(&[0xFF]).expect_err("short BOM must fail");
        assert!(err.contains("missing UTF-16LE BOM"), "error: {err}");
    }

    #[test]
    fn ppu_parses_records_and_ignores_padding_bytes() {
        let mut bytes = ppu_bytes(
            0x01DD_8DEE_1BAF_97B6,
            &[("tl0000", 26), ("tl0001", 90), ("tl0007", 146)],
        );
        // Reproduce non-English padding: byte 7 is 0xCD and the trailing u32 is
        // 0xCDCDCDCD. Only key, offset, and structural size are significant.
        for index in 0..3 {
            let base = PPU_HEADER_LEN + index * PPU_RECORD_LEN;
            bytes[base + 7] = 0xCD;
            bytes[base + 20..base + 24].copy_from_slice(&0xCDCD_CDCDu32.to_le_bytes());
        }
        let index = parse_ppu(&bytes).expect("valid ppu");

        assert_eq!(index.timestamp, 0x01DD_8DEE_1BAF_97B6);
        assert_eq!(index.entries.len(), 3);
        assert_eq!(index.entries[0].key, "tl0000");
        assert_eq!(index.entries[0].offset, 26);
        assert_eq!(index.offset_of("tl0007"), Some(146));
        assert_eq!(index.offset_of("missing"), None);

        let summary = ppu_summary_lines(&index);
        assert!(summary.contains(&"format: ppu-index".to_owned()));
        assert!(summary.contains(&"encoding: ASCII keys, binary little-endian".to_owned()));
        assert!(summary.contains(&"timestamp_filetime: 0x01DD8DEE1BAF97B6".to_owned()));
        assert!(summary.contains(&"entries: 3".to_owned()));
        assert!(summary.contains(&"record_size: 24".to_owned()));
        assert!(summary.contains(&"sorted_keys: yes".to_owned()));
        assert!(summary.contains(&"duplicate_keys: 0".to_owned()));
        assert!(summary.contains(&"max_offset: 146".to_owned()));
        assert!(summary.contains(&"sample: tl0000 @ 0x1A".to_owned()));
    }

    #[test]
    fn ppu_summary_reports_unsorted_and_duplicate_keys() {
        let index =
            parse_ppu(&ppu_bytes(0, &[("b", 1), ("a", 2), ("a", 3)])).expect("valid structurally");
        let summary = ppu_summary_lines(&index);
        assert!(summary.contains(&"sorted_keys: no".to_owned()));
        assert!(summary.contains(&"duplicate_keys: 1".to_owned()));
        assert!(summary.contains(&"entries: 3".to_owned()));
    }

    #[test]
    fn ppu_rejects_malformed_input() {
        let err = parse_ppu(&[0u8; 11]).expect_err("truncated header must fail");
        assert!(err.contains("header is truncated"), "error: {err}");

        let mut count_mismatch = vec![0u8; PPU_HEADER_LEN];
        count_mismatch[8..12].copy_from_slice(&2u32.to_le_bytes());
        let err = parse_ppu(&count_mismatch).expect_err("count mismatch must fail");
        assert!(err.contains("size mismatch"), "error: {err}");

        let mut trailing = ppu_bytes(0, &[("aa", 1)]);
        trailing.push(0);
        let err = parse_ppu(&trailing).expect_err("trailing byte must fail");
        assert!(err.contains("size mismatch"), "error: {err}");

        let mut no_nul = ppu_bytes(0, &[("abcdefgh", 1)]);
        // Fill the whole 8-byte key field with printable bytes, removing the NUL.
        no_nul[12..20].copy_from_slice(b"abcdefgh");
        let err = parse_ppu(&no_nul).expect_err("unterminated key must fail");
        assert!(err.contains("no NUL terminator"), "error: {err}");

        let err = parse_ppu(&ppu_bytes(0, &[("", 1)])).expect_err("empty key must fail");
        assert!(err.contains("empty key"), "error: {err}");

        let mut bad_key = ppu_bytes(0, &[("ab", 1)]);
        bad_key[12] = 0x01;
        let err = parse_ppu(&bad_key).expect_err("control byte key must fail");
        assert!(err.contains("not printable ASCII"), "error: {err}");

        let mut huge_count = vec![0u8; PPU_HEADER_LEN];
        huge_count[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        let err = parse_ppu(&huge_count).expect_err("huge count must fail cleanly");
        assert!(
            err.contains("size mismatch") || err.contains("overflows"),
            "error: {err}"
        );
    }

    #[test]
    fn inspect_file_dispatches_and_omits_paths_from_summary() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "opensoulbringer-lang-test-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");

        let selector_path = dir.join("lang.dat");
        let uni_path = dir.join("e_tnames.uni");
        let ppu_path = dir.join("e_tnames.ppu");
        fs::write(&selector_path, b"english e\r\n").expect("write lang.dat");
        fs::write(&uni_path, utf16le_bom("e_tl0000 - \"Tomb of Alvaris\"\r\n")).expect("write uni");
        fs::write(&ppu_path, ppu_bytes(42, &[("tl0000", 26)])).expect("write ppu");

        let selector_summary = inspect_file(&selector_path).expect("inspect lang.dat");
        let uni_summary = inspect_file(&uni_path).expect("inspect uni");
        let ppu_summary = inspect_file(&ppu_path).expect("inspect ppu");

        let path_text = dir.to_string_lossy();
        for summary in [&selector_summary, &uni_summary, &ppu_summary] {
            for line in summary {
                assert!(
                    !line.contains(&*path_text),
                    "summary line must not contain the file path: {line}"
                );
            }
        }
        assert!(selector_summary.contains(&"language: english".to_owned()));
        assert!(uni_summary.contains(&"entries: 1".to_owned()));
        assert!(uni_summary.contains(&"sample: e_tl0000 = \"Tomb of Alvaris\"".to_owned()));
        assert!(ppu_summary.contains(&"entries: 1".to_owned()));

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn inspect_file_rejects_unsupported_extension_and_missing_file() {
        let missing = Path::new("definitely-missing-lang-file.uni");
        let err = inspect_file(missing).expect_err("missing file must fail");
        assert!(err.message.contains("read failed"));

        let err = inspect_file(Path::new("definitely-missing-lang-file.txt"))
            .expect_err("unsupported extension must fail");
        assert!(err.message.contains("unsupported lang file type"));
    }
}
