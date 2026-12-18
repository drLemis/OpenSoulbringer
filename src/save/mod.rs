//! Save and load support for Soulbringer.
//!
//! This module implements the Phase 4.7 save format:
//!
//! - [`MainSave`] parses and writes `s_main.sav` sections (`HEADER`, `LASTTELE`,
//!   `*RELEASE*`, `I`/`IMID`, variable-length `P`, `D`, `CAM`, `MISC`, `EM`,
//!   `L`, `MAC`, `MINE`, `LINTER`, `SHOPS`, `AD`).
//! - [`ScriptSave`] parses and writes `s_script.sav` with typed flags and script
//!   names; other sections are validated and preserved as opaque payloads.
//! - [`AiSave`] validates the `s_ai.sav` header/footer and preserves the whole
//!   file as an opaque byte image.
//! - [`SaveDat`] reads and writes the five `save.dat` slot metadata records.
//! - [`SavePaths`] and the slot helpers resolve `save\save<slot>` paths
//!   case-insensitively for the shipped lowercase layout.
//! - [`SaveData`] (alias [`SaveState`]) bundles the three slot files for
//!   `GameSession` integration.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub mod ai_save;
mod bytes;
pub mod error;
pub mod hardening;
pub mod live_state;
pub mod main_save;
pub mod paths;
pub mod quicksave;
pub mod save_dat;
pub mod script_save;

pub use ai_save::{
    AI_FORMAT_CONSTANT, AI_GRID_DATA_OFFSET, AI_GRID_HEIGHT_OFFSET, AI_GRID_WIDTH_OFFSET, AiSave,
    parse_ai_save, read_ai_save, write_ai_save, write_ai_save_with_options,
};
pub use error::SaveError;
pub use hardening::{
    BACKUP_DIR_NAME, DEFAULT_BACKUP_RETENTION, WriteOptions, backup_directory, backup_existing,
    backup_file_path, write_atomic_with, write_file_with_options,
};
pub use live_state::{
    LIVE_STATE_FILE_NAME, LIVE_STATE_SCHEMA_VERSION, LiveCharacterState, LiveState,
    LiveWorldObjectRemoval, LiveWorldState, live_state_path, read_live_state_if_present,
    remove_live_state_if_present, write_live_state_file,
};
pub use main_save::{
    AD_WORD_COUNT, AdSection, CAMERA_BYTES, CameraSection, CharacterRecord, D_RECORD_SIZE,
    DEFAULT_IMID_HEIGHT, DEFAULT_IMID_WIDTH, DoorComponent, DoorRecord, DoorState, EM_RECORD_SIZE,
    EmRecord, EmSection, HEADER_AREA_BYTES, HEADER_WORLD_MAP_BYTES, I_RECORD_SIZE, ImidTable,
    ItemRecord, L_RECORD_SIZE, LGroup, LINTER_BUFFER_SIZE, LINTER_MAX_ENTRIES, LRecord, LSection,
    LastTeleport, LinterSection, MAC_RECORD_A_SIZE, MAC_RECORD_B_SIZE, MAC_RECORDS_A,
    MAC_RECORDS_B, MINE_RECORD_COUNT, MINE_RECORD_SIZE, MacSection, MainSave, MineSection,
    MiscSection, P_BASE_SIZE, RELEASE_BYTES, ReleaseBlock, SHOP_RECORD_SIZE, SHOP_STOCK_CAPACITY,
    SaveHeader, ShopRecord, parse_main_save, read_main_save, write_main_save,
    write_main_save_with_options,
};
pub use paths::{
    QUICKSAVE_DIR_NAME, QUICKSAVE_METADATA_FILE_NAME, QUICKSAVE_SLOT, SavePaths, ai_save_path,
    configured_quicksave_paths, configured_save_dat_path, configured_save_root,
    configured_slot_paths, main_save_path, quicksave_dir, quicksave_metadata_path, quicksave_paths,
    resolve_data_dir, save_dat_path, save_folder, script_save_path, slot_dir, slot_name,
    slot_paths,
};
pub use quicksave::{
    QuickSaveBundle, QuickSaveMetadata, is_quicksave_slot, read_quicksave_bundle,
    read_quicksave_files, read_quicksave_metadata, read_quicksave_metadata_if_present,
    write_quicksave, write_quicksave_with_options,
};
pub use save_dat::{
    SAVE_DAT_RECORD_SIZE, SAVE_DAT_SLOT_COUNT, SLOT_EMPTY, SLOT_NAME_WCHARS, SaveDat, SlotRecord,
    parse_save_dat, read_save_dat, write_save_dat, write_save_dat_with_options,
};
pub use script_save::{
    DoorKeyEntry, MAX_SCRIPT_FLAGS, SCRIPT_FORMAT_VERSION, SHIPPED_SCRIPT_FLAG_COUNT, ScriptFlag,
    ScriptHeader, ScriptOpaqueSections, ScriptSave, decode_door_keys_payload,
    encode_door_keys_payload, parse_script_save, read_script_save, write_script_save,
    write_script_save_with_options,
};

pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, SaveError> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(SaveError::MissingFile {
            path: path.to_path_buf(),
        }),
        Err(error) => Err(SaveError::Io {
            path: path.to_path_buf(),
            message: error.to_string(),
        }),
    }
}

fn io_error(path: &Path, error: std::io::Error) -> SaveError {
    SaveError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

/// Check that `slot` is one of the documented original slot numbers:
/// `-2` (temporary save/reload), `-1` (automatic/exit), or `0..=4` (menu).
///
/// The QoL quicksave slot uses its own directory and the separate
/// [`write_quicksave`]/[`read_quicksave_bundle`] helpers.
pub fn validate_slot_number(slot: i32) -> Result<(), SaveError> {
    if (-2..SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
        Ok(())
    } else {
        Err(SaveError::InvalidSlot { slot })
    }
}

/// Verify that a menu slot `0..=4` has a populated `save.dat` row.
///
/// Slots `-1` and `-2` have no `save.dat` row and are always allowed here.
pub fn validate_menu_slot_metadata(data_root: &Path, slot: i32) -> Result<(), SaveError> {
    if !(0..SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
        return Ok(());
    }
    let dat_path = save_dat_path(data_root);
    let table = match SaveDat::read(&dat_path) {
        Ok(table) => table,
        Err(SaveError::MissingFile { .. }) => {
            return Err(SaveError::EmptySlot {
                slot,
                path: dat_path,
            });
        }
        Err(error) => return Err(error),
    };
    let record = table
        .record(slot as usize)
        .ok_or_else(|| SaveError::Corrupt {
            file: "save.dat",
            offset: slot as usize * SAVE_DAT_RECORD_SIZE,
            message: format!("slot record index {slot} is out of range"),
        })?;
    if record.is_empty() {
        return Err(SaveError::EmptySlot {
            slot,
            path: dat_path,
        });
    }
    if record.slot != slot as u16 {
        return Err(SaveError::Corrupt {
            file: "save.dat",
            offset: slot as usize * SAVE_DAT_RECORD_SIZE,
            message: format!(
                "slot record {slot} has validity field 0x{:04X}, expected 0x{slot:04X}",
                record.slot
            ),
        });
    }
    Ok(())
}

fn read_component(path: &Path, slot: i32, file: &'static str) -> Result<Vec<u8>, SaveError> {
    match fs::read(path) {
        Ok(bytes) => Ok(bytes),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(SaveError::MissingComponent {
            slot,
            file,
            path: path.to_path_buf(),
        }),
        Err(error) => Err(io_error(path, error)),
    }
}

fn validate_slot_bundle_dir(paths: &SavePaths) -> Result<(), SaveError> {
    let directory = &paths.slot_dir;
    match fs::metadata(directory) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            return Err(SaveError::EmptySlot {
                slot: paths.slot,
                path: directory.clone(),
            });
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(SaveError::EmptySlot {
                slot: paths.slot,
                path: directory.clone(),
            });
        }
        Err(error) => return Err(io_error(directory, error)),
    }
    let has_main = paths.main.is_file();
    let has_script = paths.script.is_file();
    let has_ai = paths.ai.is_file();
    if !has_main && !has_script && !has_ai {
        return Err(SaveError::EmptySlot {
            slot: paths.slot,
            path: directory.clone(),
        });
    }
    if !has_main {
        return Err(SaveError::MissingComponent {
            slot: paths.slot,
            file: "s_main.sav",
            path: paths.main.clone(),
        });
    }
    if !has_script {
        return Err(SaveError::MissingComponent {
            slot: paths.slot,
            file: "s_script.sav",
            path: paths.script.clone(),
        });
    }
    if !has_ai {
        return Err(SaveError::MissingComponent {
            slot: paths.slot,
            file: "s_ai.sav",
            path: paths.ai.clone(),
        });
    }
    Ok(())
}

