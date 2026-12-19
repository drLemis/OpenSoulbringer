//! Shared application startup, save-target, UI-asset, audio, and rendering
//! helpers for the headless replay and windowed game-loop front ends.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::audio::{
    AudioAssets, AudioEngine, AudioEngineConfig, AudioError, AudioEvent, AudioEventKind,
    AudioVolumes, CutsceneEndReason, CutsceneEvent, CutsceneFrameSource, FlagsFile,
    SelectedSoundBackend, SfxPlayOptions, SoundBackend, VoiceStopReason, WavTable, load_flags,
    should_play_intro,
};
use crate::combat::CombatEvent;
use crate::config::root::find_child_ci;
use crate::config::{
    CliOverrides, Config, ConfigEnv, DisplaySection, LanguageSetting, QolSection, ResolveRequest,
    ResolvedConfig, SaveSection, normalize_root,
};
use crate::dialogue::{DIALOGUE_TICK_MS, load_uni_dictionary};
use crate::entity::CharacterId;
use crate::inventory::{ItemClass, ItemDef};
use crate::render3d::{
    CURSOR_DEST, HudMessageState, HudWeapon, HudWeaponKind, quantize_rgb565_buffer,
};
use crate::renderer::{
    Color, FilterMode, PresentOptions, PresentRect, Quad, Rect, Renderer, RgbaFrame, TextureId,
    UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH, present_rect,
};
use crate::save::{
    QUICKSAVE_METADATA_FILE_NAME, QuickSaveMetadata, SaveDat, WriteOptions,
    configured_quicksave_paths, configured_save_dat_path, configured_slot_paths, resolve_data_dir,
    save_folder, write_file_with_options,
};
use crate::session::{GameSession, SessionConfig};
use crate::text::{
    DialogueRenderOptions, DialogueView as TextDialogueView, FontRole, HudView as TextHudView,
    TextStyle, TextUiAssets, choice_row_label, dialogue_screen_rects,
    draw_dialogue_screen_with_options, draw_hud_screen, draw_role_text,
};
use crate::world::{WorldRenderResources, draw_world_snapshot};

use super::terrain::TerrainView;

/// Application error with the process exit code that should be reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    /// Human-readable message printed to stderr after `error: `.
    pub message: String,
    /// Process exit code (2 for CLI/config/root errors, 1 for runtime errors).
    pub exit_code: i32,
}

impl AppError {
    /// CLI usage/option error (exit code 2).
    pub fn usage(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 2,
        }
    }

    /// Settings/config/root error (exit code 2).
    pub fn config(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 2,
        }
    }

    /// Runtime failure (exit code 1).
    pub fn runtime(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            exit_code: 1,
        }
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AppError {}

/// Result alias for application front ends.
pub type AppResult<T> = Result<T, AppError>;

/// Resolved settings plus normalized game/data paths.
#[derive(Debug, Clone)]
pub struct AppContext {
    /// Resolved shared settings with parity metadata.
    pub resolved: ResolvedConfig,
    /// Normalized game root that contains `data/` and `levels/`.
    pub game_root: PathBuf,
    /// Normalized data folder that contains `maps.dat`, `nwobj.dat`, `script/`.
    pub data_dir: PathBuf,
}

impl AppContext {
    /// Resolve settings from CLI overrides and process environment, then
    /// normalize the configured game root.
    pub fn from_cli(cli: CliOverrides) -> AppResult<Self> {
        let request = ResolveRequest {
            cli,
            env: ConfigEnv::from_process(),
        };
        let resolved =
            Config::resolve(&request).map_err(|error| AppError::config(error.to_string()))?;
        let configured = resolved.effective.data.root.clone();
        if configured.as_os_str().is_empty() {
            return Err(AppError::config(resolved.missing_data_root_message()));
        }
        if !configured.exists() {
            return Err(AppError::config(format!(
                "data root does not exist: {}",
                configured.display()
            )));
        }
        let normalized = normalize_root(&configured).map_err(|error| {
            AppError::config(format!(
                "data root '{}' is not a Soulbringer game or data folder: {error}",
                configured.display()
            ))
        })?;
        Ok(Self {
            resolved,
            game_root: normalized.game_root,
            data_dir: normalized.data_dir,
        })
    }

    /// Save directory override from `[save] dir`/`--save-dir`, when non-empty.
    pub fn save_dir_override(&self) -> Option<&Path> {
        let dir = &self.resolved.effective.save.dir;
        (!dir.as_os_str().is_empty()).then_some(dir.as_path())
    }

    /// Effective seed (`0` when no `--seed` was supplied).
    pub fn create_session(&self, seed: u64) -> AppResult<GameSession> {
        let mut session = GameSession::new(SessionConfig::new(&self.game_root).with_seed(seed))
            .map_err(|error| AppError::runtime(format!("session startup failed: {error}")))?;
        let language = self.resolved.effective.language.current;
        if let Some((language_name, prefix)) = language_selector(&self.data_dir, language) {
            if language != LanguageSetting::Auto || !language_name.eq_ignore_ascii_case("english") {
                session.dialogue_mut().set_language(language_name.clone());
                if let Some(dictionary) =
                    load_language_dictionary(&self.data_dir, &language_name, &prefix)
                {
                    session.dialogue_mut().set_dictionary(dictionary);
                }
            }
        }
        Ok(session)
    }

    /// Load a save target given as a slot number, a save folder name
    /// (`save-1`, `save0`, ...), or a directory path.
    pub fn load_save_target(&self, session: &mut GameSession, target: &str) -> AppResult<String> {
        load_save_target(session, &self.game_root, self.save_dir_override(), target)
    }

    /// Resolve the slot directory for `slot` using the optional save override.
    pub fn slot_paths(&self, slot: i32) -> crate::save::SavePaths {
        configured_slot_paths(&self.game_root, self.save_dir_override(), slot)
    }

    /// True when a slot directory for `slot` contains `s_main.sav`.
    pub fn slot_exists(&self, slot: i32) -> bool {
        self.slot_paths(slot).slot_dir.join("s_main.sav").is_file()
    }

    /// First populated save slot among menu slots `0..=4` and auto slot `-1`.
    pub fn default_load_target(&self) -> Option<String> {
        for slot in 0..=4i32 {
            if self.slot_exists(slot) {
                return Some(slot.to_string());
            }
        }
        if self.slot_exists(-1) {
            return Some("-1".to_owned());
        }
        None
    }

    /// Hardening options mapped from `[save] atomic` and `[save] backups`.
    pub fn write_options(&self) -> WriteOptions {
        write_options_from_save(&self.resolved.effective.save)
    }

    /// Whether `[save] quicksave` enables the dedicated QoL quicksave slot.
    pub fn quicksave_enabled(&self) -> bool {
        self.resolved.effective.save.quicksave
    }

    /// Save the session to a slot under the configured save directory using
    /// the resolved `[save]` hardening options. Returns the written slot dir.
    pub fn save_session_slot(
        &self,
        session: &mut GameSession,
        slot: i32,
        metadata: Option<(&str, i16, u32)>,
    ) -> AppResult<PathBuf> {
        let options = self.write_options();
        match self.save_dir_override() {
            None => {
                let result = match metadata {
                    Some((name, level, timestamp)) => session
                        .save_slot_with_metadata_with_options(
                            slot, name, level, timestamp, &options,
                        )
                        .map(|paths| paths.slot_dir),
                    None => session
                        .save_slot_with_options(slot, &options)
                        .map(|paths| paths.slot_dir),
                };
                result.map_err(|error| {
                    AppError::runtime(format!("save failed for slot {slot}: {error}"))
                })
            }
            Some(dir) => {
                let paths = configured_slot_paths(&self.game_root, Some(dir), slot);
                session
                    .save_to_path_with_options(&paths.slot_dir, &options)
                    .map_err(|error| {
                        AppError::runtime(format!(
                            "save failed to {}: {error}",
                            paths.slot_dir.display()
                        ))
                    })?;
                if let Some((name, level, timestamp)) = metadata {
                    if (0..crate::save::SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
                        let dat_path = configured_save_dat_path(&self.game_root, Some(dir));
                        let mut table = SaveDat::read_or_default(&dat_path).map_err(|error| {
                            AppError::runtime(format!(
                                "cannot read save metadata {}: {error}",
                                dat_path.display()
                            ))
                        })?;
                        table
                            .update_slot(slot as usize, name, level, timestamp)
                            .map_err(|error| {
                                AppError::runtime(format!(
                                    "cannot update save metadata {}: {error}",
                                    dat_path.display()
                                ))
                            })?;
                        table
                            .write_with_options(&dat_path, &options)
                            .map_err(|error| {
                                AppError::runtime(format!(
                                    "cannot write save metadata {}: {error}",
                                    dat_path.display()
                                ))
                            })?;
                    }
                }
                Ok(paths.slot_dir)
            }
        }
    }

