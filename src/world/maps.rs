//! Parser and resolver for `data/maps.dat`.
//!
//! Real rows have either four or five tab-separated columns:
//!
//! ```text
//! ER<TAB>eriv<TAB><TAB>east.map<TAB>ER_allis_hut_out
//! TP<TAB>tpalace<TAB>tpal.map<TAB>TP_TD
//! ```
//!
//! The five-column form has an optional subfolder column at index 2. It is
//! blank in every retail row, but it is preserved when present.

use std::fs;
use std::path::{Path, PathBuf};

use super::error::WorldError;

/// One resolved row from `data/maps.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEntry {
    /// Short code column (for example `ER` or `TP`).
    pub code: String,
    /// Level/script name and level folder name (for example `eriv`).
    pub level: String,
    /// Optional subfolder column from five-column rows.
    pub subdir: Option<String>,
    /// Map file name from the fourth/fifth column (for example `east.map`).
    pub map_file: String,
    /// Entry teleport/spawn name (for example `ER_allis_hut_out`).
    pub entry_point: String,
}

/// Parsed `data/maps.dat` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapsTable {
    path: PathBuf,
    entries: Vec<MapEntry>,
}

impl MapsTable {
    /// Read and parse `data/maps.dat` under the game root.
    pub fn load(data_root: &Path) -> Result<Self, WorldError> {
        let path = data_root.join("data").join("maps.dat");
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(WorldError::missing(path));
            }
            Err(err) => return Err(WorldError::io(path, format!("cannot read file: {err}"))),
        };
        Self::parse_bytes(&path, &bytes)
    }

    /// Parse `maps.dat` bytes. `path` is used only for error messages.
    pub fn parse_bytes(path: &Path, bytes: &[u8]) -> Result<Self, WorldError> {
        let text = std::str::from_utf8(bytes).map_err(|err| WorldError::InvalidMapsTable {
            path: path.to_path_buf(),
            message: format!("file is not valid UTF-8/ASCII: {err}"),
        })?;
        let mut entries = Vec::new();
        for (index, raw_line) in text.split('\n').enumerate() {
            let line_number = index + 1;
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            if line.trim().is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').map(str::trim).collect();
            let entry = match fields.as_slice() {
                [code, level, map_file, entry_point] => MapEntry {
                    code: (*code).to_owned(),
                    level: (*level).to_owned(),
                    subdir: None,
                    map_file: (*map_file).to_owned(),
                    entry_point: (*entry_point).to_owned(),
                },
                [code, level, subdir, map_file, entry_point] => MapEntry {
                    code: (*code).to_owned(),
                    level: (*level).to_owned(),
                    subdir: if subdir.is_empty() {
                        None
                    } else {
                        Some((*subdir).to_owned())
                    },
                    map_file: (*map_file).to_owned(),
                    entry_point: (*entry_point).to_owned(),
                },
                other => {
                    return Err(WorldError::InvalidMapsTable {
                        path: path.to_path_buf(),
                        message: format!(
                            "line {line_number}: expected 4 or 5 tab-separated columns, found {}",
                            other.len()
                        ),
                    });
                }
            };
            if entry.code.is_empty()
                || entry.level.is_empty()
                || entry.map_file.is_empty()
                || entry.entry_point.is_empty()
            {
                return Err(WorldError::InvalidMapsTable {
                    path: path.to_path_buf(),
                    message: format!(
                        "line {line_number}: code, level, map file, and entry point must not be empty"
                    ),
                });
            }
            entries.push(entry);
        }
        if entries.is_empty() {
            return Err(WorldError::InvalidMapsTable {
                path: path.to_path_buf(),
                message: "table has no map rows".to_owned(),
            });
        }
        Ok(Self {
            path: path.to_path_buf(),
            entries,
        })
    }

    /// Source path used for diagnostics.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// All parsed rows in file order.
    pub fn entries(&self) -> &[MapEntry] {
        &self.entries
    }

    /// Resolve a map identifier case-insensitively by level name or folder
    /// name. Returns `None` when no row matches.
    pub fn resolve(&self, identifier: &str) -> Option<&MapEntry> {
        let wanted = identifier.trim();
        self.entries
            .iter()
            .find(|entry| entry.level.eq_ignore_ascii_case(wanted))
    }

    /// Resolve a map identifier or return [`WorldError::UnknownMap`].
    pub fn resolve_required(&self, identifier: &str) -> Result<&MapEntry, WorldError> {
        self.resolve(identifier)
            .ok_or_else(|| WorldError::UnknownMap {
                identifier: identifier.to_owned(),
            })
    }
}
