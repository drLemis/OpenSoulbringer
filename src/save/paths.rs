//! Slot path helpers with case-insensitive resolution for the shipped layout.

use std::fs;
use std::path::{Path, PathBuf};

use super::error::SaveError;

fn find_child_ci(dir: &Path, wanted: &str) -> Option<PathBuf> {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.eq_ignore_ascii_case(wanted) {
                    return Some(entry.path());
                }
            }
        }
    }
    let direct = dir.join(wanted);
    if direct.exists() { Some(direct) } else { None }
}

/// Resolve the data folder that holds `save.dat` and the `save` directory.
///
/// Both the game data folder (`<game>\data`) and the game root
/// (`<game>`, containing `data\`) are accepted. If the given folder already
/// contains `save.dat` or a `save` directory, it is used directly; otherwise a
/// `data` child directory is selected when present.
pub fn resolve_data_dir(data_root: &Path) -> PathBuf {
    let has_save_dat = find_child_ci(data_root, "save.dat").is_some_and(|path| path.is_file());
    let has_save_dir = find_child_ci(data_root, "save").is_some_and(|path| path.is_dir());
    if has_save_dat || has_save_dir {
        return data_root.to_path_buf();
    }
    if let Some(data) = find_child_ci(data_root, "data") {
        if data.is_dir() {
            return data;
        }
    }
    data_root.to_path_buf()
}

/// Path to `data\save.dat`, resolving existing case-insensitive spelling.
pub fn save_dat_path(data_root: &Path) -> PathBuf {
    let data = resolve_data_dir(data_root);
    find_child_ci(&data, "save.dat").unwrap_or_else(|| data.join("save.dat"))
}

/// Path to `<data-root>\save` (the shipped directory is lowercase `save`; the
/// engine requests `SAVE`).
pub fn save_folder(data_root: &Path) -> PathBuf {
    let data = resolve_data_dir(data_root);
    find_child_ci(&data, "save").unwrap_or_else(|| data.join("save"))
}

/// Path to `<data-root>\save\save<slot>` for any slot number, including `-1`
/// and `-2`.
pub fn slot_dir(data_root: &Path, slot: i32) -> PathBuf {
    let folder = save_folder(data_root);
    let wanted = format!("save{slot}");
    find_child_ci(&folder, &wanted).unwrap_or_else(|| folder.join(wanted))
}

/// Resolved paths for the three files in one slot directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavePaths {
    pub slot: i32,
    pub data_dir: PathBuf,
    pub slot_dir: PathBuf,
    pub main: PathBuf,
    pub script: PathBuf,
    pub ai: PathBuf,
}

impl SavePaths {
    pub fn new(data_root: &Path, slot: i32) -> Self {
        let data_dir = resolve_data_dir(data_root);
        let folder = find_child_ci(&data_dir, "save").unwrap_or_else(|| data_dir.join("save"));
        let wanted = format!("save{slot}");
        let slot_dir = find_child_ci(&folder, &wanted).unwrap_or_else(|| folder.join(wanted));
        let main =
            find_child_ci(&slot_dir, "s_main.sav").unwrap_or_else(|| slot_dir.join("s_main.sav"));
        let script = find_child_ci(&slot_dir, "s_script.sav")
            .unwrap_or_else(|| slot_dir.join("s_script.sav"));
        let ai = find_child_ci(&slot_dir, "s_ai.sav").unwrap_or_else(|| slot_dir.join("s_ai.sav"));
        Self {
            slot,
            data_dir,
            slot_dir,
            main,
            script,
            ai,
        }
    }

    /// Create the slot directory if it does not exist.
    pub fn ensure_dir(&self) -> Result<(), SaveError> {
        fs::create_dir_all(&self.slot_dir).map_err(|error| SaveError::Io {
            path: self.slot_dir.clone(),
            message: error.to_string(),
        })
    }
}

/// Resolve the save directory root for an optional `[save] dir` override.
///
/// An empty or absent override keeps the original `<data>\save.dat` and
/// `<data>\save\save<slot>` layout. A non-empty override places `save.dat` at
/// `<dir>\save.dat` and slot directories at `<dir>\save\save<slot>`.
pub fn configured_save_root(data_root: &Path, configured_dir: Option<&Path>) -> PathBuf {
    match configured_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => dir.to_path_buf(),
        None => resolve_data_dir(data_root),
    }
}

/// Path to `save.dat` for an optional `[save] dir` override.
pub fn configured_save_dat_path(data_root: &Path, configured_dir: Option<&Path>) -> PathBuf {
    match configured_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => dir.join("save.dat"),
        None => save_dat_path(data_root),
    }
}

/// Resolved paths for one slot under an optional `[save] dir` override.
pub fn configured_slot_paths(
    data_root: &Path,
    configured_dir: Option<&Path>,
    slot: i32,
) -> SavePaths {
    match configured_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        Some(dir) => {
            let folder = find_child_ci(dir, "save").unwrap_or_else(|| dir.join("save"));
            let wanted = format!("save{slot}");
            let slot_dir = find_child_ci(&folder, &wanted).unwrap_or_else(|| folder.join(&wanted));
            let main = find_child_ci(&slot_dir, "s_main.sav")
                .unwrap_or_else(|| slot_dir.join("s_main.sav"));
            let script = find_child_ci(&slot_dir, "s_script.sav")
                .unwrap_or_else(|| slot_dir.join("s_script.sav"));
            let ai =
                find_child_ci(&slot_dir, "s_ai.sav").unwrap_or_else(|| slot_dir.join("s_ai.sav"));
            SavePaths {
                slot,
                data_dir: dir.to_path_buf(),
                slot_dir,
                main,
                script,
                ai,
            }
        }
        None => SavePaths::new(data_root, slot),
    }
}

/// Convenience alias for [`SavePaths::new`].
pub fn slot_paths(data_root: &Path, slot: i32) -> SavePaths {
    SavePaths::new(data_root, slot)
}

pub fn main_save_path(data_root: &Path, slot: i32) -> PathBuf {
    SavePaths::new(data_root, slot).main
}

pub fn script_save_path(data_root: &Path, slot: i32) -> PathBuf {
    SavePaths::new(data_root, slot).script
}

pub fn ai_save_path(data_root: &Path, slot: i32) -> PathBuf {
    SavePaths::new(data_root, slot).ai
}