/// Typed bundle for one save slot.
///
/// `slot` is the slot number used in the directory name (`0..=4` for menu
/// slots, `-1` for the automatic save, `-2` for the temporary save/reload).
/// Mapping from session state:
///
/// - `main.items` corresponds to world/inventory item objects (`I` records).
/// - `main.imid.cells` is the current-level cell grid of item indices.
/// - `main.characters` corresponds to script characters (`P` records).
/// - `main.doors` corresponds to doors (`D` records).
/// - `script.flags` corresponds to the `CFlags` table (`s_script.sav`).
#[derive(Debug, Clone, PartialEq)]
pub struct SaveData {
    pub slot: i32,
    pub main: MainSave,
    pub script: ScriptSave,
    pub ai: AiSave,
}

/// Alias for [`SaveData`].
pub type SaveState = SaveData;

impl SaveData {
    pub fn new(slot: i32, main: MainSave, script: ScriptSave, ai: AiSave) -> Self {
        Self {
            slot,
            main,
            script,
            ai,
        }
    }

    /// Build a minimal valid bundle for a slot.
    pub fn empty(slot: i32) -> Self {
        Self {
            slot,
            main: MainSave::empty(),
            script: ScriptSave::empty(),
            ai: AiSave::minimal(),
        }
    }

    /// Read all three files for `slot` under `data_root`.
    pub fn read_from(data_root: &Path, slot: i32) -> Result<Self, SaveError> {
        read_save_files(data_root, slot)
    }

    /// Read and validate a numbered slot with slot-number and `save.dat`
    /// guards (menu slots must have a populated row).
    pub fn read_slot(data_root: &Path, slot: i32) -> Result<Self, SaveError> {
        read_save_slot(data_root, slot)
    }

    /// Write all three files for this bundle under `data_root`.
    pub fn write_to(&self, data_root: &Path) -> Result<SavePaths, SaveError> {
        write_save_files(data_root, self)
    }

    /// Write all three files with explicit hardening options.
    pub fn write_to_with_options(
        &self,
        data_root: &Path,
        options: &WriteOptions,
    ) -> Result<SavePaths, SaveError> {
        write_save_files_with_options(data_root, self, options)
    }

    /// Validate all three components before a load or overwrite.
    pub fn validate(&self) -> Result<(), SaveError> {
        self.main.validate_loadable()?;
        let _ = self.script.to_bytes()?;
        let _ = self.ai.to_bytes()?;
        Ok(())
    }

    pub fn find_character(&self, name: &str) -> Option<&CharacterRecord> {
        self.main.find_character(name)
    }

    pub fn player_character(&self) -> Option<&CharacterRecord> {
        self.main.player_character()
    }

    pub fn flag(&self, name: &str) -> Option<i16> {
        self.script.get_flag(name)
    }

    pub fn set_flag(&mut self, name: &str, value: i16) {
        self.script.set_flag(name, value);
    }
}

/// Read, validate, and parse the three files described by `paths`.
///
/// Empty directories and folders that hold only unrelated files return
/// [`SaveError::EmptySlot`]. A bundle with some required components missing
/// returns [`SaveError::MissingComponent`] naming the missing file. All three
/// components are parsed and validated before any `SaveData` is returned.
pub fn read_save_files_from_paths(paths: &SavePaths) -> Result<SaveData, SaveError> {
    validate_slot_bundle_dir(paths)?;
    let main_bytes = read_component(&paths.main, paths.slot, "s_main.sav")?;
    let script_bytes = read_component(&paths.script, paths.slot, "s_script.sav")?;
    let ai_bytes = read_component(&paths.ai, paths.slot, "s_ai.sav")?;
    let main = parse_main_save(&main_bytes)?;
    main.validate_loadable()?;
    let script = parse_script_save(&script_bytes)?;
    let ai = parse_ai_save(&ai_bytes)?;
    Ok(SaveData {
        slot: paths.slot,
        main,
        script,
        ai,
    })
}

/// Read `s_main.sav`, `s_script.sav`, and `s_ai.sav` for one slot.
pub fn read_save_files(data_root: &Path, slot: i32) -> Result<SaveData, SaveError> {
    let paths = SavePaths::new(data_root, slot);
    read_save_files_from_paths(&paths)
}

