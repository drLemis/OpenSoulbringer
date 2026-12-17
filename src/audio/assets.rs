//! Asset path resolution for WAV, voice, music, and intro files.
//!
//! Paths are always composed directly from the game root and the language
//! directory from `lang.dat`; the original process-wide `chdir` pattern is
//! intentionally not reproduced. Lookups walk path components and compare
//! names case-insensitively so callers work on case-sensitive filesystems too.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::data::lang::{LangSelector, load_lang_dat};

use super::error::{AudioError, AudioResult};
use super::tables::{WavTable, WsfxTable};

/// Maximum number of voice parts for one line (`a` through `z`).
pub const MAX_VOICE_PARTS: usize = 26;

/// Return the part letter for a zero-based part index (`0 -> 'a'`).
pub fn voice_part_letter(index: usize) -> Option<char> {
    if index < MAX_VOICE_PARTS {
        Some(char::from(b'a' + index as u8))
    } else {
        None
    }
}

/// Return the voice basename `<line-id><letter>.wav`.
pub fn voice_file_name(line_id: &str, part: char) -> String {
    format!("{line_id}{part}.wav")
}

/// Return the voice path relative to the game root:
/// `data/wavs/vo/<language>/<line-id><letter>.wav`.
pub fn voice_relative_path(language_dir: &str, line_id: &str, part: char) -> PathBuf {
    Path::new("data")
        .join("wavs")
        .join("vo")
        .join(language_dir)
        .join(voice_file_name(line_id, part))
}

/// Return the full voice path under `game_root`.
pub fn voice_file_path(game_root: &Path, language_dir: &str, line_id: &str, part: char) -> PathBuf {
    game_root.join(voice_relative_path(language_dir, line_id, part))
}

/// Return the primary music path relative to the game root.
pub fn music_relative_path(file_name: &str) -> PathBuf {
    Path::new("data").join("wavs").join("music").join(file_name)
}

/// Return an SFX path relative to the game root.
pub fn sfx_relative_path(file_name: &str) -> PathBuf {
    Path::new("data").join("wavs").join(file_name)
}

/// Return `true` when a relative asset name contains only normal components.
pub fn is_safe_asset_name(name: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    let path = Path::new(name);
    let mut components = path.components();
    let mut any = false;
    for component in components.by_ref() {
        match component {
            Component::Normal(_) => any = true,
            _ => return false,
        }
    }
    any
}

/// Resolve `relative` under `base`, matching each component case-insensitively.
///
/// Returns `None` when any component is missing, unsafe (absolute or `..`), or
/// not valid UTF-8.
pub fn resolve_relative_case_insensitive(base: &Path, relative: &Path) -> Option<PathBuf> {
    if relative.is_absolute() {
        return None;
    }
    let mut current = base.to_path_buf();
    for component in relative.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(name) => {
                let name = name.to_str()?;
                current = resolve_component(&current, name)?;
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(current)
}

fn resolve_component(dir: &Path, name: &str) -> Option<PathBuf> {
    let wanted = name.to_ascii_lowercase();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(candidate) = entry.file_name().to_str() {
                if candidate.to_ascii_lowercase() == wanted {
                    return Some(entry.path());
                }
            }
        }
    }
    let exact = dir.join(name);
    if exact.exists() {
        return Some(exact);
    }
    None
}

/// Case-insensitive asset resolver rooted at the game folder (the folder that
/// contains `data/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioAssets {
    game_root: PathBuf,
}

impl AudioAssets {
    /// Create a resolver for a game root folder that contains `data/`.
    pub fn new(game_root: impl Into<PathBuf>) -> Self {
        Self {
            game_root: game_root.into(),
        }
    }

    /// Return the configured game root.
    pub fn game_root(&self) -> &Path {
        &self.game_root
    }

    /// Return the lexical `data` directory.
    pub fn data_dir(&self) -> PathBuf {
        self.game_root.join("data")
    }

    /// Return the lexical `data/wavs` directory.
    pub fn wavs_dir(&self) -> PathBuf {
        self.data_dir().join("wavs")
    }

    /// Return the lexical `data/wavs/music` directory.
    pub fn music_dir(&self) -> PathBuf {
        self.wavs_dir().join("music")
    }

    /// Return the lexical `data/wavs/vo` directory.
    pub fn vo_root_dir(&self) -> PathBuf {
        self.wavs_dir().join("vo")
    }

    /// Return the lexical voice directory for a language directory name.
    pub fn voice_dir(&self, language_dir: &str) -> PathBuf {
        self.vo_root_dir().join(language_dir)
    }

    /// Load `data/lang.dat` and return the selected language directory and
    /// key prefix.
    pub fn load_language(&self) -> AudioResult<LangSelector> {
        let relative = Path::new("data").join("lang.dat");
        let path = resolve_relative_case_insensitive(&self.game_root, &relative)
            .unwrap_or_else(|| self.data_dir().join("lang.dat"));
        load_lang_dat(&path).map_err(AudioError::from_data)
    }