    /// Save to the dedicated QoL quicksave slot with a sidecar metadata file,
    /// honoring `[save] dir`, `[save] atomic`, and `[save] backups`. Never
    /// touches original slots or `save.dat`.
    pub fn save_quick_session(&self, session: &mut GameSession) -> AppResult<PathBuf> {
        if !self.quicksave_enabled() {
            return Err(AppError::runtime(
                "quicksave is disabled ([save] quicksave = false)",
            ));
        }
        let options = self.write_options();
        match self.save_dir_override() {
            None => session
                .save_quick_with_options(&options)
                .map(|paths| paths.slot_dir)
                .map_err(|error| AppError::runtime(format!("quicksave failed: {error}"))),
            Some(dir) => {
                let paths = configured_quicksave_paths(&self.game_root, Some(dir));
                session
                    .save_to_path_with_options(&paths.slot_dir, &options)
                    .map_err(|error| {
                        AppError::runtime(format!(
                            "quicksave failed to {}: {error}",
                            paths.slot_dir.display()
                        ))
                    })?;
                let (area, map) = match session.map() {
                    Some(world) => (world.entry().level.clone(), world.entry().map_file.clone()),
                    None => (String::new(), String::new()),
                };
                let timestamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_secs())
                    .unwrap_or(0);
                let metadata = QuickSaveMetadata::new(
                    timestamp,
                    area,
                    map,
                    session.tick_count(),
                    session.seed(),
                    crate::VERSION,
                );
                let bytes = metadata.to_json().map_err(|error| {
                    AppError::runtime(format!("quicksave metadata failed: {error}"))
                })?;
                let metadata_path = paths.slot_dir.join(QUICKSAVE_METADATA_FILE_NAME);
                write_file_with_options(&metadata_path, &bytes, &options).map_err(|error| {
                    AppError::runtime(format!(
                        "cannot write quicksave metadata {}: {error}",
                        metadata_path.display()
                    ))
                })?;
                Ok(paths.slot_dir)
            }
        }
    }

    /// Load from the dedicated QoL quicksave slot. Empty slots, missing
    /// components, and corrupt metadata return clear errors and leave the live
    /// session unchanged.
    pub fn load_quick_session(&self, session: &mut GameSession) -> AppResult<String> {
        if !self.quicksave_enabled() {
            return Err(AppError::runtime(
                "quickload is disabled ([save] quicksave = false)",
            ));
        }
        match self.save_dir_override() {
            None => {
                session
                    .load_quick()
                    .map_err(|error| AppError::runtime(format!("quickload failed: {error}")))?;
                let dir = session.quicksave_paths().slot_dir;
                Ok(format!(
                    "slot {} ({})",
                    crate::save::QUICKSAVE_SLOT,
                    dir.display()
                ))
            }
            Some(dir) => {
                let paths = configured_quicksave_paths(&self.game_root, Some(dir));
                let metadata_path = paths.slot_dir.join(QUICKSAVE_METADATA_FILE_NAME);
                if metadata_path.is_file() {
                    let bytes = std::fs::read(&metadata_path).map_err(|error| {
                        AppError::runtime(format!(
                            "quickload failed: cannot read quicksave metadata {}: {error}",
                            metadata_path.display()
                        ))
                    })?;
                    QuickSaveMetadata::from_json(&bytes).map_err(|error| {
                        AppError::runtime(format!(
                            "quickload failed: invalid quicksave metadata: {error}"
                        ))
                    })?;
                }
                session.load_from_path(&paths.slot_dir).map_err(|error| {
                    AppError::runtime(format!(
                        "quickload failed for {}: {error}",
                        paths.slot_dir.display()
                    ))
                })?;
                Ok(format!(
                    "slot {} ({})",
                    crate::save::QUICKSAVE_SLOT,
                    paths.slot_dir.display()
                ))
            }
        }
    }
}

/// Map `[save] atomic` / `[save] backups` to save write options. Defaults
/// (`true`/`true`) equal [`WriteOptions::default`].
pub fn write_options_from_save(save: &SaveSection) -> WriteOptions {
    WriteOptions {
        atomic: save.atomic,
        backups: save.backups,
        backup_retention: crate::save::DEFAULT_BACKUP_RETENTION,
    }
}

/// Map `[qol] subtitle_contrast` to windowed dialogue presentation options.
pub fn dialogue_render_options_from_qol(qol: &QolSection) -> DialogueRenderOptions {
    DialogueRenderOptions::with_contrast(qol.subtitle_contrast)
}

/// Load a save target into `session`, returning a short description.
pub fn load_save_target(
    session: &mut GameSession,
    game_root: &Path,
    save_dir: Option<&Path>,
    target: &str,
) -> AppResult<String> {
    let target = target.trim();
    if target.is_empty() {
        return Err(AppError::usage(
            "--load requires a slot number, slot name, or directory",
        ));
    }
    if let Ok(slot) = target.parse::<i32>() {
        if let Some(dir) = save_dir {
            let paths = configured_slot_paths(game_root, Some(dir), slot);
            if paths.slot_dir.join("s_main.sav").is_file() {
                session.load_from_path(&paths.slot_dir).map_err(|error| {
                    AppError::runtime(format!(
                        "cannot load save slot {slot} from {}: {error}",
                        paths.slot_dir.display()
                    ))
                })?;
                return Ok(format!("slot {slot} ({})", paths.slot_dir.display()));
            }
            let fallback = crate::save::SavePaths::new(game_root, slot);
            if fallback.slot_dir.join("s_main.sav").is_file() {
                session
                    .load_from_path(&fallback.slot_dir)
                    .map_err(|error| {
                        AppError::runtime(format!(
                            "cannot load save slot {slot} from {}: {error}",
                            fallback.slot_dir.display()
                        ))
                    })?;
                return Ok(format!("slot {slot} ({})", fallback.slot_dir.display()));
            }
            return Err(AppError::runtime(format!(
                "save slot {slot} not found at {} or {}",
                paths.slot_dir.display(),
                fallback.slot_dir.display()
            )));
        }
        session.load_slot(slot).map_err(|error| {
            AppError::runtime(format!(
                "cannot load save slot {slot} under {}\\data\\save: {error}",
                game_root.display()
            ))
        })?;
        return Ok(format!("slot {slot}"));
    }

    let direct = Path::new(target);
    let candidate = if direct.is_dir() {
        Some(direct.to_path_buf())
    } else {
        let under_root = game_root.join(direct);
        under_root.is_dir().then_some(under_root)
    };
    if let Some(dir) = candidate {
        session.load_from_path(&dir).map_err(|error| {
            AppError::runtime(format!(
                "cannot load save directory {}: {error}",
                dir.display()
            ))
        })?;
        return Ok(dir.display().to_string());
    }

    let folder = match save_dir {
        Some(dir) => find_child_ci(dir, "save").unwrap_or_else(|| dir.join("save")),
        None => save_folder(game_root),
    };
    let default_folder = save_folder(game_root);
    let search_folders = if folder == default_folder {
        vec![folder.clone()]
    } else {
        vec![folder.clone(), default_folder.clone()]
    };
    for search in &search_folders {
        if let Some(found) = find_child_ci(search, target) {
            if found.is_dir() {
                session.load_from_path(&found).map_err(|error| {
                    AppError::runtime(format!(
                        "cannot load save directory {}: {error}",
                        found.display()
                    ))
                })?;
                return Ok(found.display().to_string());
            }
        }
    }
    Err(AppError::runtime(format!(
        "save '{target}' not found (searched {} and the current directory)",
        search_folders
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    )))
}

/// Resolve the active language directory name and `.uni` key prefix.
///
/// `LanguageSetting::Auto` follows `data/lang.dat` (case-insensitive lookup).
/// Explicit settings map to `data/lang/<language>` with the first letter as the
/// key prefix (`e`, `d`, `f`, `g`, `i`, `s`), without writing `lang.dat`.
pub fn language_selector(data_dir: &Path, language: LanguageSetting) -> Option<(String, String)> {
    if language == LanguageSetting::Auto {
        let lang_dat = find_child_ci(data_dir, "lang.dat")?;
        let selector = crate::data::lang::load_lang_dat(&lang_dat).ok()?;
        return Some((selector.language, selector.prefix));
    }
    let name = language.as_str().to_owned();
    let prefix = name.chars().next()?.to_string();
    Some((name, prefix))
}