/// Read and validate a numbered slot with slot-number and menu-metadata guards.
///
/// `s_main.sav`, `s_script.sav`, and `s_ai.sav` are all required. Menu slots
/// `0..=4` must also have a populated matching `save.dat` row.
pub fn read_save_slot(data_root: &Path, slot: i32) -> Result<SaveData, SaveError> {
    validate_slot_number(slot)?;
    validate_menu_slot_metadata(data_root, slot)?;
    read_save_files(data_root, slot)
}

/// Serialize and validate all three components, then write them to `paths`
/// with the supplied hardening options.
///
/// Serialization of all components happens before the first file is replaced,
/// so a validation error leaves every existing target file untouched.
pub fn write_save_files_to_paths(
    paths: &SavePaths,
    save: &SaveData,
    options: &WriteOptions,
) -> Result<(), SaveError> {
    let main_bytes = save.main.to_bytes()?;
    save.main.validate_loadable()?;
    let script_bytes = save.script.to_bytes()?;
    let ai_bytes = save.ai.to_bytes()?;
    paths.ensure_dir()?;
    write_file_with_options(&paths.main, &main_bytes, options)?;
    write_file_with_options(&paths.script, &script_bytes, options)?;
    write_file_with_options(&paths.ai, &ai_bytes, options)?;
    Ok(())
}

/// Write `s_main.sav`, `s_script.sav`, and `s_ai.sav` for one slot with
/// explicit hardening options, creating the slot directory when needed.
pub fn write_save_files_with_options(
    data_root: &Path,
    save: &SaveData,
    options: &WriteOptions,
) -> Result<SavePaths, SaveError> {
    let paths = SavePaths::new(data_root, save.slot);
    write_save_files_to_paths(&paths, save, options)?;
    Ok(paths)
}

/// Write `s_main.sav`, `s_script.sav`, and `s_ai.sav` for one slot, creating
/// the slot directory when needed. Uses the default hardened write policy.
pub fn write_save_files(data_root: &Path, save: &SaveData) -> Result<SavePaths, SaveError> {
    write_save_files_with_options(data_root, save, &WriteOptions::default())
}

/// Write all three files to an explicit slot directory with explicit options.
///
/// Used by the session save adapter for arbitrary directories and by
/// [`write_quicksave_with_options`]. Validation happens before any file is
/// replaced.
pub fn write_save_files_to_dir(
    dir: &Path,
    save: &SaveData,
    options: &WriteOptions,
) -> Result<SavePaths, SaveError> {
    let paths = SavePaths::in_dir(save.slot, dir, dir);
    write_save_files_to_paths(&paths, save, options)?;
    Ok(paths)
}

/// Write the three slot files and update the matching `save.dat` record when
/// `save.slot` is a menu slot `0..=4`, with explicit hardening options.
///
/// The existing `save.dat` is read and the new table is serialized before any
/// slot file is replaced. A corrupt `save.dat` therefore aborts the write
/// while the previous slot files remain intact.
pub fn write_save_with_slot_metadata_with_options(
    data_root: &Path,
    save: &SaveData,
    name: &str,
    level: i16,
    timestamp: u32,
    options: &WriteOptions,
) -> Result<SavePaths, SaveError> {
    let paths = SavePaths::new(data_root, save.slot);
    let save_data_update = if (0..SAVE_DAT_SLOT_COUNT as i32).contains(&save.slot) {
        let dat_path = save_dat_path(data_root);
        let mut table = SaveDat::read_or_default(&dat_path)?;
        table.update_slot(save.slot as usize, name, level, timestamp)?;
        let bytes = table.to_bytes()?;
        Some((dat_path, bytes))
    } else {
        None
    };
    write_save_files_to_paths(&paths, save, options)?;
    if let Some((dat_path, bytes)) = save_data_update {
        write_file_with_options(&dat_path, &bytes, options)?;
    }
    Ok(paths)
}

/// Write the three slot files and update the matching `save.dat` record when
/// `save.slot` is a menu slot `0..=4`.
pub fn write_save_with_slot_metadata(
    data_root: &Path,
    save: &SaveData,
    name: &str,
    level: i16,
    timestamp: u32,
) -> Result<SavePaths, SaveError> {
    write_save_with_slot_metadata_with_options(
        data_root,
        save,
        name,
        level,
        timestamp,
        &WriteOptions::default(),
    )
}