    /// Resolve the voice directory for a language directory name,
    /// case-insensitively.
    pub fn resolve_voice_dir(&self, language_dir: &str) -> Option<PathBuf> {
        if !is_safe_asset_name(language_dir)
            || language_dir.contains('/')
            || language_dir.contains('\\')
        {
            return None;
        }
        let relative = Path::new("data").join("wavs").join("vo").join(language_dir);
        resolve_relative_case_insensitive(&self.game_root, &relative)
    }

    /// Resolve an SFX WAV basename under `data/wavs/`, case-insensitively.
    pub fn resolve_sfx_file(&self, name: &str) -> Option<PathBuf> {
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") || !is_safe_asset_name(name) {
            return None;
        }
        let relative = Path::new("data").join("wavs").join(name);
        resolve_relative_case_insensitive(&self.game_root, &relative)
    }

    /// Resolve a music WAV under `data/wavs/music/`, then fall back to
    /// `data/wavs/MUSIC/` on case-sensitive filesystems.
    pub fn resolve_music_file(&self, name: &str) -> Option<PathBuf> {
        let name = name.trim();
        if name.is_empty() || !is_safe_asset_name(name) {
            return None;
        }
        for directory in ["music", "MUSIC"] {
            let relative = Path::new("data").join("wavs").join(directory).join(name);
            if let Some(path) = resolve_relative_case_insensitive(&self.game_root, &relative) {
                return Some(path);
            }
        }
        None
    }

    /// Resolve `<line-id><letter>.wav` under `data/wavs/vo/<language>/`,
    /// case-insensitively.
    pub fn resolve_voice_file(
        &self,
        language_dir: &str,
        line_id: &str,
        part: char,
    ) -> Option<PathBuf> {
        if line_id.trim().is_empty()
            || line_id.contains('/')
            || line_id.contains('\\')
            || !part.is_ascii_alphabetic()
        {
            return None;
        }
        if !is_safe_asset_name(language_dir)
            || language_dir.contains('/')
            || language_dir.contains('\\')
        {
            return None;
        }
        let relative = voice_relative_path(language_dir, line_id, part);
        resolve_relative_case_insensitive(&self.game_root, &relative)
    }

    /// Resolve `intro.bik`: try `data/intro.bik`, then `<game_root>/intro.bik`.
    pub fn intro_bik_path(&self) -> Option<PathBuf> {
        for relative in [
            Path::new("data").join("intro.bik"),
            PathBuf::from("intro.bik"),
        ] {
            if let Some(path) = resolve_relative_case_insensitive(&self.game_root, &relative) {
                if path.is_file() {
                    return Some(path);
                }
            }
        }
        None
    }

    /// Check `wavs.dat` and `wsfx.dat` references against `data/wavs/`.
    pub fn missing_report(&self, wavs: &WavTable, wsfx: &WsfxTable) -> AudioResult<MissingReport> {
        let wavs_dir =
            resolve_relative_case_insensitive(&self.game_root, &Path::new("data").join("wavs"))
                .unwrap_or_else(|| self.wavs_dir());
        let wav_rows = wavs
            .missing_files_in_dir(&wavs_dir)?
            .into_iter()
            .map(|entry| MissingWavRow {
                row: entry.row,
                id: entry.id,
                file: entry.wav_file.unwrap_or_default(),
            })
            .collect();
        let wsfx_records = wsfx
            .missing_files_in_dir(&wavs_dir)?
            .into_iter()
            .map(|record| MissingWsfxRecord {
                row: record.row,
                wav: record.wav,
                area: record.area,
                level: record.level,
            })
            .collect();
        Ok(MissingReport {
            wav_rows,
            wsfx_records,
        })
    }
}

/// Missing `wavs.dat` row summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingWavRow {
    pub row: usize,
    pub id: String,
    pub file: String,
}

/// Missing `wsfx.dat` record summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingWsfxRecord {
    pub row: usize,
    pub wav: String,
    pub area: String,
    pub level: String,
}

/// Missing asset report for the parsed sound tables.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissingReport {
    pub wav_rows: Vec<MissingWavRow>,
    pub wsfx_records: Vec<MissingWsfxRecord>,
}

impl MissingReport {
    /// Return `true` when no referenced asset is missing.
    pub fn is_empty(&self) -> bool {
        self.wav_rows.is_empty() && self.wsfx_records.is_empty()
    }
}

/// Track asset names that failed to resolve during playback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MissingAssetTracker {
    sfx: Vec<String>,
    music: Vec<String>,
}

impl MissingAssetTracker {
    /// Record a missing SFX name once, case-insensitively.
    pub fn record_sfx(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if !self.sfx.iter().any(|seen| seen.eq_ignore_ascii_case(name)) {
            self.sfx.push(name.to_owned());
        }
    }

    /// Record a missing music name once, case-insensitively.
    pub fn record_music(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if !self
            .music
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
        {
            self.music.push(name.to_owned());
        }
    }

    /// Return recorded missing SFX names.
    pub fn missing_sfx(&self) -> &[String] {
        &self.sfx
    }

    /// Return recorded missing music names.
    pub fn missing_music(&self) -> &[String] {
        &self.music
    }
}