fn load_language_dictionary(
    data_dir: &Path,
    language: &str,
    prefix: &str,
) -> Option<crate::dialogue::TextDictionary> {
    let lang_dir = data_dir.join("lang").join(language);
    let lower_prefix = prefix.to_ascii_lowercase();
    let path = find_child_ci(&lang_dir, &format!("{prefix}_stage1.uni"))
        .or_else(|| find_child_ci(&lang_dir, "Stage1.uni"))
        .or_else(|| find_child_ci(&lang_dir, "stage1.uni"))
        .or_else(|| {
            let entries = std::fs::read_dir(&lang_dir).ok()?;
            entries.flatten().find_map(|entry| {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                (name.starts_with(&lower_prefix)
                    && name.contains("stage1")
                    && name.ends_with(".uni"))
                .then(|| entry.path())
            })
        })?;
    load_uni_dictionary(&path, prefix).ok()
}

/// Apply resolved `[audio]` volumes and explicit voice language to the
/// session's own `AudioEngine<NullSoundBackend>`. Used by the windowed loop so
/// script audio commands and dialogue voice run with the configured mix.
/// Replay/headless runs keep the session audio runtime at its deterministic
/// defaults so replay snapshots and save/reload digests stay independent of
/// audio settings.
pub fn configure_session_audio(
    session: &mut GameSession,
    resolved: &ResolvedConfig,
    data_dir: &Path,
) {
    let language = resolved.effective.language.current;
    if language != LanguageSetting::Auto {
        if let Some((language_name, _)) = language_selector(data_dir, language) {
            session.audio_mut().set_voice_language(language_name);
        }
    }
    session.audio_mut().set_volumes(resolved.to_audio_volumes());
}

/// Load UI assets and override the localizer with the configured language's
/// `.uni` files when available. Missing language files keep the default
/// English localizer so the placeholder UI still renders.
pub fn load_ui_assets_for_language(
    renderer: &mut Renderer,
    data_dir: &Path,
    language: LanguageSetting,
) -> Result<TextUiAssets, String> {
    load_ui_assets_for_language_with_options(
        renderer,
        data_dir,
        language,
        crate::text::TextRenderOptions::default(),
    )
}

/// Load UI assets with language localization and explicit opt-in readability
/// text render options. Replay/headless paths keep the default options.
pub fn load_ui_assets_for_language_with_options(
    renderer: &mut Renderer,
    data_dir: &Path,
    language: LanguageSetting,
    text_options: crate::text::TextRenderOptions,
) -> Result<TextUiAssets, String> {
    let mut assets = load_ui_assets_with_options(renderer, data_dir, text_options)?;
    let Some((language_name, prefix)) = language_selector(data_dir, language) else {
        return Ok(assets);
    };
    if language_name.eq_ignore_ascii_case("english") {
        return Ok(assets);
    }
    let lang_dir = data_dir.join("lang").join(&language_name);
    if !lang_dir.is_dir() {
        return Ok(assets);
    }
    let mut localizer = crate::text::Localizer::new();
    let mut loaded = 0usize;
    for name in [
        format!("{prefix}_panel.uni"),
        format!("{prefix}_stage1.uni"),
        "stage1.uni".to_owned(),
    ] {
        if let Some(path) = find_child_ci(&lang_dir, &name) {
            if let Ok(added) = localizer.load_optional_uni(&path) {
                loaded += added;
            }
        }
    }
    if loaded > 0 {
        assets.localizer = localizer;
    }
    Ok(assets)
}

/// Load UI assets (fonts, glyph pages, localization, menu/HUD pages) when the
/// required files exist. Returns the reason when assets are unavailable.
pub fn load_ui_assets(renderer: &mut Renderer, data_dir: &Path) -> Result<TextUiAssets, String> {
    TextUiAssets::load(renderer, data_dir).map_err(|error| error.to_string())
}

/// Load UI assets with explicit opt-in readability render options.
pub fn load_ui_assets_with_options(
    renderer: &mut Renderer,
    data_dir: &Path,
    text_options: crate::text::TextRenderOptions,
) -> Result<TextUiAssets, String> {
    TextUiAssets::load_with_options(renderer, data_dir, text_options)
        .map_err(|error| error.to_string())
}

fn health_fraction(character: &crate::entity::Character) -> f32 {
    if character.max_hp > 0 {
        f32::from(character.hp) / f32::from(character.max_hp)
    } else {
        0.0
    }
    .clamp(0.0, 1.0)
}

fn enemy_character_alive(session: &GameSession, id: CharacterId, player: CharacterId) -> bool {
    id != player
        && session
            .entities()
            .find_character(id)
            .is_some_and(|character| character.is_alive())
}

/// Resolve the enemy health fraction shown in the HUD.
///
/// Order: the player's explicit AI target when it is a living non-player
/// character, then the last living target damaged by the player in the recent
/// combat log, then the nearest living non-player character that is engaged in
/// combat or targeting the player. Dead targets are skipped so a kill clears or
/// moves the bar. Read-only: only session snapshots/entity/AI/combat state are
/// read.
pub fn enemy_health_from_session(session: &GameSession) -> Option<f32> {
    let player = session.entities().find_character_by_name("P")?;
    if !player.is_alive() {
        return None;
    }
    let player_id = player.id;
    let player_position = player.position;
    let target = player
        .ai
        .target
        .filter(|id| enemy_character_alive(session, *id, player_id))
        .or_else(|| {
            session
                .recent_combat_events()
                .iter()
                .rev()
                .find_map(|event| match event {
                    CombatEvent::DamageApplied {
                        target,
                        source: Some(source),
                        ..
                    } if *source == player_id.0 => {
                        let id = CharacterId(*target);
                        enemy_character_alive(session, id, player_id).then_some(id)
                    }
                    _ => None,
                })
        })
        .or_else(|| {
            let actors: Vec<_> = session.ai().actors().collect();
            let player_actor_id = actors
                .iter()
                .find(|actor| actor.character.0 == player_id.0)
                .map(|actor| actor.id);
            let actor_character = |actor_id: crate::ai::ActorId| {
                actors
                    .iter()
                    .find(|actor| actor.id == actor_id)
                    .map(|actor| CharacterId(actor.character.0))
            };
            let engaged: std::collections::BTreeSet<CharacterId> = actors
                .iter()
                .filter_map(|actor| {
                    let id = CharacterId(actor.character.0);
                    if id == player_id || !enemy_character_alive(session, id, player_id) {
                        return None;
                    }
                    let targeting_player = actor
                        .target
                        .and_then(actor_character)
                        .is_some_and(|target| target == player_id)
                        || player_actor_id
                            .is_some_and(|player_actor| actor.target == Some(player_actor));
                    let character_targets_player = session
                        .entities()
                        .find_character(id)
                        .and_then(|character| character.ai.target)
                        .is_some_and(|target| target == player_id);
                    (actor.in_combat() || targeting_player || character_targets_player)
                        .then_some(id)
                })
                .collect();
            session
                .entities()
                .characters()
                .filter(|character| engaged.contains(&character.id))
                .min_by(|left, right| {
                    let distance = |character: &crate::entity::Character| {
                        let dx = i64::from(i32::from(character.position.x))
                            - i64::from(i32::from(player_position.x));
                        let dy = i64::from(i32::from(character.position.y))
                            - i64::from(i32::from(player_position.y));
                        dx * dx + dy * dy
                    };
                    distance(left)
                        .cmp(&distance(right))
                        .then_with(|| left.id.cmp(&right.id))
                })
                .map(|character| character.id)
        })?;
    session
        .entities()
        .find_character(target)
        .filter(|character| character.is_alive())
        .map(health_fraction)
}

/// Active HUD messages in script order, skipping empty/expired entries.
pub fn hud_messages_from_session(session: &GameSession) -> Vec<HudMessageState> {
    session
        .presentation()
        .hud_messages
        .iter()
        .filter(|message| {
            !message.text.trim().is_empty() && message.remaining_ticks.unwrap_or(1) > 0
        })
        .map(|message| HudMessageState {
            text: message.text.clone(),
            remaining_ticks: message.remaining_ticks,
        })
        .collect()
}

/// Latest active HUD message text used by the legacy text HUD box.
pub fn active_hud_message_from_session(session: &GameSession) -> Option<String> {
    session
        .presentation()
        .hud_messages
        .iter()
        .rev()
        .find(|message| !message.text.trim().is_empty() && message.remaining_ticks.unwrap_or(1) > 0)
        .map(|message| message.text.clone())
}

