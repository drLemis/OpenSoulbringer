//! Game-root normalization, data validation, install flavor detection, and
//! read-only references to original settings files.
//!
//! Nothing in this module writes to the game root.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::paths::lexical_absolute;

/// Resolved game root and data folder, plus the user's original input path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedRoot {
    /// Path supplied by the user, made absolute lexically.
    pub input: PathBuf,
    /// Normalized game root that contains `data/` and `levels/`.
    pub game_root: PathBuf,
    /// Normalized data folder that contains `nwobj.dat`, `maps.dat`, and `script/`.
    pub data_dir: PathBuf,
}

/// Error from normalizing a user-supplied game or data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootError {
    /// Path does not exist.
    NotFound(PathBuf),
    /// Path exists but is not a directory.
    NotDirectory(PathBuf),
    /// Existing directory is neither a Soulbringer game root nor data folder.
    NotSoulbringer(PathBuf),
}

impl fmt::Display for RootError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(path) => write!(f, "path does not exist: {}", path.display()),
            Self::NotDirectory(path) => write!(f, "path is not a directory: {}", path.display()),
            Self::NotSoulbringer(path) => write!(
                f,
                "not a Soulbringer game or data folder: {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for RootError {}

/// Case-insensitive child lookup like `src/save/paths.rs::find_child_ci`.
pub fn find_child_ci(dir: &Path, wanted: &str) -> Option<PathBuf> {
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

fn parent_dir(path: &Path) -> Result<PathBuf, RootError> {
    path.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| RootError::NotSoulbringer(path.to_path_buf()))
}

/// Normalize a game root or its `data` folder into `ResolvedRoot`.
///
/// Accepted shapes:
/// - Input has a `data` child directory -> treat input as game root (even when
///   required files are missing, so validation can report what is missing).
/// - Input is named `data` and holds `nwobj.dat`, `maps.dat`, or `script/` ->
///   game root is the parent.
/// - Input holds `nwobj.dat` at top level -> input is the data folder and game
///   root is the parent.
pub fn normalize_root(input: &Path) -> Result<ResolvedRoot, RootError> {
    let abs = lexical_absolute(input);
    let metadata = fs::metadata(&abs).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            RootError::NotFound(abs.clone())
        } else {
            RootError::NotFound(abs.clone())
        }
    })?;
    if !metadata.is_dir() {
        return Err(RootError::NotDirectory(abs));
    }

    if let Some(data_child) = find_child_ci(&abs, "data").filter(|path| path.is_dir()) {
        return Ok(ResolvedRoot {
            input: abs.clone(),
            game_root: abs,
            data_dir: data_child,
        });
    }

    let named_data = abs
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("data"));
    if named_data
        && (find_child_ci(&abs, "nwobj.dat").is_some_and(|path| path.is_file())
            || find_child_ci(&abs, "maps.dat").is_some_and(|path| path.is_file())
            || find_child_ci(&abs, "script").is_some_and(|path| path.is_dir()))
    {
        let game_root = parent_dir(&abs)?;
        return Ok(ResolvedRoot {
            input: abs.clone(),
            game_root,
            data_dir: abs,
        });
    }

    if find_child_ci(&abs, "nwobj.dat").is_some_and(|path| path.is_file()) {
        let game_root = parent_dir(&abs)?;
        return Ok(ResolvedRoot {
            input: abs.clone(),
            game_root,
            data_dir: abs,
        });
    }

    Err(RootError::NotSoulbringer(abs))
}

/// State of one validation check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckState {
    /// Check passed.
    Ok,
    /// Required or optional item is absent.
    Missing,
    /// Item exists but is malformed or has the wrong shape.
    Invalid,
}

impl CheckState {
    /// Stable lowercase string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Missing => "missing",
            Self::Invalid => "invalid",
        }
    }
}

/// Result of one required or optional file/directory check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Stable display name (for example `data\nwobj.dat`).
    pub name: String,
    /// Expected or actual path.
    pub path: PathBuf,
    /// Check state.
    pub state: CheckState,
    /// Human-readable detail.
    pub message: String,
}

