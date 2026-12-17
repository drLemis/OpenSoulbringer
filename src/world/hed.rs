//! `.hed` map header parsing and selection.
//!
//! Real headers are short text files:
//!
//! ```text
//! MAP NAME:tpal.map
//! DIMENSIONS: WIDTH:128 HEIGHT:128
//! VER:4
//! ```
//!
//! A level folder can contain more than one `.hed`. In `thard`, `ddoor.hed`
//! is an unused `VER:3` header whose `ddoor.map` does not exist, while
//! `thar.hed` matches `thar.map`. Selection therefore matches the header
//! `MAP NAME` against the row map file and requires the referenced map file to
//! exist.

use std::fs;
use std::path::{Path, PathBuf};

use super::error::WorldError;

/// Parsed `.hed` map header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapHeader {
    pub path: PathBuf,
    pub map_name: String,
    pub width: u32,
    pub height: u32,
    pub version: u32,
}

impl MapHeader {
    /// Parse a `.hed` file from disk.
    pub fn parse_file(path: &Path) -> Result<Self, WorldError> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(WorldError::missing(path));
            }
            Err(err) => return Err(WorldError::io(path, format!("cannot read file: {err}"))),
        };
        let text = String::from_utf8_lossy(&bytes);
        Self::parse_text(path, &text)
    }

    /// Parse `.hed` text.
    pub fn parse_text(path: &Path, text: &str) -> Result<Self, WorldError> {
        let mut map_name: Option<String> = None;
        let mut width: Option<u32> = None;
        let mut height: Option<u32> = None;
        let mut version: Option<u32> = None;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("map name:") {
                let value = line[9..].trim();
                if value.is_empty() {
                    return Err(WorldError::invalid_header(path, "MAP NAME value is empty"));
                }
                map_name = Some(value.to_owned());
            } else if lower.starts_with("dimensions:") {
                let rest = &line[11..];
                for token in rest.split_whitespace() {
                    if let Some((key, value)) = token.split_once(':') {
                        let parsed = parse_u32(path, "DIMENSIONS", value)?;
                        if key.eq_ignore_ascii_case("WIDTH") {
                            width = Some(parsed);
                        } else if key.eq_ignore_ascii_case("HEIGHT") {
                            height = Some(parsed);
                        } else {
                            return Err(WorldError::invalid_header(
                                path,
                                format!("unknown DIMENSIONS key '{key}'"),
                            ));
                        }
                    } else if !token.eq_ignore_ascii_case("WIDTH")
                        && !token.eq_ignore_ascii_case("HEIGHT")
                    {
                        return Err(WorldError::invalid_header(
                            path,
                            format!("malformed DIMENSIONS token '{token}'"),
                        ));
                    }
                }
            } else if lower.starts_with("ver:") {
                let value = line[4..].trim();
                version = Some(parse_u32(path, "VER", value)?);
            } else {
                return Err(WorldError::invalid_header(
                    path,
                    format!("unrecognized header line '{line}'"),
                ));
            }
        }

        let map_name =
            map_name.ok_or_else(|| WorldError::invalid_header(path, "missing MAP NAME line"))?;
        let width = width.ok_or_else(|| WorldError::invalid_header(path, "missing WIDTH"))?;
        let height = height.ok_or_else(|| WorldError::invalid_header(path, "missing HEIGHT"))?;
        let version = version.ok_or_else(|| WorldError::invalid_header(path, "missing VER"))?;
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return Err(WorldError::invalid_header(
                path,
                format!("unsupported map dimensions {width}x{height}"),
            ));
        }
        if width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(56))
            .is_none()
        {
            return Err(WorldError::invalid_header(
                path,
                format!("map dimensions {width}x{height} overflow"),
            ));
        }
        Ok(Self {
            path: path.to_path_buf(),
            map_name,
            width,
            height,
            version,
        })
    }
}

fn parse_u32(path: &Path, field: &str, value: &str) -> Result<u32, WorldError> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(WorldError::invalid_header(
            path,
            format!("invalid integer for {field}: '{value}'"),
        ));
    }
    value.parse::<u32>().map_err(|err| {
        WorldError::invalid_header(
            path,
            format!("integer out of range for {field}: '{value}' ({err})"),
        )
    })
}

/// Find an entry in `dir` whose file name equals `name` case-insensitively.
pub fn find_file_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .is_some_and(|file_name| file_name.eq_ignore_ascii_case(name))
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

/// Resolve the level directory case-insensitively under `data_root/levels`.
pub fn resolve_level_dir(data_root: &Path, level: &str) -> Result<PathBuf, WorldError> {
    let levels_dir = data_root.join("levels");
    let direct = levels_dir.join(level);
    if direct.is_dir() {
        return Ok(direct);
    }
    let entries = fs::read_dir(&levels_dir).map_err(|err| {
        WorldError::io(
            &levels_dir,
            format!("cannot read levels directory for level '{level}': {err}"),
        )
    })?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case(level))
        })
        .collect();
    matches.sort();
    matches
        .into_iter()
        .next()
        .ok_or_else(|| WorldError::missing(direct))
}

/// Choose the `.hed` file in `level_dir` that matches `expected_map_file` and
/// whose `MAP NAME` resolves to an existing file.
pub fn select_header(
    level_dir: &Path,
    expected_map_file: &str,
) -> Result<(MapHeader, PathBuf), WorldError> {
    let entries = fs::read_dir(level_dir)
        .map_err(|err| WorldError::io(level_dir, format!("cannot read level directory: {err}")))?;
    let mut hed_paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("hed"))
        })
        .collect();
    hed_paths.sort();

    let mut parse_errors: Vec<WorldError> = Vec::new();
    let mut candidates: Vec<(MapHeader, PathBuf)> = Vec::new();
    for path in &hed_paths {
        match MapHeader::parse_file(path) {
            Ok(header) => {
                if header.map_name.eq_ignore_ascii_case(expected_map_file) {
                    if let Some(map_path) = find_file_ci(level_dir, &header.map_name) {
                        candidates.push((header, map_path));
                    }
                }
            }
            Err(err) => parse_errors.push(err),
        }
    }

    if candidates.is_empty() {
        if let Some(err) = parse_errors.into_iter().next() {
            return Err(err);
        }
        return Err(WorldError::NoMatchingHeader {
            level: level_dir
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_owned(),
            map_file: expected_map_file.to_owned(),
        });
    }

    candidates.sort_by(|a, b| {
        b.0.version
            .cmp(&a.0.version)
            .then_with(|| a.0.path.cmp(&b.0.path))
    });
    Ok(candidates.remove(0))
}
