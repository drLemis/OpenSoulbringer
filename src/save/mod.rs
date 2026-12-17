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
pub mod main_save;
pub mod paths;
pub mod save_dat;
pub mod script_save;

pub use ai_save::{
    AI_FORMAT_CONSTANT, AI_GRID_DATA_OFFSET, AI_GRID_HEIGHT_OFFSET, AI_GRID_WIDTH_OFFSET, AiSave,
    parse_ai_save, read_ai_save, write_ai_save,
};
pub use error::SaveError;
pub use main_save::{
    AD_WORD_COUNT, AdSection, CAMERA_BYTES, CameraSection, CharacterRecord, D_RECORD_SIZE,
    DEFAULT_IMID_HEIGHT, DEFAULT_IMID_WIDTH, DoorComponent, DoorRecord, DoorState, EM_RECORD_SIZE,
    EmRecord, EmSection, HEADER_AREA_BYTES, HEADER_WORLD_MAP_BYTES, I_RECORD_SIZE, ImidTable,
    ItemRecord, L_RECORD_SIZE, LGroup, LINTER_BUFFER_SIZE, LINTER_MAX_ENTRIES, LRecord, LSection,
    LastTeleport, LinterSection, MAC_RECORD_A_SIZE, MAC_RECORD_B_SIZE, MAC_RECORDS_A,
    MAC_RECORDS_B, MINE_RECORD_COUNT, MINE_RECORD_SIZE, MacSection, MainSave, MineSection,
    MiscSection, P_BASE_SIZE, RELEASE_BYTES, ReleaseBlock, SHOP_RECORD_SIZE, SHOP_STOCK_CAPACITY,
    SaveHeader, ShopRecord, parse_main_save, read_main_save, write_main_save,
};
pub use paths::{
    SavePaths, ai_save_path, configured_save_dat_path, configured_save_root, configured_slot_paths,
    main_save_path, resolve_data_dir, save_dat_path, save_folder, script_save_path, slot_dir,
    slot_paths,
};
pub use save_dat::{
    SAVE_DAT_RECORD_SIZE, SAVE_DAT_SLOT_COUNT, SLOT_EMPTY, SLOT_NAME_WCHARS, SaveDat, SlotRecord,
    parse_save_dat, read_save_dat, write_save_dat,
};
pub use script_save::{
    MAX_SCRIPT_FLAGS, SCRIPT_FORMAT_VERSION, SHIPPED_SCRIPT_FLAG_COUNT, ScriptFlag, ScriptHeader,
    ScriptOpaqueSections, ScriptSave, parse_script_save, read_script_save, write_script_save,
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

pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    fs::write(path, bytes).map_err(|error| SaveError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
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

    /// Write all three files for this bundle under `data_root`.
    pub fn write_to(&self, data_root: &Path) -> Result<SavePaths, SaveError> {
        write_save_files(data_root, self)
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

/// Read `s_main.sav`, `s_script.sav`, and `s_ai.sav` for one slot.
pub fn read_save_files(data_root: &Path, slot: i32) -> Result<SaveData, SaveError> {
    let paths = SavePaths::new(data_root, slot);
    let main = read_main_save(&paths.main)?;
    let script = read_script_save(&paths.script)?;
    let ai = read_ai_save(&paths.ai)?;
    Ok(SaveData {
        slot,
        main,
        script,
        ai,
    })
}

/// Write `s_main.sav`, `s_script.sav`, and `s_ai.sav` for one slot, creating
/// the slot directory when needed.
pub fn write_save_files(data_root: &Path, save: &SaveData) -> Result<SavePaths, SaveError> {
    let paths = SavePaths::new(data_root, save.slot);
    let main_bytes = save.main.to_bytes()?;
    let script_bytes = save.script.to_bytes()?;
    let ai_bytes = save.ai.to_bytes()?;
    paths.ensure_dir()?;
    write_file(&paths.main, &main_bytes)?;
    write_file(&paths.script, &script_bytes)?;
    write_file(&paths.ai, &ai_bytes)?;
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
    let paths = write_save_files(data_root, save)?;
    if (0..SAVE_DAT_SLOT_COUNT as i32).contains(&save.slot) {
        let dat_path = save_dat_path(data_root);
        let mut table = SaveDat::read_or_default(&dat_path)?;
        table.update_slot(save.slot as usize, name, level, timestamp)?;
        table.write(&dat_path)?;
    }
    Ok(paths)
}
