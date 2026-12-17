//! `NWOBJ.DAT` object placement reader. Phase 1.3 owns this module.
//!
//! Despite the `.dat` extension, the original file is a CRLF-terminated ASCII
//! text list, not a binary table. See `docs/notes/nwobj.md` for the evidence
//! and the open questions about the unconfirmed fields.
//!
//! Format summary:
//!
//! ```text
//! <declared_count>
//! <item_type> <id> <map> <count> <x> <y> <field6> <field7> <contents_count> <chance>
//! \t<item_type> <id> <count> <chance>
//! ```
//!
//! A line that starts with a space or tab is a contained item and belongs to
//! the most recent top-level object, even if blank lines appear between the
//! contained items. Top-level records are always written without indentation.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{DataError, DataResult, FileSummary};

/// One top-level placed object from `NWOBJ.DAT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldObject {
    /// 1-based physical line number in the source file.
    pub line: usize,
    /// First field: item/object type name. Every observed value occurs in
    /// `obj.dat`.
    pub item_type: String,
    /// Second field: world object identifier. Some identifiers are referenced
    /// by scripts (`Reveal`, `DeleteObjectsInWorldWithID`, `POS-P-<id>`).
    pub id: String,
    /// Third field: map/level name matching a `.s` script and a `maps.dat`
    /// level entry (for example `tpalace`, `jake`, `extras`).
    pub map: String,
    /// Fourth field: stack/quantity count for the placed object.
    pub count: u32,
    /// Fifth field: map coordinate, integer (observed range 694..64105).
    /// Exact world units are not confirmed.
    pub x: u32,
    /// Sixth field: map coordinate, integer (observed range 729..63636).
    /// Exact world units are not confirmed.
    pub y: u32,
    /// Seventh field: unknown. Observed values are 0 or degrees-like values
    /// (150, 155, 160, 182, 200, 210, 220, 300, 350, 360); possibly a facing
    /// angle in degrees, but unconfirmed.
    pub field6: u32,
    /// Eighth field: unknown boolean-like flag (0 or 1). All script `Reveal`
    /// targets have 0, which suggests an initially hidden/inactive state, but
    /// the meaning is not confirmed.
    pub field7: u32,
    /// Ninth field: declared number of following indented contained items.
    /// Always equals `contents.len()` in the validated file.
    pub contents_count: u32,
    /// Tenth field: chance/percentage-like value (observed 10..100).
    /// Semantics are not confirmed.
    pub chance: u32,
    /// Indented contained items that follow this object.
    pub contents: Vec<ContainerItem>,
}

/// One indented contained-item row belonging to a [`WorldObject`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerItem {
    /// 1-based physical line number in the source file.
    pub line: usize,
    /// Item/object type name.
    pub item_type: String,
    /// Item identifier, unique within its container in the observed file.
    pub id: String,
    /// Quantity count for this contained item.
    pub count: u32,
    /// Chance/percentage-like value (observed 10..100). Semantics are not
    /// confirmed.
    pub chance: u32,
}

/// Parsed contents of one `NWOBJ.DAT` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NwObjFile {
    /// Header number on line 1. In the original file this is 609 while there
    /// are 611 top-level records; 609 also equals the number of distinct
    /// `(item_type, id)` pairs among top-level records. The exact meaning is
    /// unconfirmed.
    pub declared_count: u32,
    /// Top-level placed objects in file order.
    pub objects: Vec<WorldObject>,
}

impl NwObjFile {
    /// Number of top-level placed objects.
    pub fn record_count(&self) -> usize {
        self.objects.len()
    }

    /// Total number of contained-item rows across all objects.
    pub fn contained_item_count(&self) -> usize {
        self.objects
            .iter()
            .map(|object| object.contents.len())
            .sum()
    }

    /// Exact-case map spellings and their object counts, sorted by spelling.
    pub fn object_counts_by_map(&self) -> BTreeMap<&str, usize> {
        let mut counts = BTreeMap::new();
        for object in &self.objects {
            *counts.entry(object.map.as_str()).or_insert(0) += 1;
        }
        counts
    }

    /// Return objects whose map name matches case-insensitively. Windows and
    /// the original scripts resolve map names case-insensitively, and the
    /// file contains both `extras` and `EXTRAS`.
    pub fn objects_on_map(&self, map: &str) -> Vec<&WorldObject> {
        self.objects
            .iter()
            .filter(|object| object.map.eq_ignore_ascii_case(map))
            .collect()
    }
}

/// Parse an `NWOBJ.DAT` file from disk.
pub fn parse_file(path: &Path) -> DataResult<NwObjFile> {
    let bytes =
        fs::read(path).map_err(|err| DataError::new(path, format!("cannot read file: {err}")))?;
    parse_bytes(path, &bytes)
}