/// Install flavor label. Informational only; never gates launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallFlavor {
    /// GOG markers or GOG-patched files.
    Gog,
    /// Steam markers or Steam library path.
    Steam,
    /// Valid data layout with no GOG or Steam markers.
    Retail,
    /// No markers, conflicting markers, or unresolved root.
    Unknown,
}

impl InstallFlavor {
    /// Human-facing label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Gog => "GOG",
            Self::Steam => "Steam",
            Self::Retail => "Retail / other",
            Self::Unknown => "Unknown",
        }
    }
}

/// Structured validation report for a candidate game root or data folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    /// Original user input path.
    pub input: PathBuf,
    /// Resolved normalized root, or `None` when the input shape is invalid.
    pub resolved: Option<ResolvedRoot>,
    /// Informational install flavor.
    pub flavor: InstallFlavor,
    /// Reasons for the flavor label.
    pub flavor_evidence: Vec<String>,
    /// Blocking required checks.
    pub required: Vec<Check>,
    /// Non-blocking optional checks.
    pub optional: Vec<Check>,
    /// True when any required check is not `Ok` or the root could not be resolved.
    pub blocking: bool,
    /// Normalization error text when `resolved` is `None`.
    pub error: Option<String>,
}

impl ValidationReport {
    /// True when the root is resolved and every required check passes.
    pub fn is_valid(&self) -> bool {
        self.resolved.is_some() && !self.blocking
    }

    /// Return the normalized game root when valid.
    pub fn game_root(&self) -> Option<&Path> {
        self.resolved.as_ref().map(|root| root.game_root.as_path())
    }

    /// Lines describing every blocking required failure.
    pub fn blocking_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(error) = &self.error {
            lines.push(error.clone());
        }
        for check in &self.required {
            if check.state != CheckState::Ok {
                lines.push(format!(
                    "{} ({}) {}: {}",
                    check.name,
                    check.state.as_str(),
                    check.path.display(),
                    check.message
                ));
            }
        }
        lines
    }
}

/// Validate a game root or `data` folder without writing to it.
pub fn validate_root(input: &Path) -> ValidationReport {
    match normalize_root(input) {
        Err(error) => ValidationReport {
            input: input.to_path_buf(),
            resolved: None,
            flavor: InstallFlavor::Unknown,
            flavor_evidence: Vec::new(),
            required: Vec::new(),
            optional: Vec::new(),
            blocking: true,
            error: Some(error.to_string()),
        },
        Ok(resolved) => validate_resolved(resolved),
    }
}

/// Validate an already-normalized root.
pub fn validate_resolved(resolved: ResolvedRoot) -> ValidationReport {
    let data_dir = resolved.data_dir.clone();
    let game_root = resolved.game_root.clone();
    let required = vec![
        check_nwobj(&data_dir),
        check_maps(&data_dir),
        check_scripts(&data_dir),
        check_levels(&game_root),
    ];
    let blocking = required.iter().any(|check| check.state != CheckState::Ok);
    let optional = vec![
        check_flags(&game_root),
        check_optional_file(&data_dir, "data\\lang.dat", "lang.dat", None),
        check_lang_dir(&data_dir),
        check_soul_opt(&data_dir),
        check_optional_file(&data_dir, "data\\save.dat", "save.dat", None),
        check_save_dir(&data_dir),
        check_optional_file(&data_dir, "data\\intro.bik", "intro.bik", None),
        check_optional_dir(&data_dir, "data\\wavs\\", "wavs"),
    ];
    let (flavor, evidence) = detect_flavor(&game_root, blocking);
    ValidationReport {
        input: resolved.input.clone(),
        resolved: Some(resolved),
        flavor,
        flavor_evidence: evidence,
        required,
        optional,
        blocking,
        error: None,
    }
}

fn missing_check(name: &str, path: PathBuf, message: &str) -> Check {
    Check {
        name: name.to_owned(),
        path,
        state: CheckState::Missing,
        message: message.to_owned(),
    }
}

