//! Dialogue text keys and localized text lookup.
//!
//! Dialogue line IDs and choice text IDs are 6-character ASCII keys such as
//! `as0001` and `tx0003`. The game resolves them through the selected language
//! `Stage1.uni` dictionary. Values are read with [`crate::data::lang`], which
//! discards the unquoted speaker label before the quoted text.
//!
//! A [`TextDictionary`] can be injected into [`super::Dialogue`] for synthetic
//! tests. Missing keys, or an absent dictionary, fall back to the requested key
//! as literal display text.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::data::DataError;
use crate::data::lang::{self, UniFile};

use super::error::DialogueError;

/// Number of characters in a dialogue line ID or choice text key.
pub const KEY_LEN: usize = 6;

/// Return true when `key` is exactly 6 ASCII letters or digits.
pub fn is_valid_key(key: &str) -> bool {
    key.len() == KEY_LEN && key.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(crate) fn validate_key(field: &'static str, value: &str) -> Result<(), DialogueError> {
    if is_valid_key(value) {
        Ok(())
    } else {
        Err(DialogueError::InvalidKey {
            field,
            value: value.to_owned(),
        })
    }
}

/// Strip the optional `<letter>_` language prefix and fold to lowercase.
fn normalize_key(key: &str) -> String {
    let bytes = key.as_bytes();
    let suffix = if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b'_' {
        &key[2..]
    } else {
        key
    };
    suffix.to_ascii_lowercase()
}

/// Localized dialogue text keyed by 6-character case-insensitive suffix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextDictionary {
    entries: BTreeMap<String, String>,
}

impl TextDictionary {
    /// Create an empty dictionary. Lookups then fall back to literal keys.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert one keyed text value. Keys may include a `<letter>_` prefix.
    pub fn insert(&mut self, key: &str, value: impl Into<String>) {
        self.entries.insert(normalize_key(key), value.into());
    }

    /// Build a dictionary from `(key, value)` pairs.
    pub fn from_entries<I, K, V>(entries: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: Into<String>,
    {
        let mut dictionary = Self::new();
        for (key, value) in entries {
            dictionary.insert(key.as_ref(), value);
        }
        dictionary
    }

    /// Build a dictionary from a parsed `.uni` resource.
    ///
    /// Entries with the selected language prefix take priority. Entries with
    /// another single-letter prefix (the English fallback entries present in
    /// localized files) fill keys not defined by the selected prefix. Only the
    /// quoted value text is stored; `.uni` speaker labels are discarded by the
    /// parser in [`crate::data::lang`].
    pub fn from_uni(uni: &UniFile, prefix: &str) -> Self {
        let prefix = prefix.trim_end_matches('_').to_ascii_lowercase();
        let mut dictionary = Self::new();

        for entry in &uni.entries {
            if let Some(suffix) = strip_prefix(&entry.key, &prefix) {
                dictionary
                    .entries
                    .insert(suffix.to_ascii_lowercase(), entry.value.clone());
            }
        }
        for entry in &uni.entries {
            if strip_prefix(&entry.key, &prefix).is_some() {
                continue;
            }
            let lower = entry.key.to_ascii_lowercase();
            let bytes = lower.as_bytes();
            if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b'_' {
                let suffix = &lower[2..];
                dictionary
                    .entries
                    .entry(suffix.to_owned())
                    .or_insert_with(|| entry.value.clone());
            }
        }
        dictionary
    }

    /// Look up a 6-character key (or a key with a `<letter>_` prefix).
    /// Matching is ASCII case-insensitive.
    pub fn lookup(&self, key: &str) -> Option<&str> {
        self.entries.get(&normalize_key(key)).map(String::as_str)
    }

    /// Number of stored entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Return true when no entries are stored.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn strip_prefix<'a>(key: &'a str, prefix_lower: &str) -> Option<&'a str> {
    let bytes = key.as_bytes();
    if bytes.len() < 4 || bytes[1] != b'_' {
        return None;
    }
    let first = key[..1].to_ascii_lowercase();
    if first != prefix_lower {
        return None;
    }
    Some(&key[2..])
}

fn map_data_error(path: PathBuf, err: DataError) -> DialogueError {
    let err_path = if err.path.as_os_str().is_empty() {
        path
    } else {
        err.path
    };
    DialogueError::Data {
        path: err_path,
        message: err.message,
    }
}

/// Find `<file_name>` in `dir` using a case-insensitive file name match.
fn find_case_insensitive(dir: &Path, file_name: &str) -> Result<Option<PathBuf>, DialogueError> {
    let entries = fs::read_dir(dir).map_err(|err| DialogueError::Data {
        path: dir.to_path_buf(),
        message: format!("read failed: {err}"),
    })?;
    let mut matches = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DialogueError::Data {
            path: dir.to_path_buf(),
            message: format!("directory entry failed: {err}"),
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if name.eq_ignore_ascii_case(file_name) {
            matches.push(entry.path());
        }
    }
    matches.sort();
    Ok(matches.into_iter().next())
}

fn find_stage1_uni(dir: &Path, prefix: &str) -> Result<PathBuf, DialogueError> {
    let expected = format!("{prefix}_stage1.uni");
    if let Some(path) = find_case_insensitive(dir, &expected)? {
        return Ok(path);
    }

    // Be tolerant of a resource file named only `Stage1.uni`.
    if let Some(path) = find_case_insensitive(dir, "Stage1.uni")? {
        return Ok(path);
    }

    // Last resort: any `<prefix>_*.uni` containing `stage1` in its name.
    let entries = fs::read_dir(dir).map_err(|err| DialogueError::Data {
        path: dir.to_path_buf(),
        message: format!("read failed: {err}"),
    })?;
    let mut candidates = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DialogueError::Data {
            path: dir.to_path_buf(),
            message: format!("directory entry failed: {err}"),
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".uni") && lower.contains("stage1") {
            candidates.push(entry.path());
        }
    }
    candidates.sort();
    candidates
        .into_iter()
        .next()
        .ok_or_else(|| DialogueError::Data {
            path: dir.to_path_buf(),
            message: format!("localized dialogue resource '{expected}' not found"),
        })
}

/// Parse a Stage 1 `.uni` file into a dictionary for `prefix`.
pub fn load_uni_dictionary(path: &Path, prefix: &str) -> Result<TextDictionary, DialogueError> {
    let uni = lang::load_uni(path).map_err(|err| map_data_error(path.to_path_buf(), err))?;
    Ok(TextDictionary::from_uni(&uni, prefix))
}

/// Load the selected language `Stage1.uni` dictionary from a game root.
///
/// Reads `data/lang.dat` to obtain the language directory and key prefix, then
/// loads `<root>/data/lang/<language>/<prefix>_stage1.uni` through the
/// [`crate::data::lang`] reader. The `.ppu` index is not needed because the
/// parsed `.uni` file already holds every keyed value.
pub fn load_stage1_dictionary(root: &Path) -> Result<TextDictionary, DialogueError> {
    let data_dir = root.join("data");
    let lang_dat_path = data_dir.join("lang.dat");
    let selector =
        lang::load_lang_dat(&lang_dat_path).map_err(|err| map_data_error(lang_dat_path, err))?;
    let language_dir = data_dir.join("lang").join(&selector.language);
    let uni_path = find_stage1_uni(&language_dir, &selector.prefix)?;
    load_uni_dictionary(&uni_path, &selector.prefix)
}