fn weapon_kind_for_def(def: &ItemDef) -> HudWeaponKind {
    if def.class == ItemClass::Bow {
        return match def.ammo_class {
            2 => HudWeaponKind::Crossbow,
            _ => HudWeaponKind::Bow,
        };
    }
    match def.flags.weapon_subtype() {
        Some(0) | Some(1) => HudWeaponKind::Sword,
        Some(2) => HudWeaponKind::Dagger,
        Some(3) => HudWeaponKind::Axe,
        Some(4) => HudWeaponKind::Blunt,
        Some(5) => HudWeaponKind::Spear,
        _ if def.class == ItemClass::MeleeWeapon => HudWeaponKind::Other,
        _ => HudWeaponKind::Other,
    }
}

fn weapon_variant(object_id: &str) -> u8 {
    let mut hash: u32 = 2_166_136_261;
    for byte in object_id.bytes() {
        hash ^= u32::from(byte.to_ascii_lowercase());
        hash = hash.wrapping_mul(16_777_619);
    }
    (hash % 4) as u8
}

/// Resolve the equipped/held item shown in the HUD weapon box.
///
/// The right-hand `held` slot (`+0x174`) is preferred because `MakeHeld`
/// updates it immediately; the equipped/drawn mirror (`+0x178`) is the
/// fallback. A non-weapon held item still renders through the generic item
/// marker. Read-only from the session inventory/pool/item database.
pub fn hud_weapon_from_session(session: &GameSession) -> Option<HudWeapon> {
    let inventory = session.character_inventory("P")?;
    let equipment = &inventory.equipment;
    let (item_id, held) = if let Some(id) = equipment.held {
        (id, true)
    } else if let Some(id) = equipment.equipped_mirror {
        (id, false)
    } else {
        return None;
    };
    let instance = session.items().get_active(item_id).ok()?;
    let def = session.item_db().get(instance.def_ref)?;
    let name_key = {
        let identified = def.identified_name_key.trim();
        if identified.is_empty() {
            def.unidentified_name_key.trim()
        } else {
            identified
        }
    };
    Some(HudWeapon {
        item_id: Some(item_id.0),
        object_id: def.id.clone(),
        name_key: name_key.to_owned(),
        kind: weapon_kind_for_def(def),
        held,
        variant: weapon_variant(&def.id),
    })
}

/// Compass needle heading in radians clockwise from screen up.
///
/// The needle reflects the player's facing with north (`-PI/2`) pointing up.
/// The exact original compass/trapped-needle rule remains open research.
pub fn compass_needle_from_session(session: &GameSession) -> f32 {
    let facing = session
        .entities()
        .find_character_by_name("P")
        .map(|character| character.facing)
        .filter(|facing| facing.is_finite())
        .unwrap_or(0.0);
    let angle = facing + std::f32::consts::FRAC_PI_2;
    let two_pi = std::f32::consts::TAU;
    let mut wrapped = (angle + std::f32::consts::PI).rem_euclid(two_pi) - std::f32::consts::PI;
    if wrapped == -std::f32::consts::PI {
        wrapped = std::f32::consts::PI;
    }
    wrapped
}

/// Build the HUD view from the live session player character.
pub fn hud_view_from_session(session: &GameSession) -> TextHudView {
    let player = session.entities().find_character_by_name("P");
    let health = player.map(health_fraction).unwrap_or(1.0);
    let mana = player
        .map(|character| {
            if character.secondary[1] > 0 {
                f32::from(character.secondary[0]) / f32::from(character.secondary[1])
            } else {
                1.0
            }
        })
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    TextHudView {
        health,
        mana,
        enemy_health: enemy_health_from_session(session),
        message: active_hud_message_from_session(session),
    }
}

/// True when the HUD and its software cursor are visible. `PhotoOn` hides the
/// gameplay HUD for a clean photo view, and the original conversation/cutscene
/// presentation hides the HUD while `Widescreen` is active or dialogue speech
/// or a choice menu is on screen. Normal gameplay restores it when the cutscene
/// ends.
pub fn hud_visible_from_session(session: &GameSession) -> bool {
    let presentation = session.presentation();
    let dialogue = session.dialogue();
    !presentation.ui_toggles.photo_mode
        && !dialogue.widescreen()
        && !dialogue.is_speaking()
        && !dialogue.menu_active()
}

/// True when interactive world overlays (target marker, hover/selection
/// brackets, and fallback markers) may draw. Cutscenes, dialogue,
/// `PlayerControl off`, and scripted player control hide them along with the
/// HUD; normal gameplay restores them.
pub fn world_markers_visible_from_session(session: &GameSession) -> bool {
    hud_visible_from_session(session) && !session.player_input_locked()
}

/// Draw the full-canvas fade overlay from `session.presentation().fade`.
///
/// The overlay is black with alpha derived from the fade level (`0..=100`).
/// A transparent fade issues no draw command so existing parity frames stay
/// byte-identical.
pub fn draw_fade_overlay(renderer: &mut Renderer, session: &GameSession) -> Result<(), String> {
    let fade = &session.presentation().fade;
    if !fade.is_visible() {
        return Ok(());
    }
    let alpha = fade.alpha();
    if alpha == 0 {
        return Ok(());
    }
    renderer
        .draw_ui_rect(
            Rect::new(0.0, 0.0, UI_CANVAS_WIDTH as f32, UI_CANVAS_HEIGHT as f32),
            Color::rgba(0, 0, 0, alpha),
        )
        .map_err(|error| format!("fade overlay draw failed: {error}"))
}