fn invalid_check(name: &str, path: PathBuf, message: impl Into<String>) -> Check {
    Check {
        name: name.to_owned(),
        path,
        state: CheckState::Invalid,
        message: message.into(),
    }
}

fn ok_check(name: &str, path: PathBuf, message: impl Into<String>) -> Check {
    Check {
        name: name.to_owned(),
        path,
        state: CheckState::Ok,
        message: message.into(),
    }
}

fn check_nwobj(data_dir: &Path) -> Check {
    const NAME: &str = "data\\nwobj.dat";
    let Some(path) = find_child_ci(data_dir, "nwobj.dat") else {
        return missing_check(NAME, data_dir.join("nwobj.dat"), "required file is missing");
    };
    if !path.is_file() {
        return invalid_check(NAME, path, "expected a file");
    }
    match fs::metadata(&path) {
        Ok(metadata) if metadata.len() == 0 => {
            return invalid_check(NAME, path, "file is empty");
        }
        Err(error) => return invalid_check(NAME, path, format!("cannot read metadata: {error}")),
        _ => {}
    }
    match crate::data::nwobj::parse_file(&path) {
        Ok(parsed) => ok_check(
            NAME,
            path,
            format!(
                "{} placed objects, {} contained items",
                parsed.record_count(),
                parsed.contained_item_count()
            ),
        ),
        Err(error) => invalid_check(NAME, path, error.message),
    }
}

fn check_maps(data_dir: &Path) -> Check {
    const NAME: &str = "data\\maps.dat";
    let Some(path) = find_child_ci(data_dir, "maps.dat") else {
        return missing_check(NAME, data_dir.join("maps.dat"), "required file is missing");
    };
    if !path.is_file() {
        return invalid_check(NAME, path, "expected a file");
    }
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => return invalid_check(NAME, path, format!("cannot read file: {error}")),
    };
    if bytes.is_empty() {
        return invalid_check(NAME, path, "file is empty");
    }
    match crate::world::MapsTable::parse_bytes(&path, &bytes) {
        Ok(table) => ok_check(NAME, path, format!("{} map entries", table.entries().len())),
        Err(error) => invalid_check(NAME, path, error.to_string()),
    }
}

fn check_scripts(data_dir: &Path) -> Check {
    const NAME: &str = "data\\script\\*.s";
    let Some(dir) = find_child_ci(data_dir, "script") else {
        return missing_check(NAME, data_dir.join("script"), "script directory is missing");
    };
    if !dir.is_dir() {
        return invalid_check(NAME, dir, "expected a directory");
    }
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => return invalid_check(NAME, dir, format!("cannot read directory: {error}")),
    };
    let mut count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("s"))
        {
            count += 1;
        }
    }
    if count == 0 {
        invalid_check(NAME, dir, "no .s script files found")
    } else {
        ok_check(NAME, dir, format!("{count} script files"))
    }
}

fn check_levels(game_root: &Path) -> Check {
    const NAME: &str = "levels\\";
    let Some(dir) = find_child_ci(game_root, "levels") else {
        return missing_check(
            NAME,
            game_root.join("levels"),
            "levels directory is missing",
        );
    };
    if !dir.is_dir() {
        return invalid_check(NAME, dir, "expected a directory");
    }
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => return invalid_check(NAME, dir, format!("cannot read directory: {error}")),
    };
    let count = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .count();
    if count == 0 {
        invalid_check(NAME, dir, "no level directories found")
    } else {
        ok_check(NAME, dir, format!("{count} level directories"))
    }
}

fn check_flags(game_root: &Path) -> Check {
    const NAME: &str = "flags.dat";
    let Some(path) = find_child_ci(game_root, "flags.dat") else {
        return missing_check(NAME, game_root.join("flags.dat"), "not present (optional)");
    };
    if !path.is_file() {
        return invalid_check(NAME, path, "expected a file");
    }
    match fs::read(&path)
        .ok()
        .and_then(|bytes| crate::audio::flags::FlagsFile::parse(&bytes).ok())
    {
        Some(flags) => ok_check(
            NAME,
            path,
            format!(
                "SFX={} MUSIC={} FRONTEND={}",
                flags.sfx, flags.music, flags.frontend
            ),
        ),
        None => ok_check(NAME, path, "present (unparsed)"),
    }
}

