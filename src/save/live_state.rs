//! Engine sidecar for live state that the original three save files do not
//! carry: character world positions, facing, per-character profile names, and
//! the player model name.
//!
//! The sidecar is small deterministic JSON (`s_live.json`) stored beside
//! `s_main.sav` in a slot directory. It contains only engine state strings and
//! numbers, never raw asset or save-section bytes. A missing sidecar keeps the
//! legacy start-point reconstruction. A present but invalid sidecar is a hard
//! load error before any live session state changes.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::error::SaveError;
use super::hardening::WriteOptions;

/// File name of the live-state sidecar inside a save slot directory.
pub const LIVE_STATE_FILE_NAME: &str = "s_live.json";
/// Supported live-state sidecar schema version.
pub const LIVE_STATE_SCHEMA_VERSION: u32 = 1;
const MAX_NAME_BYTES: usize = 4096;

/// Saved live state for one character entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCharacterState {
    /// Character script id (`Character.script_id` / `s_main.sav` P name).
    pub name: String,
    /// Character profile name (`Character.profile`).
    pub profile: String,
    /// 24.8 fixed-point world X.
    pub x: u16,
    /// 24.8 fixed-point world Y.
    pub y: u16,
    /// Integer world height Z.
    pub z: i32,
    /// Facing angle in radians.
    pub facing: f32,
}

impl LiveCharacterState {
    pub fn validate(&self) -> Result<(), SaveError> {
        validate_text("character name", &self.name, false)?;
        validate_text("character profile", &self.profile, true)?;
        if !self.facing.is_finite() {
            return Err(SaveError::Corrupt {
                file: LIVE_STATE_FILE_NAME,
                offset: 0,
                message: format!("character {:?} has a non-finite facing angle", self.name),
            });
        }
        Ok(())
    }
}

/// Complete live-state sidecar document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveState {
    /// Schema version, currently [`LIVE_STATE_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Player model chosen by `SetPCModel`, when any.
    #[serde(default)]
    pub player_model: Option<String>,
    /// Character entries in deterministic character-id order on write.
    pub characters: Vec<LiveCharacterState>,
}

impl LiveState {
    pub fn new(player_model: Option<String>, characters: Vec<LiveCharacterState>) -> Self {
        Self {
            schema_version: LIVE_STATE_SCHEMA_VERSION,
            player_model,
            characters,
        }
    }

    /// Validate schema version, field bounds, finite facing values, and unique
    /// case-insensitive character names.
    pub fn validate(&self) -> Result<(), SaveError> {
        if self.schema_version != LIVE_STATE_SCHEMA_VERSION {
            return Err(SaveError::UnsupportedVersion {
                file: LIVE_STATE_FILE_NAME,
                found: self.schema_version,
                expected: LIVE_STATE_SCHEMA_VERSION,
            });
        }
        if let Some(model) = &self.player_model {
            validate_text("player model", model, true)?;
        }
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.characters {
            entry.validate()?;
            let key = entry.name.to_ascii_lowercase();
            if !seen.insert(key) {
                return Err(SaveError::Corrupt {
                    file: LIVE_STATE_FILE_NAME,
                    offset: 0,
                    message: format!("duplicate character {:?} in live-state sidecar", entry.name),
                });
            }
        }
        Ok(())
    }

    /// Serialize deterministic pretty JSON with a trailing newline.
    pub fn to_json(&self) -> Result<Vec<u8>, SaveError> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self).map_err(|error| SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("serialize live-state sidecar: {error}"),
        })?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Parse and validate live-state sidecar JSON bytes.
    pub fn from_json(bytes: &[u8]) -> Result<Self, SaveError> {
        let state: Self = serde_json::from_slice(bytes).map_err(|error| SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("parse live-state sidecar: {error}"),
        })?;
        state.validate()?;
        Ok(state)
    }

    /// Look up one character entry by case-insensitive script id.
    pub fn character(&self, name: &str) -> Option<&LiveCharacterState> {
        self.characters
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }
}

fn validate_text(what: &str, text: &str, allow_empty: bool) -> Result<(), SaveError> {
    if text.len() > MAX_NAME_BYTES {
        return Err(SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("{what} exceeds {MAX_NAME_BYTES} bytes"),
        });
    }
    if text.contains('\0') {
        return Err(SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("{what} contains an embedded NUL"),
        });
    }
    if !allow_empty && text.trim().is_empty() {
        return Err(SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("{what} must not be empty"),
        });
    }
    Ok(())
}

/// Path to `s_live.json` in one slot directory.
pub fn live_state_path(slot_dir: &Path) -> PathBuf {
    slot_dir.join(LIVE_STATE_FILE_NAME)
}

/// Read and validate `s_live.json` when present.
pub fn read_live_state_if_present(slot_dir: &Path) -> Result<Option<LiveState>, SaveError> {
    let path = live_state_path(slot_dir);
    match fs::read(&path) {
        Ok(bytes) => Ok(Some(LiveState::from_json(&bytes)?)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SaveError::Io {
            path,
            message: error.to_string(),
        }),
    }
}

/// Serialize and atomically write `s_live.json` with the supplied options.
pub fn write_live_state_file(
    slot_dir: &Path,
    state: &LiveState,
    options: &WriteOptions,
) -> Result<(), SaveError> {
    let bytes = state.to_json()?;
    super::hardening::write_file_with_options(&live_state_path(slot_dir), &bytes, options)
}

/// Remove `s_live.json` when it exists so a slot saved back to reconstructed
/// baseline state does not keep a stale sidecar.
pub fn remove_live_state_if_present(slot_dir: &Path) -> Result<(), SaveError> {
    let path = live_state_path(slot_dir);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(SaveError::Io {
            path,
            message: error.to_string(),
        }),
    }
}
