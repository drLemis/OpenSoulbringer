//! Localized display-text lookup over [`crate::data::lang::UniFile`].
//!
//! A key can be given as a full `.uni` key (`e_opt0ng`) or as the six-character
//! runtime suffix (`opt0ng`). Missing keys, and all keys when no dictionary is
//! loaded, return the literal caller string unchanged.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

use crate::data::lang::{self, UniFile};

use super::TextError;

/// Case-insensitive localization index built from one or more `.uni` files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Localizer {
    entries: BTreeMap<String, String>,
    suffixes: BTreeMap<String, String>,
}

impl Localizer {
    /// Create an empty localizer that returns every key as a literal.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a localizer from one parsed `.uni` resource.
    pub fn from_uni(uni: &UniFile) -> Self {
        let mut localizer = Self::new();
        localizer.merge_uni(uni);
        localizer
    }

    /// Add all entries of `uni`, keeping the first value for duplicate keys and
    /// suffixes.
    pub fn merge_uni(&mut self, uni: &UniFile) -> usize {
        let mut added = 0usize;
        for entry in &uni.entries {
            let full_key = entry.key.to_ascii_lowercase();
            if !self.entries.contains_key(&full_key) {
                self.entries.insert(full_key.clone(), entry.value.clone());
                added += 1;
            }
            if let Some((_, suffix)) = full_key.split_once('_') {
                self.suffixes
                    .entry(suffix.to_owned())
                    .or_insert_with(|| entry.value.clone());
            }
        }
        added
    }

    /// Load a `.uni` file through [`crate::data::lang::load_uni`] and merge it.
    pub fn load_uni(&mut self, path: &Path) -> Result<usize, TextError> {
        let uni = lang::load_uni(path).map_err(|err| {
            TextError::io(
                err.path,
                format!("localization load failed: {}", err.message),
            )
        })?;
        Ok(self.merge_uni(&uni))
    }

    /// Load a `.uni` file when it exists and ignore a missing file.
    pub fn load_optional_uni(&mut self, path: &Path) -> Result<usize, TextError> {
        if !path.is_file() {
            return Ok(0);
        }
        self.load_uni(path)
    }

    /// Look up a key without literal fallback.
    pub fn lookup(&self, key: &str) -> Option<&str> {
        let lower = key.trim().to_ascii_lowercase();
        if let Some(value) = self.entries.get(&lower) {
            return Some(value.as_str());
        }
        if let Some((_, suffix)) = lower.split_once('_') {
            if let Some(value) = self.suffixes.get(suffix) {
                return Some(value.as_str());
            }
        }
        self.suffixes.get(&lower).map(String::as_str)
    }

    /// Resolve `key_or_literal` to a localized value, or return it unchanged
    /// when no entry matches.
    pub fn resolve<'a>(&'a self, key_or_literal: &'a str) -> Cow<'a, str> {
        match self.lookup(key_or_literal) {
            Some(value) => Cow::Borrowed(value),
            None => Cow::Borrowed(key_or_literal),
        }
    }

    /// Resolve `key_or_literal` to an owned string.
    pub fn resolve_owned(&self, key_or_literal: &str) -> String {
        self.lookup(key_or_literal)
            .unwrap_or(key_or_literal)
            .to_owned()
    }

    /// Number of indexed full keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Return true when no entries are indexed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Resolve one key using an optional parsed `.uni` file, falling back to the
/// literal string.
pub fn localize(uni: Option<&UniFile>, key_or_literal: &str) -> String {
    match uni {
        Some(uni) => Localizer::from_uni(uni).resolve_owned(key_or_literal),
        None => key_or_literal.to_owned(),
    }
}

/// Resolve one key using an optional [`Localizer`], falling back to the literal
/// string.
pub fn resolve_text<'a>(localizer: Option<&'a Localizer>, key_or_literal: &'a str) -> Cow<'a, str> {
    match localizer {
        Some(localizer) => localizer.resolve(key_or_literal),
        None => Cow::Borrowed(key_or_literal),
    }
}