fn check_optional_file(dir: &Path, name: &str, child: &str, message: Option<String>) -> Check {
    let Some(path) = find_child_ci(dir, child) else {
        return missing_check(name, dir.join(child), "not present (optional)");
    };
    if !path.is_file() {
        return invalid_check(name, path, "expected a file");
    }
    let message = message.unwrap_or_else(|| match fs::metadata(&path) {
        Ok(metadata) => format!("present ({} bytes)", metadata.len()),
        Err(error) => format!("present (cannot read metadata: {error})"),
    });
    ok_check(name, path, message)
}

fn check_lang_dir(data_dir: &Path) -> Check {
    const NAME: &str = "data\\lang\\";
    let Some(dir) = find_child_ci(data_dir, "lang") else {
        return missing_check(NAME, data_dir.join("lang"), "not present (optional)");
    };
    if !dir.is_dir() {
        return invalid_check(NAME, dir, "expected a directory");
    }
    let mut names: Vec<String> = fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    let message = if names.is_empty() {
        "directory present".to_owned()
    } else {
        format!("languages: {}", names.join(", "))
    };
    ok_check(NAME, dir, message)
}

fn check_soul_opt(data_dir: &Path) -> Check {
    const NAME: &str = "data\\soul.opt";
    let Some(path) = find_child_ci(data_dir, "soul.opt") else {
        return missing_check(NAME, data_dir.join("soul.opt"), "not present (optional)");
    };
    if !path.is_file() {
        return invalid_check(NAME, path, "expected a file");
    }
    match crate::config::root::read_soul_opt_at(&path) {
        Some(reference) => ok_check(
            NAME,
            path,
            format!(
                "reference volumes: music={} sfx={} voice={}",
                reference.music_percent, reference.sfx_percent, reference.voice_percent
            ),
        ),
        None => ok_check(NAME, path, "present (no reference volumes)"),
    }
}

fn check_save_dir(data_dir: &Path) -> Check {
    const NAME: &str = "data\\save\\";
    let Some(dir) = find_child_ci(data_dir, "save") else {
        return missing_check(NAME, data_dir.join("save"), "not present (optional)");
    };
    if !dir.is_dir() {
        return invalid_check(NAME, dir, "expected a directory");
    }
    let mut slots: Vec<String> = fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_dir())
                .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    slots.sort();
    let message = if slots.is_empty() {
        "directory present".to_owned()
    } else {
        format!("slots: {}", slots.join(", "))
    };
    ok_check(NAME, dir, message)
}

fn check_optional_dir(dir: &Path, name: &str, child: &str) -> Check {
    let Some(path) = find_child_ci(dir, child) else {
        return missing_check(name, dir.join(child), "not present (optional)");
    };
    if !path.is_dir() {
        return invalid_check(name, path, "expected a directory");
    }
    ok_check(name, path, "directory present")
}

fn path_has_steam_common(path: &Path) -> bool {
    let parts: Vec<String> = path
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    parts
        .windows(2)
        .any(|pair| pair[0] == "steamapps" && pair[1] == "common")
}