/// Parse `NWOBJ.DAT` bytes. The `path` value is used only to build errors.
pub fn parse_bytes(path: &Path, bytes: &[u8]) -> DataResult<NwObjFile> {
    for (offset, &byte) in bytes.iter().enumerate() {
        if byte >= 0x80 {
            return Err(DataError::new(
                path,
                format!("non-ASCII byte 0x{byte:02X} at offset {offset}"),
            ));
        }
        if !(byte == b'\t' || byte == b'\r' || byte == b'\n' || (0x20..0x7F).contains(&byte)) {
            return Err(DataError::new(
                path,
                format!("unexpected control byte 0x{byte:02X} at offset {offset}"),
            ));
        }
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|err| DataError::new(path, format!("invalid ASCII/UTF-8 text: {err}")))?;

    parse_text(path, text)
}

fn parse_text(path: &Path, text: &str) -> DataResult<NwObjFile> {
    let mut declared_count: Option<u32> = None;
    let mut objects: Vec<WorldObject> = Vec::new();
    let mut current_parent: Option<usize> = None;

    for (index, raw_line) in text.split('\n').enumerate() {
        let line_number = index + 1;
        let line = match raw_line.strip_suffix('\r') {
            Some(stripped) => stripped,
            None => raw_line,
        };
        if line.contains('\r') {
            return Err(DataError::new(
                path,
                format!("line {line_number}: stray carriage return"),
            ));
        }
        if line.trim().is_empty() {
            // Blank lines are ignored. The original file has a blank line
            // inside a container's child list, so the active parent stays set.
            continue;
        }

        if declared_count.is_none() {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.len() != 1 {
                return Err(DataError::new(
                    path,
                    format!(
                        "line {line_number}: header must be one integer, found {} fields",
                        tokens.len()
                    ),
                ));
            }
            let value = parse_u32(path, line_number, "header", tokens[0])?;
            declared_count = Some(value);
            continue;
        }

        let indented = line.starts_with(' ') || line.starts_with('\t');
        let tokens: Vec<&str> = line.split_whitespace().collect();

        if indented {
            if tokens.len() != 4 {
                return Err(DataError::new(
                    path,
                    format!(
                        "line {line_number}: contained item must have 4 fields, found {}",
                        tokens.len()
                    ),
                ));
            }
            let Some(parent_index) = current_parent else {
                return Err(DataError::new(
                    path,
                    format!("line {line_number}: contained item has no parent object"),
                ));
            };
            let item = ContainerItem {
                line: line_number,
                item_type: tokens[0].to_owned(),
                id: tokens[1].to_owned(),
                count: parse_u32(path, line_number, "contained count", tokens[2])?,
                chance: parse_u32(path, line_number, "contained chance", tokens[3])?,
            };
            objects[parent_index].contents.push(item);
        } else {
            if let Some(parent_index) = current_parent {
                validate_contents_count(path, &objects[parent_index])?;
            }
            if tokens.len() != 10 {
                return Err(DataError::new(
                    path,
                    format!(
                        "line {line_number}: object record must have 10 fields, found {}",
                        tokens.len()
                    ),
                ));
            }
            let object = WorldObject {
                line: line_number,
                item_type: tokens[0].to_owned(),
                id: tokens[1].to_owned(),
                map: tokens[2].to_owned(),
                count: parse_u32(path, line_number, "count", tokens[3])?,
                x: parse_u32(path, line_number, "x", tokens[4])?,
                y: parse_u32(path, line_number, "y", tokens[5])?,
                field6: parse_u32(path, line_number, "field6", tokens[6])?,
                field7: parse_u32(path, line_number, "field7", tokens[7])?,
                contents_count: parse_u32(path, line_number, "contents_count", tokens[8])?,
                chance: parse_u32(path, line_number, "chance", tokens[9])?,
                contents: Vec::new(),
            };
            objects.push(object);
            current_parent = Some(objects.len() - 1);
        }
    }

    let declared_count = declared_count
        .ok_or_else(|| DataError::new(path, "missing header count; file is empty"))?;

    if let Some(parent_index) = current_parent {
        validate_contents_count(path, &objects[parent_index])?;
    }

    Ok(NwObjFile {
        declared_count,
        objects,
    })
}

fn validate_contents_count(path: &Path, object: &WorldObject) -> DataResult<()> {
    let actual = object.contents.len();
    if object.contents_count as usize != actual {
        return Err(DataError::new(
            path,
            format!(
                "line {}: object '{}' declares {} contained items but has {}",
                object.line, object.id, object.contents_count, actual
            ),
        ));
    }
    Ok(())
}

