//! Dedicated QoL quicksave slot (`save/save-quick`) and sidecar metadata.
//!
//! The native bundle layout is identical to an original slot (`s_main.sav`,
//! `s_script.sav`, `s_ai.sav`). Quicksave never writes `save.dat` or any
//! original slot directory (`save-2`, `save-1`, `save0`..`save4`). The
//! sidecar `quicksave.json` stores display/context metadata only.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::bytes::corrupt;
use super::error::SaveError;
use super::hardening::WriteOptions;
use super::paths::{QUICKSAVE_SLOT, quicksave_metadata_path, quicksave_paths};
use super::{SaveData, SavePaths, read_save_files_from_paths, write_save_files_to_paths};

const METADATA_FILE: &str = "quicksave.json";

/// Sidecar metadata written next to a quicksave bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickSaveMetadata {
    /// Unix timestamp in seconds when the quicksave was written.
    pub timestamp: u64,
    /// Active area/level name, for example `eriv`.
    pub area: String,
    /// Active world-map file name, for example `east.map`.
    pub map: String,
    /// Session tick count at save time.
    pub tick: u64,
    /// Session RNG seed.
    pub seed: u64,
    /// OpenSoulbringer package version that wrote the quicksave.
    pub app_version: String,
}

impl QuickSaveMetadata {
    pub fn new(
        timestamp: u64,
        area: impl Into<String>,
        map: impl Into<String>,
        tick: u64,
        seed: u64,
        app_version: impl Into<String>,
    ) -> Self {
        Self {
            timestamp,
            area: area.into(),
            map: map.into(),
            tick,
            seed,
            app_version: app_version.into(),
        }
    }

    /// Validate metadata values before writing them.
    pub fn validate(&self) -> Result<(), SaveError> {
        if self.app_version.trim().is_empty() {
            return Err(corrupt(METADATA_FILE, 0, "app_version must not be empty"));
        }
        Ok(())
    }

    /// Serialize metadata to pretty JSON with a trailing newline.
    pub fn to_json(&self) -> Result<Vec<u8>, SaveError> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| corrupt(METADATA_FILE, 0, format!("serialize metadata: {error}")))?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Parse and validate metadata JSON bytes.
    pub fn from_json(bytes: &[u8]) -> Result<Self, SaveError> {
        let metadata: Self = serde_json::from_slice(bytes)
            .map_err(|error| corrupt(METADATA_FILE, 0, format!("parse metadata: {error}")))?;
        metadata.validate()?;
        Ok(metadata)
    }
}

/// Bundle returned by [`read_quicksave_bundle`].
#[derive(Debug, Clone, PartialEq)]
pub struct QuickSaveBundle {
    pub save: SaveData,
    /// Sidecar metadata when present; a copied native bundle may omit it.
    pub metadata: Option<QuickSaveMetadata>,
}

/// Write the quicksave bundle and sidecar metadata with explicit options.
pub fn write_quicksave_with_options(
    data_root: &Path,
    save: &SaveData,
    metadata: &QuickSaveMetadata,
    options: &WriteOptions,
) -> Result<SavePaths, SaveError> {
    // Validate and serialize metadata before touching any file.
    let metadata_bytes = metadata.to_json()?;
    let paths = quicksave_paths(data_root);
    write_save_files_to_paths(&paths, save, options)?;
    let metadata_path = quicksave_metadata_path(data_root);
    super::hardening::write_file_with_options(&metadata_path, &metadata_bytes, options)?;
    Ok(paths)
}

/// Write the quicksave bundle and sidecar metadata with default hardening.
pub fn write_quicksave(
    data_root: &Path,
    save: &SaveData,
    metadata: &QuickSaveMetadata,
) -> Result<SavePaths, SaveError> {
    write_quicksave_with_options(data_root, save, metadata, &WriteOptions::default())
}

/// Read and validate the three quicksave slot files.
pub fn read_quicksave_files(data_root: &Path) -> Result<SaveData, SaveError> {
    let paths = quicksave_paths(data_root);
    read_save_files_from_paths(&paths)
}

/// Read and validate the quicksave sidecar metadata.
pub fn read_quicksave_metadata(data_root: &Path) -> Result<QuickSaveMetadata, SaveError> {
    let path = quicksave_metadata_path(data_root);
    let bytes = super::read_file(&path)?;
    QuickSaveMetadata::from_json(&bytes)
}

/// Read the sidecar metadata when the file exists.
pub fn read_quicksave_metadata_if_present(
    data_root: &Path,
) -> Result<Option<QuickSaveMetadata>, SaveError> {
    let path = quicksave_metadata_path(data_root);
    match super::read_file(&path) {
        Ok(bytes) => Ok(Some(QuickSaveMetadata::from_json(&bytes)?)),
        Err(SaveError::MissingFile { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Read and validate the quicksave bundle and optional sidecar metadata.
pub fn read_quicksave_bundle(data_root: &Path) -> Result<QuickSaveBundle, SaveError> {
    let save = read_quicksave_files(data_root)?;
    let metadata = read_quicksave_metadata_if_present(data_root)?;
    Ok(QuickSaveBundle { save, metadata })
}

/// `true` when `slot` is the dedicated quicksave slot id.
pub fn is_quicksave_slot(slot: i32) -> bool {
    slot == QUICKSAVE_SLOT
}