fn detect_flavor(game_root: &Path, blocking: bool) -> (InstallFlavor, Vec<String>) {
    let mut evidence = Vec::new();

    let mut gog_entries: Vec<String> = fs::read_dir(game_root)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                .filter(|name| name.to_ascii_lowercase().starts_with("goggame-"))
                .collect()
        })
        .unwrap_or_default();
    gog_entries.sort();
    let gog_file_markers = !gog_entries.is_empty();
    if gog_file_markers {
        evidence.push(format!("GOG files: {}", gog_entries.join(", ")));
    }

    let patch_dll = find_child_ci(game_root, "patch.dll").is_some_and(|path| path.is_file());
    let noeax =
        find_child_ci(game_root, "SoulbringeVCnoeax.exe").is_some_and(|path| path.is_file());
    let gog_patched = patch_dll && noeax;
    if gog_patched {
        evidence.push("GOG-patched files: patch.dll, SoulbringeVCnoeax.exe".to_owned());
    }

    let mut steam_entries = Vec::new();
    for marker in ["steam_api.dll", "steam_api64.dll", "steam_appid.txt"] {
        if let Some(path) = find_child_ci(game_root, marker) {
            if path.is_file() {
                steam_entries.push(marker.to_owned());
            }
        }
    }
    let steam_file_markers = !steam_entries.is_empty();
    if steam_file_markers {
        evidence.push(format!("Steam files: {}", steam_entries.join(", ")));
    }

    let steam_path = path_has_steam_common(game_root);
    if steam_path {
        evidence.push(format!("Steam library path: {}", game_root.display()));
    }

    if gog_patched && steam_path {
        evidence.push(
            "Steam library path contains GOG-patched files; file markers take precedence"
                .to_owned(),
        );
    }

    let has_gog = gog_file_markers || gog_patched;
    let has_steam = steam_file_markers;
    let flavor = if has_gog && has_steam {
        evidence.push("Conflicting GOG and Steam file markers".to_owned());
        InstallFlavor::Unknown
    } else if has_gog {
        InstallFlavor::Gog
    } else if has_steam || steam_path {
        InstallFlavor::Steam
    } else if !blocking {
        InstallFlavor::Retail
    } else {
        InstallFlavor::Unknown
    };
    (flavor, evidence)
}

/// Read-only volume reference parsed from `data\soul.opt`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoulOptReference {
    /// Music volume percentage (float at offset `0x14`).
    pub music_percent: f32,
    /// Sound effects volume percentage (float at offset `0x18`).
    pub sfx_percent: f32,
    /// Speech volume percentage (float at offset `0x1C`).
    pub voice_percent: f32,
}

impl SoulOptReference {
    /// Linear music gain in `0.0..=1.0`.
    pub fn music_gain(&self) -> f32 {
        (self.music_percent / 100.0).clamp(0.0, 1.0)
    }

    /// Linear effects gain in `0.0..=1.0`.
    pub fn sfx_gain(&self) -> f32 {
        (self.sfx_percent / 100.0).clamp(0.0, 1.0)
    }

    /// Linear speech gain in `0.0..=1.0`.
    pub fn voice_gain(&self) -> f32 {
        (self.voice_percent / 100.0).clamp(0.0, 1.0)
    }
}

fn read_soul_opt_at(path: &Path) -> Option<SoulOptReference> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 0x20 {
        return None;
    }
    let read = |offset: usize| -> Option<f32> {
        let raw: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
        let value = f32::from_le_bytes(raw);
        (value.is_finite() && (0.0..=1000.0).contains(&value)).then_some(value)
    };
    Some(SoulOptReference {
        music_percent: read(0x14)?,
        sfx_percent: read(0x18)?,
        voice_percent: read(0x1C)?,
    })
}

/// Read `data\soul.opt` volume reference from a game root or data folder.
pub fn read_soul_opt_reference(root: &Path) -> Option<SoulOptReference> {
    let resolved = normalize_root(root).ok()?;
    let path = find_child_ci(&resolved.data_dir, "soul.opt")?;
    read_soul_opt_at(&path)
}

/// Read-only `flags.dat` gate summary for the Audio page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagsReference {
    /// `SFX` gate.
    pub sfx: i32,
    /// `MUSIC` gate.
    pub music: i32,
    /// `FRONTEND` gate.
    pub frontend: i32,
}

/// Read `flags.dat` gates from a game root or data folder without writing.
pub fn read_flags_reference(root: &Path) -> Option<FlagsReference> {
    let resolved = normalize_root(root).ok()?;
    let path = find_child_ci(&resolved.game_root, "flags.dat")?;
    let bytes = fs::read(path).ok()?;
    let flags = crate::audio::flags::FlagsFile::parse(&bytes).ok()?;
    Some(FlagsReference {
        sfx: flags.sfx,
        music: flags.music,
        frontend: flags.frontend,
    })
}
