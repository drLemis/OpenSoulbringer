//! Shared application startup, save-target, UI-asset, audio, and rendering
//! helpers for the headless replay and windowed game-loop front ends.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::audio::{
    AudioAssets, AudioEngine, AudioEngineConfig, FlagsFile, NullSoundBackend, WavTable, load_flags,
};
use crate::config::root::find_child_ci;
use crate::config::{
    CliOverrides, Config, ConfigEnv, ResolveRequest, ResolvedConfig, normalize_root,
};
use crate::renderer::{Color, Renderer, RgbaFrame};
use crate::save::{
    SaveDat, configured_save_dat_path, configured_slot_paths, resolve_data_dir, save_folder,
};
use crate::session::{GameSession, SessionConfig};
use crate::text::{
    DialogueView as TextDialogueView, HudView as TextHudView, TextUiAssets, draw_dialogue_screen,
    draw_hud_screen,
};
use crate::world::{WorldRenderResources, draw_world_snapshot};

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
        GameSession::new(SessionConfig::new(&self.game_root).with_seed(seed))
            .map_err(|error| AppError::runtime(format!("session startup failed: {error}")))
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

    /// Save the session to a slot under the configured save directory.
    /// Returns the written slot directory.
    pub fn save_session_slot(
        &self,
        session: &mut GameSession,
        slot: i32,
        metadata: Option<(&str, i16, u32)>,
    ) -> AppResult<PathBuf> {
        match self.save_dir_override() {
            None => {
                let result = match metadata {
                    Some((name, level, timestamp)) => session
                        .save_slot_with_metadata(slot, name, level, timestamp)
                        .map(|paths| paths.slot_dir),
                    None => session.save_slot(slot).map(|paths| paths.slot_dir),
                };
                result.map_err(|error| {
                    AppError::runtime(format!("save failed for slot {slot}: {error}"))
                })
            }
            Some(dir) => {
                let paths = configured_slot_paths(&self.game_root, Some(dir), slot);
                session.save_to_path(&paths.slot_dir).map_err(|error| {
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
                        table.write(&dat_path).map_err(|error| {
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

/// Load UI assets (fonts, glyph pages, localization, menu/HUD pages) when the
/// required files exist. Returns the reason when assets are unavailable.
pub fn load_ui_assets(renderer: &mut Renderer, data_dir: &Path) -> Result<TextUiAssets, String> {
    TextUiAssets::load(renderer, data_dir).map_err(|error| error.to_string())
}

/// Build the HUD view from the live session player character.
pub fn hud_view_from_session(session: &GameSession) -> TextHudView {
    let player = session.entities().find_character_by_name("P");
    let health = player
        .map(|character| {
            if character.max_hp > 0 {
                f32::from(character.hp) / f32::from(character.max_hp)
            } else {
                0.0
            }
        })
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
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
    let enemy_health = session
        .entities()
        .characters()
        .find(|character| !character.script_id.eq_ignore_ascii_case("P") && character.is_alive())
        .map(|character| {
            if character.max_hp > 0 {
                f32::from(character.hp) / f32::from(character.max_hp)
            } else {
                0.0
            }
        })
        .map(|value| value.clamp(0.0, 1.0));
    TextHudView {
        health,
        mana,
        enemy_health,
        message: None,
    }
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
    let choices = view
        .choices
        .iter()
        .enumerate()
        .map(|(index, choice)| {
            if number_choices {
                format!("{}. {}", index + 1, choice.text)
            } else {
                choice.text.clone()
            }
        })
        .collect();
    Some(TextDialogueView {
        text,
        speaker_left: false,
        choices,
        hovered_choice: hovered_row.or(view.selected_row),
        portrait_texture: None,
    })
}

/// Draw the HUD and active dialogue overlay onto the current renderer frame.
pub fn draw_session_overlays(
    renderer: &mut Renderer,
    session: &GameSession,
    ui: Option<&TextUiAssets>,
    hovered_row: Option<usize>,
    number_choices: bool,
) -> Result<(), String> {
    let Some(assets) = ui else {
        return Ok(());
    };
    let hud = hud_view_from_session(session);
    draw_hud_screen(renderer, assets, &hud).map_err(|error| error.to_string())?;
    if let Some(dialogue) = dialogue_view_from_session(session, hovered_row, number_choices) {
        draw_dialogue_screen(renderer, assets, &dialogue).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Render one headless frame of the current session (world + overlays).
pub fn render_session_frame(
    renderer: &mut Renderer,
    session: &GameSession,
    world_resources: Option<&WorldRenderResources>,
    ui: Option<&TextUiAssets>,
    hovered_row: Option<usize>,
    number_choices: bool,
) -> AppResult<RgbaFrame> {
    let snapshot = session
        .map_snapshot()
        .map_err(|error| AppError::runtime(format!("cannot snapshot active map: {error}")))?;
    renderer
        .begin_frame()
        .map_err(|error| AppError::runtime(format!("renderer begin_frame failed: {error}")))?;
    renderer
        .clear(Color::rgb(12, 14, 20))
        .map_err(|error| AppError::runtime(format!("renderer clear failed: {error}")))?;
    draw_world_snapshot(renderer, &snapshot, world_resources)
        .map_err(|error| AppError::runtime(format!("world draw failed: {error}")))?;
    draw_session_overlays(renderer, session, ui, hovered_row, number_choices)
        .map_err(AppError::runtime)?;
    renderer
        .end_frame()
        .map_err(|error| AppError::runtime(format!("renderer end_frame failed: {error}")))
}

/// Headless audio runtime wired to the session for windowed play. `NullSoundBackend`
/// records events and never opens an audio device.
pub struct AudioRuntime {
    /// Audio engine with volumes and asset resolver configured.
    pub engine: AudioEngine<NullSoundBackend>,
    /// Last voice line/part started through the dialogue route.
    last_voice: Option<(String, usize)>,
}

impl AudioRuntime {
    /// Initialize audio from `flags.dat`, config volumes, and optional tables.
    /// Missing files are tolerated; audio never blocks play.
    pub fn new(game_root: &Path, resolved: &ResolvedConfig, seed: u64) -> Self {
        let flags_path = find_child_ci(game_root, "flags.dat")
            .or_else(|| find_child_ci(&game_root.join("data"), "flags.dat"));
        let flags = flags_path
            .as_deref()
            .and_then(|path| load_flags(path).ok())
            .unwrap_or_else(|| FlagsFile::parse_str(""));
        let mut config = AudioEngineConfig::from_flags(&flags);
        config.volumes = resolved.to_audio_volumes();
        config.seed = seed;
        let language = resolved.effective.language.current;
        if language != crate::config::LanguageSetting::Auto {
            config.voice_language = Some(language.as_str().to_owned());
        }
        let mut engine = AudioEngine::new(config);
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
            last_voice: None,
        }
    }

    /// Advance audio by one simulation tick (100 ms) and route a newly shown
    /// dialogue line to the voice stream. Playback failures are ignored.
    pub fn advance_tick(&mut self, session: &GameSession) {
        self.route_dialogue(session);
        self.engine.advance(100);
        let _ = self.engine.take_events();
    }

    fn route_dialogue(&mut self, session: &GameSession) {
        let view = session.dialogue_view();
        let Some(line) = view.current_line else {
            self.last_voice = None;
            return;
        };
        if !view.speaking {
            return;
        }
        let key = (line.id.clone(), line.part_index);
        if self.last_voice.as_ref() == Some(&key) {
            return;
        }
        let duration_ms = line.part_duration_ticks.saturating_mul(100);
        if line.part_index == 0 {
            let _ = self.engine.say(&line.id, Some(duration_ms.max(1)));
        } else {
            let _ =
                self.engine
                    .start_voice_part(&line.id, line.voice_part, Some(duration_ms.max(1)));
        }
        self.last_voice = Some(key);
    }
}

/// Resolve the data directory for a game root without requiring validation.
pub fn data_dir_for_root(game_root: &Path) -> PathBuf {
    resolve_data_dir(game_root)
}