fn parse_u32(path: &Path, line: usize, field: &str, token: &str) -> DataResult<u32> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(DataError::new(
            path,
            format!("line {line}: invalid integer for {field}: '{token}'"),
        ));
    }
    token.parse::<u32>().map_err(|err| {
        DataError::new(
            path,
            format!("line {line}: integer out of range for {field}: '{token}' ({err})"),
        )
    })
}

/// Inspect one `NWOBJ.DAT` file and return stable summary lines without a path.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    let parsed = parse_file(path)?;
    Ok(summarize(&parsed))
}

fn summarize(parsed: &NwObjFile) -> FileSummary {
    let mut lines = Vec::new();
    lines.push("format: text object placement list (CRLF, ASCII)".to_owned());
    lines.push(format!("header: declared_count={}", parsed.declared_count));
    lines.push(format!("records: {}", parsed.record_count()));
    lines.push(format!(
        "contained_items: {}",
        parsed.contained_item_count()
    ));

    let distinct_type_ids: std::collections::BTreeSet<(&str, &str)> = parsed
        .objects
        .iter()
        .map(|object| (object.item_type.as_str(), object.id.as_str()))
        .collect();
    lines.push(format!(
        "distinct_type_id_pairs: {}",
        distinct_type_ids.len()
    ));

    // Group by exact spelling and include contained-item totals per map.
    let mut map_counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for object in &parsed.objects {
        let entry = map_counts.entry(object.map.as_str()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += object.contents.len();
    }
    let casefolded: std::collections::BTreeSet<String> = map_counts
        .keys()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    lines.push(format!(
        "maps_found: {} spellings, {} case-insensitive",
        map_counts.len(),
        casefolded.len()
    ));
    for (map, (objects, contained)) in &map_counts {
        lines.push(format!(
            "map {map}: objects={objects}, contained_items={contained}"
        ));
    }

    for object in parsed.objects.iter().take(3) {
        lines.push(format!(
            "sample_object: line={} type={} id={} map={} count={} x={} y={} field6={} field7={} contents_count={} chance={}",
            object.line,
            object.item_type,
            object.id,
            object.map,
            object.count,
            object.x,
            object.y,
            object.field6,
            object.field7,
            object.contents_count,
            object.chance
        ));
        for item in &object.contents {
            lines.push(format!(
                "sample_contained_item: line={} parent={} type={} id={} count={} chance={}",
                item.line, object.id, item.item_type, item.id, item.count, item.chance
            ));
        }
    }

    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_path() -> PathBuf {
        PathBuf::from("synthetic_nwobj.dat")
    }

    fn sample_text() -> &'static str {
        concat!(
            "3\r\n",
            "gem tiger1 tpalace 2 14069 29191 0 0 0 100\r\n",
            "sack crate1 tpalace 1 17881 21524 200 0 3 100\r\n",
            "\tptn_booze tpal9 1 100\r\n",
            "\tptn_heal_f tpal10 1 100\r\n",
            "\r\n",
            "  ptn_mana_f tpal11 1 100\r\n",
            "gold tpal1 EXTRAS 20 19314 19331 350 1 0 90\r\n",
        )
    }

    #[test]
    fn parses_valid_record_set() {
        let parsed = parse_bytes(&test_path(), sample_text().as_bytes()).expect("valid file");
        assert_eq!(parsed.declared_count, 3);
        assert_eq!(parsed.record_count(), 3);
        assert_eq!(parsed.contained_item_count(), 3);

        let gem = &parsed.objects[0];
        assert_eq!(gem.line, 2);
        assert_eq!(gem.item_type, "gem");
        assert_eq!(gem.id, "tiger1");
        assert_eq!(gem.map, "tpalace");
        assert_eq!((gem.count, gem.x, gem.y), (2, 14069, 29191));
        assert_eq!((gem.field6, gem.field7, gem.chance), (0, 0, 100));
        assert!(gem.contents.is_empty());

        let sack = &parsed.objects[1];
        assert_eq!(sack.id, "crate1");
        assert_eq!(sack.contents_count, 3);
        assert_eq!(sack.contents.len(), 3);
        // Blank line between contained items does not detach the third item.
        assert_eq!(sack.contents[2].line, 7);
        assert_eq!(sack.contents[2].item_type, "ptn_mana_f");
        assert_eq!(sack.contents[2].id, "tpal11");
        assert_eq!((sack.contents[2].count, sack.contents[2].chance), (1, 100));

        let gold = &parsed.objects[2];
        assert_eq!(gold.map, "EXTRAS");
        assert_eq!((gold.field6, gold.field7, gold.chance), (350, 1, 90));

        let on_extras = parsed.objects_on_map("extras");
        assert_eq!(on_extras.len(), 1);
        assert_eq!(on_extras[0].id, "tpal1");
        assert_eq!(
            parsed
                .object_counts_by_map()
                .into_iter()
                .collect::<Vec<_>>(),
            vec![("EXTRAS", 1), ("tpalace", 2)]
        );
    }

    #[test]
    fn summary_has_stable_counts_and_samples() {
        let parsed = parse_bytes(&test_path(), sample_text().as_bytes()).expect("valid file");
        let lines = summarize(&parsed);
        assert!(lines.contains(&"header: declared_count=3".to_owned()));
        assert!(lines.contains(&"records: 3".to_owned()));
        assert!(lines.contains(&"contained_items: 3".to_owned()));
        assert!(
            lines
                .iter()
                .any(|line| line == "map tpalace: objects=2, contained_items=3")
        );
        assert!(
            lines
                .iter()
                .any(|line| line == "map EXTRAS: objects=1, contained_items=0")
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("sample_object: line=2 type=gem id=tiger1 "))
        );
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("sample_contained_item: line=4 parent=crate1 "))
        );
        assert!(
            !lines
                .iter()
                .any(|line| line.contains("synthetic_nwobj.dat"))
        );
    }

    #[test]
    fn rejects_empty_and_bad_header() {
        let path = test_path();
        let err = parse_bytes(&path, b"").expect_err("empty file");
        assert!(err.message.contains("missing header") || err.message.contains("empty"));

        let err = parse_bytes(&path, b"609 extra\r\n").expect_err("two-token header");
        assert!(err.message.contains("header must be one integer"));

        let err = parse_bytes(&path, b"abc\r\n").expect_err("non-numeric header");
        assert!(err.message.contains("invalid integer for header"));
    }

    #[test]
    fn rejects_malformed_records() {
        let path = test_path();

        let too_short = b"1\nshort record here\n";
        let err = parse_bytes(&path, too_short).expect_err("wrong field count");
        assert!(err.message.contains("line 2"));
        assert!(err.message.contains("10 fields"));

        let bad_number = b"1\ngem tiger1 tpalace 2 14069 nope 0 0 0 100\n";
        let err = parse_bytes(&path, bad_number).expect_err("bad integer");
        assert!(err.message.contains("line 2"));
        assert!(err.message.contains("invalid integer for y"));

        let overflow = b"1\ngem tiger1 tpalace 999999999999 14069 29191 0 0 0 100\n";
        let err = parse_bytes(&path, overflow).expect_err("overflow");
        assert!(err.message.contains("integer out of range for count"));

        let orphan_child = b"1\n\tgem child1 1 100\n";
        let err = parse_bytes(&path, orphan_child).expect_err("orphan child");
        assert!(err.message.contains("line 2"));
        assert!(err.message.contains("no parent"));

        let bad_child = b"1\nsack crate1 tpalace 1 1 2 0 0 1 100\n\tptn_booze tpal9\n";
        let err = parse_bytes(&path, bad_child).expect_err("bad child fields");
        assert!(err.message.contains("4 fields"));
    }

    #[test]
    fn rejects_truncated_contents_and_incomplete_last_line() {
        let path = test_path();

        // Declares two contained items but the file ends after the first.
        let truncated = b"1\nsack crate1 tpalace 1 1 2 0 0 2 100\n\tgold g1 1 100\n";
        let err = parse_bytes(&path, truncated).expect_err("short container");
        assert!(err.message.contains("line 2"));
        assert!(err.message.contains("declares 2 contained items but has 1"));

        // Truncated final object line (only 9 fields).
        let cut_record = b"1\ngem tiger1 tpalace 2 14069 29191 0 0 0\n";
        let err = parse_bytes(&path, cut_record).expect_err("cut record");
        assert!(err.message.contains("line 2"));
        assert!(err.message.contains("10 fields, found 9"));

        // Invalid UTF-8 / non-ASCII byte is rejected before parsing.
        let bad_byte = b"1\n\xFF\n";
        let err = parse_bytes(&path, bad_byte).expect_err("non-ASCII");
        assert!(err.message.contains("non-ASCII byte"));
    }

    #[test]
    fn inspect_file_reads_and_reports_summary() {
        let unique = format!("opensoulbringer_nwobj_test_{}.dat", std::process::id());
        let path = std::env::temp_dir().join(unique);
        fs::write(&path, sample_text().as_bytes()).expect("write temp file");
        let lines = inspect_file(&path).expect("inspect temp file");
        let _ = fs::remove_file(&path);
        assert!(lines.contains(&"records: 3".to_owned()));
        assert!(lines.contains(&"maps_found: 2 spellings, 2 case-insensitive".to_owned()));
        assert!(
            !lines
                .iter()
                .any(|line| line.contains("opensoulbringer_nwobj_test"))
        );
    }
}