/// Teleport point names on the active map (`tele.dat` order).
pub fn teleport_name_labels(session: &GameSession) -> Vec<String> {
    session
        .map()
        .map(|world| {
            world
                .text()
                .tele
                .iter()
                .map(|point| point.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Draw the `ShowTeleportNames` debug overlay when enabled.
pub fn draw_teleport_names_overlay(
    renderer: &mut Renderer,
    session: &GameSession,
    ui: Option<&TextUiAssets>,
) -> Result<(), String> {
    if !session.presentation().ui_toggles.teleport_names_visible {
        return Ok(());
    }
    let labels = teleport_name_labels(session);
    if labels.is_empty() {
        return Ok(());
    }
    let scale = ui.map(|assets| assets.text_scale()).unwrap_or(1.0);
    let row_height = if scale == 1.0 {
        16.0f32
    } else {
        ui.and_then(|assets| assets.fonts.role(FontRole::Tooltip, 640))
            .map(|font| font.scaled_line_height() + 2.0)
            .unwrap_or(16.0 * scale)
            .max(16.0)
    };
    let max_rows = ((480.0 - 16.0) / row_height).floor().max(1.0) as usize;
    let rows = labels.len().min(12).min(max_rows);
    let panel_width = 240.0f32;
    renderer
        .draw_ui_rect(
            Rect::new(8.0, 8.0, panel_width, rows as f32 * row_height + 6.0),
            Color::rgba(8, 10, 16, 190),
        )
        .map_err(|error| format!("teleport names panel draw failed: {error}"))?;
    for (index, label) in labels.iter().take(rows).enumerate() {
        let y = 11.0 + index as f32 * row_height;
        renderer
            .draw_ui_rect(
                Rect::new(14.0, y + 4.0, 6.0, 6.0),
                Color::rgb(140, 220, 255),
            )
            .map_err(|error| format!("teleport name marker draw failed: {error}"))?;
        if let Some(assets) = ui {
            let rect = Rect::new(26.0, y, panel_width - 24.0, row_height);
            draw_role_text(
                renderer,
                assets,
                FontRole::Tooltip,
                640,
                label,
                rect,
                &TextStyle::left().with_color(Color::WHITE),
            )
            .map_err(|error| format!("teleport name text draw failed: {error}"))?;
        }
    }
    Ok(())
}

/// Draw the active script HUD message box over the render3d HUD.
pub fn draw_hud_message_overlay(
    renderer: &mut Renderer,
    session: &GameSession,
    ui: Option<&TextUiAssets>,
) -> Result<(), String> {
    if !hud_visible_from_session(session) {
        return Ok(());
    }
    let Some(message) = session.presentation().hud_messages.last() else {
        return Ok(());
    };
    let Some(assets) = ui else {
        return Ok(());
    };
    let scale = assets.text_scale();
    let (box_rect, text_rect) = if scale == 1.0 {
        let box_rect = Rect::new(140.0, 390.0, 360.0, 22.0);
        (
            box_rect,
            Rect::new(
                box_rect.x + 4.0,
                box_rect.y + 2.0,
                box_rect.width - 8.0,
                box_rect.height - 4.0,
            ),
        )
    } else {
        crate::text::scaled_hud_message_box_rects(assets, &message.text, 360.0, 412.0)
    };
    renderer
        .draw_ui_rect(box_rect, Color::rgba(12, 10, 16, 230))
        .map_err(|error| format!("HUD message box draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(box_rect.x, box_rect.y, box_rect.width, 1.0),
            Color::rgb(168, 138, 72),
        )
        .map_err(|error| format!("HUD message border draw failed: {error}"))?;
    draw_role_text(
        renderer,
        assets,
        FontRole::Tooltip,
        640,
        &message.text,
        text_rect,
        &TextStyle::centered().with_color(Color::WHITE),
    )
    .map_err(|error| format!("HUD message text draw failed: {error}"))?;
    Ok(())
}

/// Build a text-overlay dialogue view from the live session, or `None` when no
/// line or choice menu is active.
pub fn dialogue_view_from_session(
    session: &GameSession,
    hovered_row: Option<usize>,
    number_choices: bool,
) -> Option<TextDialogueView> {
    let view = session.dialogue_view();
    if !(view.menu_active || (view.speaking && view.current_text.is_some())) {
        return None;
    }
    let text = view.current_text.unwrap_or_default();
    // The original renderer draws choice rows only while the menu-active flag
    // (`0x0213f444`) is set, never alongside a speaking line.
    let choices = if view.menu_active {
        view.choices
            .iter()
            .enumerate()
            .map(|(index, choice)| choice_row_label(index, &choice.text, number_choices))
            .collect()
    } else {
        Vec::new()
    };
    Some(TextDialogueView {
        text,
        speaker_left: false,
        choices,
        hovered_choice: hovered_row.or(view.selected_row),
        portrait_texture: None,
    })
}

/// Measured choice row rectangles for the active dialogue in `session`.
/// Uses the same text metrics and stacking as the dialogue renderer, so hover
/// and click hit tests follow wrapped rows.
pub fn dialogue_choice_rects_from_session(
    session: &GameSession,
    ui: Option<&TextUiAssets>,
    number_choices: bool,
) -> Vec<Rect> {
    let Some(assets) = ui else {
        return Vec::new();
    };
    let Some(dialogue) = dialogue_view_from_session(session, None, number_choices) else {
        return Vec::new();
    };
    dialogue_screen_rects(assets, &dialogue).choice_rects
}

/// Draw the HUD and active dialogue overlay onto the current renderer frame
/// with the original (default) dialogue presentation.
pub fn draw_session_overlays(
    renderer: &mut Renderer,
    session: &GameSession,
    ui: Option<&TextUiAssets>,
    hovered_row: Option<usize>,
    number_choices: bool,
) -> Result<(), String> {
    draw_session_overlays_with_options(
        renderer,
        session,
        ui,
        hovered_row,
        number_choices,
        DialogueRenderOptions::default(),
    )
}

/// Draw only the active dialogue overlay (no text HUD) onto the current
/// renderer frame. Used when the render3d HUD/cursor composition already drew
/// the original HUD, so the text HUD does not double-draw.
pub fn draw_session_dialogue_overlay_with_options(
    renderer: &mut Renderer,
    session: &GameSession,
    ui: Option<&TextUiAssets>,
    hovered_row: Option<usize>,
    number_choices: bool,
    render_options: DialogueRenderOptions,
) -> Result<(), String> {
    let Some(assets) = ui else {
        return Ok(());
    };
    if let Some(mut dialogue) = dialogue_view_from_session(session, hovered_row, number_choices) {
        let portrait = session.dialogue_view().portrait;
        dialogue.portrait_texture = assets.portrait_texture(renderer, portrait.as_deref());
        draw_dialogue_screen_with_options(renderer, assets, &dialogue, &render_options)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Draw the HUD and active dialogue overlay with windowed QoL presentation
/// options. Replay/headless paths always use the default options.
pub fn draw_session_overlays_with_options(
    renderer: &mut Renderer,
    session: &GameSession,
    ui: Option<&TextUiAssets>,
    hovered_row: Option<usize>,
    number_choices: bool,
    render_options: DialogueRenderOptions,
) -> Result<(), String> {
    let Some(assets) = ui else {
        return Ok(());
    };
    if hud_visible_from_session(session) {
        let mut hud = hud_view_from_session(session);
        if let Some(message) = hud.message.take() {
            hud.message = Some(assets.localizer.resolve(&message).into_owned());
        }
        draw_hud_screen(renderer, assets, &hud).map_err(|error| error.to_string())?;
    }
    if let Some(mut dialogue) = dialogue_view_from_session(session, hovered_row, number_choices) {
        let portrait = session.dialogue_view().portrait;
        dialogue.portrait_texture = assets.portrait_texture(renderer, portrait.as_deref());
        draw_dialogue_screen_with_options(renderer, assets, &dialogue, &render_options)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Render one headless frame of the current session (wave-2 terrain scene or
/// fallback world preview + overlays). When `terrain` is present the full
/// wave-2 scene (terrain, objects, sprites, snow, render3d HUD/cursor) is
/// drawn over a black clear, only the dialogue text overlay is drawn on top,
/// and the frame receives the RGB565 output quantization used by the reference
/// 16-bit surface. Otherwise the legacy orthographic preview and text HUD are
/// drawn.
pub fn render_session_frame(
    renderer: &mut Renderer,
    session: &GameSession,
    terrain: Option<&mut TerrainView>,
    world_resources: Option<&WorldRenderResources>,
    ui: Option<&TextUiAssets>,
    hovered_row: Option<usize>,
    number_choices: bool,
) -> AppResult<RgbaFrame> {
    let mut terrain_scene = false;
    renderer
        .begin_frame()
        .map_err(|error| AppError::runtime(format!("renderer begin_frame failed: {error}")))?;
    match terrain {
        Some(terrain) => {
            terrain_scene = true;
            renderer
                .clear(Color::BLACK)
                .map_err(|error| AppError::runtime(format!("renderer clear failed: {error}")))?;
            terrain
                .draw_scene(renderer, session, Some(CURSOR_DEST))
                .map_err(AppError::runtime)?;
            if terrain.render3d_hud_enabled() {
                draw_session_dialogue_overlay_with_options(
                    renderer,
                    session,
                    ui,
                    hovered_row,
                    number_choices,
                    DialogueRenderOptions::default(),
                )
                .map_err(AppError::runtime)?;
                draw_hud_message_overlay(renderer, session, ui).map_err(AppError::runtime)?;
            } else {
                draw_session_overlays(renderer, session, ui, hovered_row, number_choices)
                    .map_err(AppError::runtime)?;
            }
            draw_teleport_names_overlay(renderer, session, ui).map_err(AppError::runtime)?;
        }
        None => {
            let snapshot = session.map_snapshot().map_err(|error| {
                AppError::runtime(format!("cannot snapshot active map: {error}"))
            })?;
            renderer
                .clear(Color::rgb(12, 14, 20))
                .map_err(|error| AppError::runtime(format!("renderer clear failed: {error}")))?;
            draw_world_snapshot(renderer, &snapshot, world_resources)
                .map_err(|error| AppError::runtime(format!("world draw failed: {error}")))?;
            draw_session_overlays(renderer, session, ui, hovered_row, number_choices)
                .map_err(AppError::runtime)?;
            draw_teleport_names_overlay(renderer, session, ui).map_err(AppError::runtime)?;
        }
    }
    draw_fade_overlay(renderer, session).map_err(AppError::runtime)?;
    let frame = renderer
        .end_frame()
        .map_err(|error| AppError::runtime(format!("renderer end_frame failed: {error}")))?;
    if terrain_scene {
        let pixels = quantize_rgb565_buffer(frame.pixels());
        RgbaFrame::new(frame.width(), frame.height(), pixels)
            .map_err(|error| AppError::runtime(format!("frame quantization failed: {error}")))
    } else {
        Ok(frame)
    }
}

/// Map resolved display present-pass QoL settings to renderer presenter
/// options. The default config maps to all-off (original linear stretch).
pub fn present_options_from_display(display: &DisplaySection) -> PresentOptions {
    PresentOptions {
        keep_aspect: display.keep_aspect,
        integer_scale: display.integer_scale,
        sharp_bilinear: display.sharp_bilinear,
    }
}

/// Map resolved display and opt-in readability QoL settings to presenter
/// options. Non-default UI text readability enables the sharp-bilinear
/// present shader so scaled text stays crisp in the window; the default
/// config still maps to the original linear stretch.
pub fn present_options_from_display_and_qol(
    display: &DisplaySection,
    qol: &QolSection,
) -> PresentOptions {
    let mut options = present_options_from_display(display);
    if qol.ui_text_scale != 1.0 || qol.ui_text_contrast {
        options.sharp_bilinear = true;
    }
    options
}

/// Present frame-limit interval. `0` returns `None` for uncapped/original
/// pacing; positive values convert FPS to nanoseconds without truncating to
/// whole milliseconds.
pub fn frame_limit_interval(frame_limit: u32) -> Option<Duration> {
    (frame_limit > 0).then(|| Duration::from_nanos(1_000_000_000 / u64::from(frame_limit)))
}

/// Map a window client position into the fixed 640x480 UI canvas, accounting
/// for the present-pass destination rectangle (letterbox/integer-scale bars).
pub fn cursor_to_canvas(
    cursor: (f64, f64),
    source_size: (u32, u32),
    surface_size: (u32, u32),
    options: PresentOptions,
) -> (f32, f32) {
    let rect: PresentRect = present_rect(
        source_size.0,
        source_size.1,
        surface_size.0,
        surface_size.1,
        options,
    );
    if rect.width == 0 || rect.height == 0 {
        return (0.0, 0.0);
    }
    let rel_x = (cursor.0 - f64::from(rect.x)) / f64::from(rect.width);
    let rel_y = (cursor.1 - f64::from(rect.y)) / f64::from(rect.height);
    let x = (rel_x * f64::from(crate::renderer::UI_CANVAS_WIDTH)).clamp(0.0, 640.0) as f32;
    let y = (rel_y * f64::from(crate::renderer::UI_CANVAS_HEIGHT)).clamp(0.0, 480.0) as f32;
    (x, y)
}

/// Environment variable that overrides the windowed audio backend choice.
///
/// Values `null`, `off`, `none`, `disabled`, and `0` force the headless
/// [`NullSoundBackend`](crate::audio::NullSoundBackend). Values `real`,
/// `winmm`, `on`, and `1` try the real `winmm` device (with Null fallback).
/// Unset, empty, or any other value follows `flags.dat`: the real backend is
/// attempted only when `SFX` or `MUSIC` is non-zero.
pub const AUDIO_BACKEND_ENV: &str = "OPENSOULBRINGER_AUDIO";

/// Selected output backend for a windowed audio runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioBackendSelection {
    /// Use the deterministic Null backend without opening a device.
    Null,
    /// Try the real `winmm` backend and fall back to Null on failure.
    RealOrNull,
}

/// Decide whether the windowed runtime should try the real audio device.
///
/// Headless play and replay never call this path; they always use
/// [`AudioEngine::new`] with `NullSoundBackend`. Windowed play calls it with
/// the parsed `flags.dat` and the optional [`AUDIO_BACKEND_ENV`] value.
pub fn select_audio_backend(
    flags: &FlagsFile,
    env_override: Option<&str>,
) -> AudioBackendSelection {
    if let Some(value) = env_override {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "null" | "off" | "none" | "disabled" | "0" => return AudioBackendSelection::Null,
            "real" | "winmm" | "on" | "1" => return AudioBackendSelection::RealOrNull,
            _ => {}
        }
    }
    if flags.audio_initialized() {
        AudioBackendSelection::RealOrNull
    } else {
        AudioBackendSelection::Null
    }
}

fn audio_null_reason(flags: &FlagsFile, audio_env: Option<&str>) -> String {
    if let Some(value) = audio_env {
        let normalized = value.trim().to_ascii_lowercase();
        if matches!(
            normalized.as_str(),
            "null" | "off" | "none" | "disabled" | "0"
        ) {
            return format!("audio device disabled by {AUDIO_BACKEND_ENV}={value}");
        }
    }
    if !flags.audio_initialized() {
        return "audio disabled by flags.dat (SFX=0 and MUSIC=0)".to_owned();
    }
    "audio device disabled".to_owned()
}

/// Why the windowed intro cutscene was not started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntroSkipReason {
    /// Headless play/replay never presents cutscenes.
    HeadlessMode,
    /// The process-local "intro already played or skipped" flag is set.
    AlreadyPlayed,
    /// `--skip-intro` was passed on the command line.
    CliSkip,
    /// `flags.dat` has `FRONTEND=0` or is missing/invalid.
    FrontendDisabled,
    /// `data\intro.bik` does not exist under the game root.
    MissingAsset,
}

impl IntroSkipReason {
    /// Stable short label for diagnostics and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HeadlessMode => "headless",
            Self::AlreadyPlayed => "already_played",
            Self::CliSkip => "cli_skip",
            Self::FrontendDisabled => "frontend_disabled",
            Self::MissingAsset => "missing_asset",
        }
    }
}

/// Result of the windowed intro decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntroDecision {
    /// Play the cutscene from this `intro.bik` path.
    Play(PathBuf),
    /// Skip the cutscene for the given reason and continue to the menu/game.
    Skip(IntroSkipReason),
}

/// Resolve `data\intro.bik` (or `<game_root>\intro.bik`) without opening it.
pub fn resolve_intro_path(game_root: &Path) -> Option<PathBuf> {
    AudioAssets::new(game_root).intro_bik_path()
}

/// Decide whether windowed play should start the intro cutscene.
///
/// `FRONTEND=1` and no process-local played/skipped flag are required.
/// Headless play/replay, `--skip-intro`, and missing `data\intro.bik` skip it.
pub fn decide_intro(
    flags: &FlagsFile,
    already_played: bool,
    cli_skip: bool,
    headless: bool,
    intro_path: Option<PathBuf>,
) -> IntroDecision {
    if headless {
        return IntroDecision::Skip(IntroSkipReason::HeadlessMode);
    }
    if already_played {
        return IntroDecision::Skip(IntroSkipReason::AlreadyPlayed);
    }
    if cli_skip {
        return IntroDecision::Skip(IntroSkipReason::CliSkip);
    }
    if !should_play_intro(flags, already_played) {
        return IntroDecision::Skip(IntroSkipReason::FrontendDisabled);
    }
    match intro_path {
        Some(path) if path.is_file() => IntroDecision::Play(path),
        _ => IntroDecision::Skip(IntroSkipReason::MissingAsset),
    }
}

/// Fit a source frame into a canvas while preserving aspect ratio, centered.
pub fn fit_frame_rect(
    source_width: u32,
    source_height: u32,
    canvas_width: f32,
    canvas_height: f32,
) -> Rect {
    if source_width == 0 || source_height == 0 || canvas_width <= 0.0 || canvas_height <= 0.0 {
        return Rect::new(0.0, 0.0, 0.0, 0.0);
    }
    let source_width = source_width as f32;
    let source_height = source_height as f32;
    let scale = (canvas_width / source_width).min(canvas_height / source_height);
    let width = source_width * scale;
    let height = source_height * scale;
    Rect::new(
        (canvas_width - width) * 0.5,
        (canvas_height - height) * 0.5,
        width,
        height,
    )
}

/// Upload (or update) a tightly packed RGBA8 frame as a texture and draw it
/// fit onto the 640x480 UI canvas. Used by the windowed cutscene path; normal
/// game rendering, replay, and headless frames are unchanged.
pub fn present_rgba_frame(
    renderer: &mut Renderer,
    texture: &mut Option<TextureId>,
    uploaded_size: &mut Option<(u32, u32)>,
    source_width: u32,
    source_height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    if source_width == 0 || source_height == 0 {
        return Ok(());
    }
    let expected = (source_width as usize)
        .saturating_mul(source_height as usize)
        .saturating_mul(4);
    if rgba.len() != expected {
        return Err(format!(
            "RGBA frame has {} bytes, expected {expected} for {source_width}x{source_height}",
            rgba.len()
        ));
    }
    match (*texture, *uploaded_size) {
        (Some(id), Some((width, height))) if width == source_width && height == source_height => {
            renderer
                .update_texture_rgba(id, source_width, source_height, rgba)
                .map_err(|error| error.to_string())?;
        }
        _ => {
            if let Some(old) = texture.take() {
                let _ = renderer.release_texture(old);
            }
            let id = renderer
                .create_texture_rgba(source_width, source_height, rgba)
                .map_err(|error| error.to_string())?;
            *texture = Some(id);
            *uploaded_size = Some((source_width, source_height));
        }
    }
    let Some(texture_id) = *texture else {
        return Err("cutscene texture missing after upload".to_owned());
    };
    let (canvas_width, canvas_height) = renderer.ui_canvas_size();
    let dest = fit_frame_rect(
        source_width,
        source_height,
        canvas_width as f32,
        canvas_height as f32,
    );
    renderer
        .draw_ui_quad(&Quad::textured(texture_id, dest).with_filter(FilterMode::Linear))
        .map_err(|error| error.to_string())
}

/// Outcome of one intro/cutscene tick on [`AudioRuntime`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CutsceneTick {
    /// Playback started on this tick.
    pub started: bool,
    /// Index of the frame presented on this tick, when a new frame is current.
    pub frame_presented: Option<u32>,
    /// Input skipped the cutscene on this tick.
    pub skipped: bool,
    /// Playback reached EOF, skip, or an error.
    pub finished: bool,
    /// End reason reported with `Finished`.
    pub end_reason: Option<CutsceneEndReason>,
    /// Decoder error message, when the frame source failed.
    pub error: Option<String>,
}

fn load_flags_for_root(game_root: &Path) -> FlagsFile {
    let flags_path = find_child_ci(game_root, "flags.dat")
        .or_else(|| find_child_ci(&game_root.join("data"), "flags.dat"));
    flags_path
        .as_deref()
        .and_then(|path| load_flags(path).ok())
        .unwrap_or_else(|| FlagsFile::parse_str(""))
}

/// Audio runtime wired to the session for windowed play. Uses the real
/// `winmm` backend (with a clean Null fallback that records the device error)
/// when `flags.dat` enables `SFX`/`MUSIC`, and the deterministic
/// `NullSoundBackend` otherwise, in headless/replay modes, or when
/// [`AUDIO_BACKEND_ENV`] selects Null.
pub struct AudioRuntime {
    /// Audio engine with volumes, assets, and cutscene state configured.
    pub engine: AudioEngine<SelectedSoundBackend>,
    /// Parsed `flags.dat` (empty flags when the file is missing).
    flags: FlagsFile,
    /// Backend choice made at construction.
    backend_selection: AudioBackendSelection,
    /// Device error or Null-selection reason, for diagnostics/status.
    backend_diagnostic: Option<String>,
    /// Last voice line/part started through the dialogue route.
    last_voice: Option<(String, usize, u64)>,
    /// Configured gains from `[audio]` (before focus-loss mute).
    base_volumes: AudioVolumes,
    /// Whether focus-loss mute is enabled by `[audio] mute_on_focus_loss`.
    focus_mute_enabled: bool,
    /// True while the app has muted master volume due to focus loss.
    focus_muted: bool,
    /// Number of session audio-log events already forwarded to the real engine.
    forwarded_session_events: usize,
    /// Last session event forwarded, used to recover after the bounded log trims.
    last_forwarded_event: Option<AudioEvent>,
}

impl AudioRuntime {
    /// Initialize audio from `flags.dat`, config volumes, and optional tables.
    /// Missing files are tolerated; audio never blocks play.
    ///
    /// Reads [`AUDIO_BACKEND_ENV`] from the process environment.
    pub fn new(game_root: &Path, resolved: &ResolvedConfig, seed: u64) -> Self {
        let env_override = std::env::var(AUDIO_BACKEND_ENV).ok();
        Self::new_with_env(game_root, resolved, seed, env_override.as_deref())
    }

    /// Initialize audio with an explicit [`AUDIO_BACKEND_ENV`] override value.
    /// Tests use this to force the Null path without touching any device.
    pub fn new_with_env(
        game_root: &Path,
        resolved: &ResolvedConfig,
        seed: u64,
        audio_env: Option<&str>,
    ) -> Self {
        let flags = load_flags_for_root(game_root);
        let volumes = resolved.to_audio_volumes();
        let mut config = AudioEngineConfig::from_flags(&flags);
        config.volumes = volumes;
        config.seed = seed;
        let language = resolved.effective.language.current;
        if language != crate::config::LanguageSetting::Auto {
            config.voice_language = Some(language.as_str().to_owned());
        }
        let selection = select_audio_backend(&flags, audio_env);
        let (mut engine, backend_diagnostic) = match selection {
            AudioBackendSelection::RealOrNull => {
                let engine = AudioEngine::with_real_or_null_backend(config);
                let diagnostic = engine
                    .backend()
                    .fallback_error()
                    .map(|error| error.to_string());
                if let Some(message) = &diagnostic {
                    eprintln!(
                        "warning: audio device unavailable, using Null sound backend: {message}"
                    );
                }
                (engine, diagnostic)
            }
            AudioBackendSelection::Null => {
                let message = audio_null_reason(&flags, audio_env);
                let mut backend = SelectedSoundBackend::fallback(AudioError::new(message.clone()));
                backend.set_volumes(&config.volumes.sanitized());
                (AudioEngine::with_backend(config, backend), Some(message))
            }
        };
        let assets = AudioAssets::new(game_root);
        let wavs_path = find_child_ci(&game_root.join("data"), "wavs.dat")
            .or_else(|| find_child_ci(game_root, "wavs.dat"));
        if let Some(path) = wavs_path {
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(table) = WavTable::parse(&bytes) {
                    engine.apply_wav_table(&table);
                }
            }
        }
        engine.set_assets(assets);
        if language == crate::config::LanguageSetting::Auto {
            let _ = engine.load_voice_language();
        }
        Self {
            engine,
            flags,
            backend_selection: selection,
            backend_diagnostic,
            last_voice: None,
            base_volumes: volumes,
            focus_mute_enabled: resolved.effective.audio.mute_on_focus_loss,
            focus_muted: false,
            forwarded_session_events: 0,
            last_forwarded_event: None,
        }
    }

    /// Parsed `flags.dat` used for gates and the intro decision.
    pub fn flags(&self) -> &FlagsFile {
        &self.flags
    }

    /// Backend selection made at construction.
    pub fn backend_selection(&self) -> AudioBackendSelection {
        self.backend_selection
    }

    /// Device error or Null-selection reason, if any. Logged once at startup
    /// when the real device fails and available for status/diagnostics.
    pub fn backend_diagnostic(&self) -> Option<&str> {
        self.backend_diagnostic.as_deref()
    }

    /// True when the real `winmm` device thread is active.
    pub fn is_real_backend(&self) -> bool {
        self.engine.backend().is_real()
    }

    /// Configured audio gains from `[audio]` before any focus-loss mute.
    pub fn base_volumes(&self) -> AudioVolumes {
        self.base_volumes
    }

    /// True while focus-loss mute has zeroed the master bus.
    pub fn is_focus_muted(&self) -> bool {
        self.focus_muted
    }

    /// True when `[audio] mute_on_focus_loss` is enabled.
    pub fn focus_mute_enabled(&self) -> bool {
        self.focus_mute_enabled
    }

    /// Apply configured audio gains live and keep them for focus-loss restore.
    pub fn apply_base_volumes(&mut self, volumes: AudioVolumes) {
        let wanted = volumes.sanitized();
        self.base_volumes = wanted;
        let mut applied = wanted;
        if self.focus_muted {
            applied.master = 0.0;
        }
        self.engine.set_volumes(applied);
    }

    /// Apply window focus changes for `[audio] mute_on_focus_loss`.
    ///
    /// With the option off this is a no-op. With it on, focus loss sets master
    /// volume to `0.0` (recording a `VolumesSet` backend event), pauses the real
    /// device mixer, and focus gain restores the configured master gain and
    /// resumes mixing. Repeated identical focus states do not emit duplicate
    /// volume events.
    pub fn set_window_focus(&mut self, focused: bool) {
        if focused {
            self.engine.resume_cutscene_audio();
        } else {
            self.engine.suspend_cutscene_audio();
        }
        if !self.focus_mute_enabled {
            return;
        }
        let should_mute = !focused;
        if self.focus_muted == should_mute {
            return;
        }
        self.focus_muted = should_mute;
        if should_mute {
            self.engine.set_master_volume(0.0);
        } else {
            self.engine.set_master_volume(self.base_volumes.master);
        }
        self.engine.backend_mut().set_paused(should_mute);
    }

    /// Advance audio by one simulation tick (100 ms) and route a newly shown
    /// dialogue line to the session audio engine's voice stream. Playback
    /// failures are ignored.
    pub fn advance_tick(&mut self, session: &mut GameSession) {
        self.route_dialogue(session);
        self.engine.advance(100);
        let _ = self.engine.take_events();
    }

    /// Close the real device thread and drop any cutscene decoder child.
    /// Idempotent; called on window exit and also covered by `Drop`.
    pub fn shutdown(&mut self) {
        self.clear_cutscene();
        self.engine.backend_mut().close();
    }

    /// Start the intro/cutscene through the engine-owned `CutscenePlayer` and
    /// FFmpeg video source. The child process starts lazily on the first tick.
    pub fn start_intro(&mut self, path: &Path) -> Result<(), String> {
        self.engine
            .open_cutscene(path)
            .map_err(|error| error.to_string())
    }

    /// Start a caller-supplied cutscene source (tests/embedding).
    pub fn start_cutscene_source<S: CutsceneFrameSource + 'static>(&mut self, source: S) {
        self.engine.start_cutscene_source(source);
    }

    /// Advance the active cutscene by `dt_ms` and summarize its events.
    pub fn advance_cutscene(&mut self, dt_ms: u64) -> CutsceneTick {
        self.engine.advance(dt_ms);
        let events = self.engine.take_events();
        let mut tick = CutsceneTick::default();
        for event in events {
            if let AudioEventKind::Cutscene(cutscene) = event.kind {
                match cutscene {
                    CutsceneEvent::Started { .. } => tick.started = true,
                    CutsceneEvent::FramePresented { index, .. } => {
                        tick.frame_presented = Some(index);
                    }
                    CutsceneEvent::Error { message } => {
                        tick.finished = true;
                        tick.end_reason = Some(CutsceneEndReason::Error);
                        tick.error = Some(message);
                    }
                    CutsceneEvent::Skipped => {
                        tick.skipped = true;
                    }
                    CutsceneEvent::Finished { reason } => {
                        tick.finished = true;
                        tick.end_reason = Some(reason);
                    }
                }
            }
        }
        if !tick.finished {
            if let Some(player) = self.engine.cutscene() {
                if player.is_done() {
                    tick.finished = true;
                    tick.skipped = player.is_skipped();
                    tick.end_reason = player.snapshot().end_reason;
                }
            }
        }
        tick
    }

    /// Skip the active cutscene (any key or mouse press).
    pub fn skip_cutscene(&mut self) -> Vec<CutsceneEvent> {
        let events = self.engine.skip_cutscene();
        let _ = self.engine.take_events();
        events
    }

    /// Drop the cutscene player, killing and joining any FFmpeg child process.
    pub fn clear_cutscene(&mut self) {
        self.engine.clear_cutscene();
        let _ = self.engine.take_events();
    }

    /// Current cutscene frame as `(width, height, tightly packed RGBA8)`.
    pub fn cutscene_frame_rgba(&self) -> Option<(u32, u32, &[u8])> {
        let player = self.engine.cutscene()?;
        let frame = player.current_frame()?;
        let metadata = player.metadata();
        Some((metadata.width, metadata.height, frame.rgba8.as_slice()))
    }

    /// Forward new session-owned audio engine events (script SFX/music
    /// commands and dialogue voice starts) to this runtime's backend.
    ///
    /// The session keeps its deterministic `NullSoundBackend` engine for
    /// replay/snapshot state. Windowed play mirrors its playback intents here
    /// so the real backend (or recording Null fallback) plays the same SFX,
    /// music transitions, and voice lines. Volume, cutscene, attached-SFX,
    /// and gate events are not mirrored.
    pub fn sync_session_events(&mut self, session: &GameSession) {
        let events = session.audio_events();
        let mut start = self.forwarded_session_events.min(events.len());
        let anchor_matches = match (&self.last_forwarded_event, start.checked_sub(1)) {
            (Some(last), Some(index)) => events.get(index) == Some(last),
            (None, _) => start == 0,
            (Some(_), None) => false,
        };
        if !anchor_matches {
            start = match &self.last_forwarded_event {
                Some(last) => events
                    .iter()
                    .rposition(|event| event == last)
                    .map(|index| index + 1)
                    .unwrap_or(0),
                None => 0,
            };
        }
        self.forwarded_session_events = events.len();
        let pending: Vec<AudioEvent> = events[start..].to_vec();
        if let Some(last) = pending.last() {
            self.last_forwarded_event = Some(last.clone());
        }
        for (offset, event) in pending.iter().enumerate() {
            let previous = if offset == 0 {
                start.checked_sub(1).and_then(|index| events.get(index))
            } else {
                pending.get(offset - 1)
            };
            self.forward_session_event(&event.kind, previous.map(|event| &event.kind));
        }
    }

    fn forward_session_event(&mut self, kind: &AudioEventKind, previous: Option<&AudioEventKind>) {
        match kind {
            AudioEventKind::SfxStarted {
                name,
                target,
                percent,
                looped,
                ..
            } => {
                let options = SfxPlayOptions::listener()
                    .with_target(target.clone())
                    .with_percent(*percent)
                    .with_looped(*looped);
                let _ = self.engine.play_sfx(name, options);
            }
            AudioEventKind::SfxStopped { name, .. } => {
                let _ = self.engine.stop_sfx(name);
            }
            AudioEventKind::SfxFadeStarted { name, .. } => {
                let _ = self.engine.fade_sfx(name);
            }
            AudioEventKind::AttachedAdded {
                name,
                target,
                percent,
                looped,
            } => {
                let _ = self
                    .engine
                    .attach_sfx(name, target.clone(), *percent, *looped);
            }
            AudioEventKind::AttachedRemoved { name } => {
                self.engine.remove_attached(name);
            }
            AudioEventKind::AttachedTriggered { name, target, .. } => {
                let started_by_sfx_event = matches!(
                    previous,
                    Some(AudioEventKind::SfxStarted { name: previous_name, .. })
                        if previous_name.eq_ignore_ascii_case(name)
                );
                if !started_by_sfx_event {
                    let _ = self.engine.trigger_attached_entry(name, target);
                }
            }
            AudioEventKind::MusicQueued { name, looped } => {
                let _ = self.engine.play_music_with_loop(name, *looped);
            }
            AudioEventKind::MusicFadeStarted {
                name,
                from_volume,
                to_volume,
                duration_ms,
            } => {
                self.engine
                    .forward_music_fade(name, *from_volume, *to_volume, *duration_ms);
            }
            AudioEventKind::MusicStarted { name, looped, .. } => {
                self.engine.sync_music_started(name, *looped);
            }
            AudioEventKind::MusicStopped { reason, .. } => {
                if *reason != crate::audio::MusicStopReason::Transition {
                    self.engine.stop_music();
                }
            }
            AudioEventKind::VoiceStarted {
                line_id,
                part,
                duration_ms,
                has_audio,
                ..
            } => {
                if *has_audio {
                    let _ = self
                        .engine
                        .start_voice_part(line_id, *part, Some(*duration_ms));
                }
            }
            AudioEventKind::VoiceStopped { reason, .. } => {
                self.engine.stop_voice(*reason);
            }
            AudioEventKind::SamplesChanged { off } => {
                self.engine.set_samples_off(*off);
            }
            AudioEventKind::NextAreaSfxRandomSet => {
                self.engine.arm_next_area_sfx_random();
            }
            AudioEventKind::VolumesChanged(volumes) => {
                self.engine.set_volumes(*volumes);
            }
            AudioEventKind::VoiceMissing { .. } | AudioEventKind::Cutscene(_) => {}
        }
    }

    fn route_dialogue(&mut self, session: &mut GameSession) {
        let view = session.dialogue_view();
        if !view.speaking || view.current_line.is_none() {
            if self.last_voice.take().is_some() {
                self.engine.stop_voice(VoiceStopReason::StopCommand);
            }
            return;
        }
        let Some(line) = view.current_line else {
            return;
        };
        let key = (line.id.clone(), line.part_index, line.sequence);
        if self.last_voice.as_ref() == Some(&key) {
            return;
        }
        let fallback_ms = line
            .part_duration_ticks
            .saturating_mul(DIALOGUE_TICK_MS)
            .max(1);
        let audio_ms = {
            let engine = session.audio_mut();
            engine.voice_part_duration_ms(&line.id, line.voice_part)
        };
        let duration_ms = match audio_ms {
            Some(ms) if ms > 0 => {
                // Original `0x4513c4` arms part timing from the resolved voice
                // WAV length; mirror that in the session dialogue timer.
                session.dialogue_mut().set_active_part_duration_ms(ms);
                ms
            }
            _ => fallback_ms,
        };
        let engine = session.audio_mut();
        if line.part_index == 0 {
            let _ = engine.say(&line.id, Some(duration_ms));
        } else {
            let _ = engine.start_voice_part(&line.id, line.voice_part, Some(duration_ms));
        }
        self.last_voice = Some(key);
    }
}

/// Resolve the data directory for a game root without requiring validation.
pub fn data_dir_for_root(game_root: &Path) -> PathBuf {
    resolve_data_dir(game_root)
}
