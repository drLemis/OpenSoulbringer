//! Headless deterministic replay and checkpoint capture front end.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::{
    CliOverrides, LanguageSetting, ResolvedConfig, SettingsSnapshot, write_atomic_bytes,
};
use crate::inventory::{Inventory, ItemDatabase, ItemId, ItemPool};
use crate::renderer::{OutputMode, Renderer};
use crate::save::{SaveDat, configured_save_dat_path};
use crate::session::{GameSession, GameSnapshot};
use crate::text::{MainMenuAction, MainMenuState};
use crate::world::{WorldRenderResources, WorldTilePages};

use super::camera::{CameraArbiter, cam_presets_from_world};
use super::cli::ReplayArgs;
use super::common::{AppContext, AppError, AppResult, load_ui_assets_for_language};
use super::inventory_view::InventoryViewOptions;
use super::replay_input::{ReplayEvent, ReplayScript, ScreenName};
use super::screens::{
    CreditsState, GameOverReason, GameOverState, InventoryState, JournalState, OptionsState,
    PauseState, Screen, ScreenInput, ScreenOpen, ScreenOutcome, ScreenStack, SlotListPurpose,
    SlotListState, character_panel_state_from_session, inventory_entry_count, list_save_slots,
    load_save_slot, perform_spell_action, save_menu_slot,
};
use super::terrain::{CameraPreference, CameraSource, TerrainView};
use super::window::{render_menu_frame, render_replay_frame};

/// Canonical replay frame dimensions when `--width`/`--height` are absent.
pub const DEFAULT_REPLAY_WIDTH: u32 = 640;
/// Canonical replay frame height when `--width`/`--height` are absent.
pub const DEFAULT_REPLAY_HEIGHT: u32 = 480;

/// Run `opensoulbringer replay ...`.
pub fn run(args: &ReplayArgs) -> AppResult<()> {
    let cli = CliOverrides {
        config: args.config.clone(),
        portable: args.portable,
        profile: args.profile.clone(),
        data_root: args.data_root.clone(),
        backend: args.backend,
        headless: true,
        windowed: false,
        width: args.width,
        height: args.height,
        save_dir: args.save_dir.clone(),
        language: None::<LanguageSetting>,
        sets: args.sets.clone(),
        parity: args.parity,
    };
    let ctx = AppContext::from_cli(cli)?;
    let seed = args.seed.unwrap_or(0);
    let width = args.width.unwrap_or(DEFAULT_REPLAY_WIDTH);
    let height = args.height.unwrap_or(DEFAULT_REPLAY_HEIGHT);
    let menu_mode = args.menu || args.menu_screen.is_some();
    if menu_mode && args.load.is_some() {
        return Err(AppError::usage(
            "--menu/--menu-screen cannot be combined with --load (open Load Game with an event or use --save-dir)",
        ));
    }

    let script = match &args.inputs {
        Some(path) => ReplayScript::load(path).map_err(AppError::usage)?,
        None => ReplayScript::default(),
    };

    let mut checkpoints: Vec<u64> = args.checkpoint_ticks.clone();
    checkpoints.sort_unstable();
    checkpoints.dedup();
    let checkpoint_set: BTreeSet<u64> = checkpoints.iter().copied().collect();

    let checkpoint_max = checkpoints.last().copied().unwrap_or(0);
    let total_ticks = match args.ticks {
        Some(ticks) => {
            if script.max_tick > ticks {
                return Err(AppError::usage(format!(
                    "replay input event at tick {} is after --ticks {ticks}",
                    script.max_tick
                )));
            }
            ticks
        }
        None => script.max_tick.max(checkpoint_max),
    };
    let stop_tick = script
        .quit_tick
        .map(|quit| quit.min(total_ticks))
        .unwrap_or(total_ticks);
    if let Some(&last) = checkpoints.last() {
        if last > stop_tick {
            return Err(AppError::usage(format!(
                "checkpoint tick {last} is after replay end tick {stop_tick}"
            )));
        }
    }

    // Output directories. Checkpoints default to --frames-dir when given so a
    // command with only --checkpoint-ticks/--frames-dir still writes both JSON
    // and PNG artifacts into that directory.
    let checkpoint_dir = if checkpoints.is_empty() && args.checkpoint_dir.is_none() {
        None
    } else {
        Some(
            args.checkpoint_dir
                .clone()
                .or_else(|| args.frames_dir.clone())
                .unwrap_or_else(|| PathBuf::from("checkpoints")),
        )
    };
    let frames_dir = args.frames_dir.clone().or_else(|| {
        args.render.then(|| {
            checkpoint_dir
                .clone()
                .unwrap_or_else(|| PathBuf::from("replay_frames"))
        })
    });
    let mut capture_ticks = checkpoint_set.clone();
    if frames_dir.is_some() && capture_ticks.is_empty() {
        capture_ticks.insert(stop_tick);
    }
    if let Some(dir) = &checkpoint_dir {
        fs::create_dir_all(dir).map_err(|error| {
            AppError::runtime(format!(
                "cannot create checkpoint directory {}: {error}",
                dir.display()
            ))
        })?;
    }
    if let Some(dir) = &frames_dir {
        fs::create_dir_all(dir).map_err(|error| {
            AppError::runtime(format!(
                "cannot create frames directory {}: {error}",
                dir.display()
            ))
        })?;
    }

    let mut session = ctx.create_session(seed)?;
    if !menu_mode {
        if let Some(target) = &args.load {
            ctx.load_save_target(&mut session, target)?;
            if let Some(map) = &args.map {
                let loaded = session.map().map(|world| world.entry().level.as_str());
                if loaded != Some(map.as_str()) {
                    session.load_map(map).map_err(|error| {
                        AppError::runtime(format!("cannot load map '{map}': {error}"))
                    })?;
                }
            }
        } else {
            let map = args.map.as_deref().unwrap_or("eriv");
            session
                .load_map(map)
                .map_err(|error| AppError::runtime(format!("cannot load map '{map}': {error}")))?;
        }
    }

    let mut render_config = ctx
        .resolved
        .to_render_config()
        .map_err(|error| AppError::config(error.to_string()))?;
    render_config.width = width;
    render_config.height = height;
    render_config.output = OutputMode::Headless;
    render_config
        .validate()
        .map_err(|error| AppError::config(format!("invalid replay dimensions: {error}")))?;
    let mut renderer = Renderer::new(&render_config)
        .map_err(|error| AppError::runtime(format!("renderer initialization failed: {error}")))?;

    let mut view = ReplayView::new();
    view.refresh(&mut renderer, &ctx, &session, args.camera, args.quiet)?;
    let mut ui = match load_ui_assets_for_language(
        &mut renderer,
        &ctx.data_dir,
        ctx.resolved.effective.language.current,
    ) {
        Ok(assets) => Some(assets),
        Err(reason) => {
            if !args.quiet {
                eprintln!("warning: UI assets unavailable, overlays skipped: {reason}");
            }
            None
        }
    };

    let mut ui_state = ReplayUi::new(menu_mode, args.map.clone());
    if let Some(name) = args.menu_screen {
        ui_state.open_screen(&ctx, &session, name);
    }
    let event_env = EventEnv {
        ctx: &ctx,
        camera: args.camera,
        quiet: args.quiet,
    };
    let mut final_tick = 0u64;
    let checkpoint_dir_ref = checkpoint_dir.as_deref();
    let frames_dir_ref = frames_dir.as_deref();

    for tick in 0..=stop_tick {
        if let Some(events) = script.by_tick.get(&tick) {
            for scheduled in events {
                apply_event(
                    &mut session,
                    &mut ui_state,
                    &scheduled.event,
                    &event_env,
                    &mut renderer,
                    &mut view,
                )
                .map_err(|message| {
                    AppError::runtime(format!(
                        "replay input line {} at tick {tick}: {message}",
                        scheduled.line
                    ))
                })?;
                if ui_state.quit_requested {
                    break;
                }
            }
        }

        if args.camera == CameraPreference::Follow && ui_state.in_game {
            // Resolve the follow/script camera every tick like the windowed
            // loop. Resolving only on capture ticks leaves `CameraArbiter`'s
            // pan start pose and cut state stale between frames.
            view.sync_camera(&mut renderer, &session);
        }
        if ui_state.in_game && ui_state.screens.is_empty() {
            // Match the windowed loop's transient nearest-target refresh so
            // replay frames include the same world markers outside cutscenes
            // and suppress them during cutscenes/dialogue.
            session.refresh_world_target();
        }

        if checkpoint_set.contains(&tick) {
            if let Some(dir) = checkpoint_dir_ref {
                write_checkpoint(
                    dir,
                    tick,
                    seed,
                    width,
                    height,
                    &session,
                    &ui_state.screen_summary(),
                )?;
            }
        }
        if capture_ticks.contains(&tick) {
            if let Some(dir) = frames_dir_ref {
                let frame = if ui_state.in_game {
                    render_replay_frame(
                        &mut renderer,
                        &session,
                        view.terrain.as_mut(),
                        view.world_resources.as_ref(),
                        ui.as_ref(),
                        &ui_state.screens,
                        ui_state.status.as_deref(),
                        &ui_state.inventory_options,
                        ui_state.inventory_tooltips,
                    )?
                } else {
                    render_menu_frame(
                        &mut renderer,
                        ui.as_ref(),
                        &ui_state.menu,
                        &ui_state.screens,
                        &session,
                        ui_state.status.as_deref(),
                        &ui_state.inventory_options,
                        ui_state.inventory_tooltips,
                    )?
                };
                let path = dir.join(format!("frame_{tick}.png"));
                frame.save_png(&path).map_err(|error| {
                    AppError::runtime(format!(
                        "cannot write replay frame {}: {error}",
                        path.display()
                    ))
                })?;
            }
        }

        final_tick = tick;
        if ui_state.quit_requested || tick == stop_tick {
            break;
        }
        if ui_state.in_game && ui_state.screens.is_empty() {
            session.tick();
            if let Some(request) = session.take_game_over_request() {
                ui_state
                    .screens
                    .push(Screen::GameOver(GameOverState::from_request(request)));
            }
        }
    }

    let save_path = args.save_on_exit.as_ref().or(args.save.as_ref());
    if let Some(path) = save_path {
        let options = ctx.write_options();
        session
            .save_to_path_with_options(path, &options)
            .map_err(|error| {
                AppError::runtime(format!(
                    "save-on-exit failed for {}: {error}",
                    path.display()
                ))
            })?;
    }

    let meta_dir = checkpoint_dir
        .clone()
        .or_else(|| frames_dir.clone())
        .or_else(|| args.parity.then(|| PathBuf::from(".")));
    if let Some(dir) = meta_dir {
        write_replay_meta(
            &dir,
            &ctx.resolved,
            &args,
            seed,
            final_tick,
            width,
            height,
            &checkpoints,
            &session,
            menu_mode,
        )?;
    }

    if let Some(assets) = ui.take() {
        assets.release(&mut renderer);
    }
    view.release(&mut renderer);
    if !args.quiet {
        let map = session
            .map()
            .map(|world| world.entry().level.clone())
            .unwrap_or_else(|| "<none>".to_owned());
        println!(
            "replay: map={map} seed={seed} ticks={final_tick} checkpoints={} frames={}",
            checkpoints.len(),
            capture_ticks.len()
        );
        if let Some(path) = save_path {
            println!("replay: saved to {}", path.display());
        }
    }
    Ok(())
}

/// Build render3d terrain resources for the loaded map. Returns `None` with a
/// clear warning when terrain resources cannot be prepared so the caller can
/// fall back to the orthographic world preview.
fn prepare_terrain_view(
    renderer: &mut Renderer,
    data_root: &Path,
    session: &GameSession,
    preference: CameraPreference,
    quiet: bool,
) -> Option<TerrainView> {
    let world = session.map()?;
    let save_camera = session.loaded_camera_section();
    let prepared = if preference == CameraPreference::Follow {
        TerrainView::prepare_following(renderer, data_root, world, session)
    } else {
        TerrainView::prepare(renderer, data_root, world, save_camera.as_ref(), preference)
    };
    match prepared {
        Ok(view) => {
            if !quiet {
                if preference == CameraPreference::Save
                    && view.camera_source() != CameraSource::Save
                {
                    eprintln!(
                        "warning: --camera save requested but no usable save CAM section is loaded; using default camera"
                    );
                }
                for warning in view.warnings() {
                    eprintln!("warning: {warning}");
                }
            }
            Some(view)
        }
        Err(error) => {
            if !quiet {
                eprintln!(
                    "warning: render3d terrain unavailable for map '{}': {error}; falling back to orthographic world preview",
                    world.entry().level
                );
            }
            None
        }
    }
}

fn upload_world_resources(
    renderer: &mut Renderer,
    session: &GameSession,
    quiet: bool,
) -> AppResult<Option<WorldRenderResources>> {
    let Some(world) = session.map() else {
        return Ok(None);
    };
    let pages = match WorldTilePages::load_for_world(world) {
        Ok(pages) => pages,
        Err(error) => {
            if !quiet {
                eprintln!("warning: cannot load level b16 pages, using color-coded tiles: {error}");
            }
            WorldTilePages::empty(world.level_dir())
        }
    };
    if pages.page_count() == 0 {
        return Ok(None);
    }
    WorldRenderResources::upload(renderer, &pages)
        .map(Some)
        .map_err(|error| AppError::runtime(format!("world texture upload failed: {error}")))
}

struct ReplayView {
    terrain: Option<TerrainView>,
    camera_arbiter: Option<CameraArbiter>,
    world_resources: Option<WorldRenderResources>,
}

impl ReplayView {
    fn new() -> Self {
        Self {
            terrain: None,
            camera_arbiter: None,
            world_resources: None,
        }
    }

    fn refresh(
        &mut self,
        renderer: &mut Renderer,
        ctx: &AppContext,
        session: &GameSession,
        camera: CameraPreference,
        quiet: bool,
    ) -> AppResult<()> {
        self.release(renderer);
        self.camera_arbiter = None;
        let Some(world) = session.map() else {
            return Ok(());
        };
        self.terrain = prepare_terrain_view(renderer, &ctx.game_root, session, camera, quiet);
        if self.terrain.is_some() {
            if camera == CameraPreference::Follow {
                let save_camera = session.loaded_camera_section();
                let mut arbiter = CameraArbiter::new(
                    world,
                    save_camera.as_ref(),
                    camera,
                    cam_presets_from_world(world),
                );
                let _ = arbiter.resolve(world, session);
                self.camera_arbiter = Some(arbiter);
            }
        } else {
            self.world_resources = upload_world_resources(renderer, session, quiet)?;
        }
        Ok(())
    }

    fn sync_camera(&mut self, renderer: &mut Renderer, session: &GameSession) {
        let Some(arbiter) = self.camera_arbiter.as_mut() else {
            return;
        };
        let Some(world) = session.map() else {
            return;
        };
        let decision = arbiter.resolve(world, session);
        if let Some(terrain) = self.terrain.as_mut() {
            terrain.apply_camera(renderer, world, decision.camera, decision.source);
        }
    }

    fn release(&mut self, renderer: &mut Renderer) {
        if let Some(mut view) = self.terrain.take() {
            view.release(renderer);
        }
        if let Some(mut resources) = self.world_resources.take() {
            resources.release(renderer);
        }
    }
}

struct EventEnv<'a> {
    ctx: &'a AppContext,
    camera: CameraPreference,
    quiet: bool,
}

struct ReplayUi {
    menu: MainMenuState,
    screens: ScreenStack,
    in_game: bool,
    status: Option<String>,
    inventory_options: InventoryViewOptions,
    inventory_tooltips: bool,
    quit_requested: bool,
    new_game_map: Option<String>,
}

impl ReplayUi {
    fn new(menu_mode: bool, map: Option<String>) -> Self {
        Self {
            menu: if menu_mode {
                MainMenuState::with_selected(0)
            } else {
                MainMenuState::new()
            },
            screens: ScreenStack::new(),
            in_game: !menu_mode,
            status: None,
            inventory_options: InventoryViewOptions::default(),
            inventory_tooltips: false,
            quit_requested: false,
            new_game_map: map,
        }
    }

    fn enter_game(&mut self) {
        self.in_game = true;
        self.screens.clear();
        self.status = None;
    }

    fn open_screen(&mut self, ctx: &AppContext, session: &GameSession, name: ScreenName) {
        self.status = None;
        match name {
            ScreenName::Main => self.screens.clear(),
            ScreenName::LoadGame => {
                let slots = list_save_slots(ctx, SlotListPurpose::LoadGame);
                self.screens
                    .push(Screen::LoadGame(SlotListState::for_load(slots)));
            }
            ScreenName::SaveGame => {
                let slots = list_save_slots(ctx, SlotListPurpose::SaveGame);
                self.screens
                    .push(Screen::SaveGame(SlotListState::for_save(slots)));
            }
            ScreenName::Options => {
                self.screens
                    .push(Screen::Options(OptionsState::from_settings(
                        &ctx.resolved.effective,
                    )));
            }
            ScreenName::Inventory => {
                let mut state = InventoryState::new(self.inventory_options.filter.category, 0);
                let row_count = inventory_entry_count(session, &state, &self.inventory_options);
                state.set_row_count(row_count);
                self.screens.push(Screen::Inventory(state));
            }
            ScreenName::Character => {
                let state = character_panel_state_from_session(session);
                self.screens.push(Screen::Character(state));
            }
            ScreenName::Journal => {
                let entry_count = session.quest_log().len();
                self.screens
                    .push(Screen::Journal(JournalState::new(entry_count)));
            }
            ScreenName::Pause => self.screens.push(Screen::Pause(PauseState::new())),
            ScreenName::GameOver => self.screens.push(Screen::GameOver(GameOverState::new(
                GameOverReason::ScriptGameOver,
            ))),
            ScreenName::Credits => {
                let state = CreditsState::from_context(&ctx.resolved.effective, &ctx.game_root);
                self.screens.push(Screen::Credits(state));
            }
        }
    }

    fn sync_inventory_screen(&mut self, session: &GameSession) {
        let Some(Screen::Inventory(state)) = self.screens.top() else {
            return;
        };
        let snapshot = state.clone();
        let row_count = inventory_entry_count(session, &snapshot, &self.inventory_options);
        if let Some(Screen::Inventory(state)) = self.screens.top_mut() {
            state.set_row_count(row_count);
        }
    }

    fn handle_screen_input(
        &mut self,
        input: ScreenInput,
        env: &EventEnv<'_>,
        session: &mut GameSession,
        renderer: &mut Renderer,
        view: &mut ReplayView,
    ) -> Result<(), String> {
        if self.screens.is_empty() {
            return Err("no screen is open".to_owned());
        }
        let outcome = self.screens.handle_input(input);
        self.handle_screen_outcome(outcome, env, session, renderer, view)
    }

    fn handle_screen_outcome(
        &mut self,
        outcome: ScreenOutcome,
        env: &EventEnv<'_>,
        session: &mut GameSession,
        renderer: &mut Renderer,
        view: &mut ReplayView,
    ) -> Result<(), String> {
        match outcome {
            ScreenOutcome::None | ScreenOutcome::Closed => {}
            ScreenOutcome::LoadSlot(slot) => match load_save_slot(env.ctx, session, slot) {
                Ok(_) => {
                    view.refresh(renderer, env.ctx, session, env.camera, env.quiet)
                        .map_err(|error| error.message)?;
                    self.enter_game();
                }
                Err(error) => {
                    self.screens.push_message("Error loading game!", error);
                }
            },
            ScreenOutcome::SaveSlot(slot) => self.save_screen_slot(env.ctx, session, slot),
            ScreenOutcome::OpenScreen(kind) => {
                self.open_screen(env.ctx, session, screen_name_for_open(kind));
            }
            ScreenOutcome::QuitConfirmed => self.quit_requested = true,
            ScreenOutcome::CharacterPanelClosed(commit) => {
                session
                    .apply_character_advancement(commit.stats, commit.carried_points)
                    .map_err(|error| format!("character panel commit failed: {error}"))?;
            }
            ScreenOutcome::PlayerRespawn => {
                session.retry_after_game_over();
            }
            ScreenOutcome::ShopAction(_) => {}
            ScreenOutcome::SpellAction(action) => {
                if let Some(Screen::Spell(state)) = self.screens.top_mut() {
                    let _ = perform_spell_action(session, state, action);
                }
            }
        }
        Ok(())
    }

    fn save_screen_slot(&mut self, ctx: &AppContext, session: &mut GameSession, slot: i32) {
        let name = self.screens.take_pending_save_name();
        match replay_save_slot_named(ctx, session, slot, name.as_deref()) {
            Ok(dir) => {
                let slots = list_save_slots(ctx, SlotListPurpose::SaveGame);
                if let Some(Screen::SaveGame(state)) = self.screens.top_mut() {
                    state.refresh(slots);
                    state.clear_overwrite();
                    state.set_status(Some(format!(
                        "Saved to slot {} ({})",
                        slot + 1,
                        dir.display()
                    )));
                }
            }
            Err(error) => {
                if let Some(Screen::SaveGame(state)) = self.screens.top_mut() {
                    state.clear_overwrite();
                }
                self.screens.push_message("Error saving game!", error);
            }
        }
    }

    fn apply_menu_action(
        &mut self,
        action: Option<MainMenuAction>,
        env: &EventEnv<'_>,
        session: &mut GameSession,
        renderer: &mut Renderer,
        view: &mut ReplayView,
    ) -> Result<(), String> {
        let Some(action) = action else {
            return Ok(());
        };
        match action {
            MainMenuAction::NewGame => {
                let map = self
                    .new_game_map
                    .clone()
                    .unwrap_or_else(|| "eriv".to_owned());
                match session.load_map(&map) {
                    Ok(_) => {
                        view.refresh(renderer, env.ctx, session, env.camera, env.quiet)
                            .map_err(|error| error.message)?;
                        self.enter_game();
                    }
                    Err(error) => {
                        self.in_game = false;
                        self.status = Some(format!("New Game failed for map '{map}': {error}"));
                    }
                }
            }
            MainMenuAction::LoadGame => {
                self.open_screen(env.ctx, session, ScreenName::LoadGame);
            }
            MainMenuAction::Options => {
                self.open_screen(env.ctx, session, ScreenName::Options);
            }
            MainMenuAction::Credits => {
                self.open_screen(env.ctx, session, ScreenName::Credits);
            }
            MainMenuAction::Quit => self.quit_requested = true,
        }
        Ok(())
    }

    fn screen_summary(&self) -> ScreenSummary {
        let top_selection = match self.screens.top() {
            Some(Screen::LoadGame(state)) | Some(Screen::SaveGame(state)) => Some(state.selected),
            Some(Screen::Options(state)) => Some(state.selected),
            Some(Screen::Inventory(state)) => Some(state.selected),
            Some(Screen::Character(state)) => Some(state.selected_index()),
            Some(Screen::Journal(state)) => Some(state.selected),
            Some(Screen::Pause(state)) => Some(state.selected),
            Some(Screen::GameOver(state)) => Some(state.selected),
            Some(Screen::Shop(state)) => Some(state.selected),
            Some(Screen::Spell(state)) => Some(state.selected),
            _ => None,
        };
        ScreenSummary {
            in_game: self.in_game,
            menu_selection: self.menu.selected_index(),
            menu_quit_confirm: self.menu.quit_confirm_open(),
            open_screens: self.screens.stack().iter().map(screen_label).collect(),
            top_selection,
            status: self.status.clone(),
        }
    }
}

fn screen_name_for_open(kind: ScreenOpen) -> ScreenName {
    match kind {
        ScreenOpen::LoadGame => ScreenName::LoadGame,
        ScreenOpen::SaveGame => ScreenName::SaveGame,
        ScreenOpen::Options => ScreenName::Options,
        ScreenOpen::Credits => ScreenName::Credits,
    }
}

fn screen_label(screen: &Screen) -> String {
    match screen {
        Screen::LoadGame(_) => "load",
        Screen::SaveGame(_) => "save",
        Screen::Options(_) => "options",
        Screen::Inventory(_) => "inventory",
        Screen::Character(_) => "character",
        Screen::Journal(_) => "journal",
        Screen::Pause(_) => "pause",
        Screen::GameOver(_) => "gameover",
        Screen::Credits(_) => "credits",
        Screen::Shop(_) => "shop",
        Screen::Spell(_) => "spell",
        Screen::Message(_) => "message",
    }
    .to_owned()
}

fn replay_save_slot(
    ctx: &AppContext,
    session: &mut GameSession,
    slot: i32,
) -> Result<PathBuf, String> {
    replay_save_slot_named(ctx, session, slot, None)
}

fn replay_save_slot_named(
    ctx: &AppContext,
    session: &mut GameSession,
    slot: i32,
    name: Option<&str>,
) -> Result<PathBuf, String> {
    if ctx.save_dir_override().is_none() {
        return Err(
            "replay save requires --save-dir <scratch> to avoid writing the game root".to_owned(),
        );
    }
    if (0..crate::save::SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
        save_menu_slot(ctx, session, slot, name, Some(0))
    } else if (-2..crate::save::SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
        ctx.save_session_slot(session, slot, None)
            .map_err(|error| error.message)
    } else {
        Err(format!("invalid save slot {slot} (expected -2..=4)"))
    }
}

fn resolve_save_slot_target(ctx: &AppContext, token: &str) -> Result<i32, String> {
    let trimmed = token.trim();
    if trimmed.eq_ignore_ascii_case("quicksave") || trimmed.eq_ignore_ascii_case("quick") {
        return Err(
            "quicksave slot is not supported in replay (its metadata uses wall-clock time)"
                .to_owned(),
        );
    }
    let numeric = trimmed.parse::<i32>().ok().or_else(|| {
        trimmed
            .strip_prefix("save")
            .and_then(|rest| rest.parse::<i32>().ok())
    });
    if let Some(slot) = numeric {
        if (-2..=4).contains(&slot) {
            return Ok(slot);
        }
        return Err(format!(
            "save slot {slot} is outside the supported range -2..=4"
        ));
    }
    let dat_path = configured_save_dat_path(&ctx.game_root, ctx.save_dir_override());
    if let Ok(table) = SaveDat::read(&dat_path) {
        for (index, record) in table.slots.iter().enumerate() {
            if !record.is_empty() && record.name().trim().eq_ignore_ascii_case(trimmed) {
                return Ok(index as i32);
            }
        }
    }
    Err(format!(
        "invalid save slot target '{token}' (expected a slot number, save<N> name, or save.dat slot name)"
    ))
}

fn screen_step(
    ui: &mut ReplayUi,
    input: ScreenInput,
    env: &EventEnv<'_>,
    session: &mut GameSession,
    renderer: &mut Renderer,
    view: &mut ReplayView,
) -> Result<(), String> {
    ui.handle_screen_input(input, env, session, renderer, view)
}

fn player_character_name(session: &GameSession) -> String {
    if session.character_inventory("P").is_some() {
        return "P".to_owned();
    }
    session
        .game_snapshot()
        .inventory
        .characters
        .first()
        .map(|character| character.name.clone())
        .unwrap_or_else(|| "P".to_owned())
}

fn find_item_recursive(
    inventory: &Inventory,
    pool: &ItemPool,
    db: &ItemDatabase,
    token: &str,
) -> Option<(ItemId, String)> {
    for slot in inventory.slots() {
        let Some(id) = slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(*id) else {
            continue;
        };
        let object_id = instance.object_id(db).unwrap_or("").to_owned();
        if object_id.eq_ignore_ascii_case(token) || instance.name.eq_ignore_ascii_case(token) {
            return Some((*id, object_id));
        }
        if let Some(found) = find_item_recursive(&instance.children, pool, db, token) {
            return Some(found);
        }
    }
    None
}

fn find_player_item(
    session: &GameSession,
    character: &str,
    token: &str,
) -> Option<(ItemId, String)> {
    let inventory = session.character_inventory(character)?;
    find_item_recursive(
        &inventory.backpack,
        session.items(),
        session.item_db(),
        token,
    )
}

fn apply_event(
    session: &mut GameSession,
    ui: &mut ReplayUi,
    event: &ReplayEvent,
    env: &EventEnv<'_>,
    renderer: &mut Renderer,
    view: &mut ReplayView,
) -> Result<(), String> {
    match event {
        ReplayEvent::ChooseRow(row) => session
            .choose_row(*row)
            .map_err(|error| format!("choose row {row} failed: {error}")),
        ReplayEvent::ChooseDeclared(index) => session
            .choose_declared(*index)
            .map_err(|error| format!("choose declared index {index} failed: {error}")),
        ReplayEvent::PostMessage(text) => session
            .post_message(text)
            .map_err(|error| format!("post_message '{text}' failed: {error}")),
        ReplayEvent::Move { dx_fixed, dy_fixed } => {
            let _ = session.move_player(*dx_fixed, *dy_fixed);
            Ok(())
        }
        ReplayEvent::SkipSpeech => {
            let _ = session.skip_speech();
            Ok(())
        }
        ReplayEvent::SkipDialogue => {
            session.skip_dialogue();
            Ok(())
        }
        ReplayEvent::CancelChoice => {
            let _ = session.cancel_choice();
            Ok(())
        }
        ReplayEvent::Quit => {
            ui.quit_requested = true;
            Ok(())
        }
        ReplayEvent::OpenScreen(name) => {
            ui.open_screen(env.ctx, session, *name);
            Ok(())
        }
        ReplayEvent::CloseScreen => {
            if ui.screens.is_empty() {
                return Err("close_screen: no screen is open".to_owned());
            }
            ui.screens.pop();
            Ok(())
        }
        ReplayEvent::ScreenMove { dx, dy } => {
            if ui.screens.is_empty() {
                return Err("screen_move: no screen is open".to_owned());
            }
            let mut x = *dx;
            while x != 0 {
                let input = if x < 0 {
                    ScreenInput::Left
                } else {
                    ScreenInput::Right
                };
                screen_step(ui, input, env, session, renderer, view)?;
                x -= x.signum();
            }
            let mut y = *dy;
            while y != 0 {
                let input = if y < 0 {
                    ScreenInput::Up
                } else {
                    ScreenInput::Down
                };
                screen_step(ui, input, env, session, renderer, view)?;
                y -= y.signum();
            }
            Ok(())
        }
        ReplayEvent::ScreenConfirm => {
            screen_step(ui, ScreenInput::Confirm, env, session, renderer, view)
                .map_err(|error| format!("screen_confirm: {error}"))
        }
        ReplayEvent::ScreenBack => screen_step(ui, ScreenInput::Back, env, session, renderer, view)
            .map_err(|error| format!("screen_back: {error}")),
        ReplayEvent::ScreenYes => screen_step(ui, ScreenInput::Yes, env, session, renderer, view)
            .map_err(|error| format!("screen_yes: {error}")),
        ReplayEvent::ScreenNo => screen_step(ui, ScreenInput::No, env, session, renderer, view)
            .map_err(|error| format!("screen_no: {error}")),
        ReplayEvent::ScreenToggle => {
            screen_step(ui, ScreenInput::Toggle, env, session, renderer, view)
                .map_err(|error| format!("screen_toggle: {error}"))
        }
        ReplayEvent::ScreenType(text) => {
            if ui.screens.is_empty() {
                return Err("screen_type: no screen is open".to_owned());
            }
            if !ui.screens.type_name_text(text) {
                return Err("screen_type: top screen has no active name entry".to_owned());
            }
            Ok(())
        }
        ReplayEvent::ScreenBackspace => {
            if ui.screens.is_empty() {
                return Err("screen_backspace: no screen is open".to_owned());
            }
            if !ui.screens.backspace_name() {
                return Err("screen_backspace: top screen has no active name entry".to_owned());
            }
            Ok(())
        }
        ReplayEvent::MenuMove { dx, dy } => {
            if ui.in_game || !ui.screens.is_empty() {
                return Err("menu_move requires the main menu with no screen open".to_owned());
            }
            let steps_y = dy.unsigned_abs();
            for _ in 0..steps_y {
                if *dy > 0 {
                    ui.menu.key_down();
                } else {
                    ui.menu.key_up();
                }
            }
            if *dx != 0 && ui.menu.quit_confirm_open() {
                for _ in 0..dx.unsigned_abs() {
                    ui.menu.key_left_right();
                }
            }
            Ok(())
        }
        ReplayEvent::MenuConfirm => {
            if ui.in_game || !ui.screens.is_empty() {
                return Err("menu_confirm requires the main menu with no screen open".to_owned());
            }
            let action = ui.menu.key_enter();
            ui.apply_menu_action(action, env, session, renderer, view)
        }
        ReplayEvent::MenuBack => {
            if ui.in_game || !ui.screens.is_empty() {
                return Err("menu_back requires the main menu with no screen open".to_owned());
            }
            ui.menu.cancel_quit();
            ui.status = None;
            Ok(())
        }
        ReplayEvent::SaveSlot(target) => {
            let slot = resolve_save_slot_target(env.ctx, target)?;
            replay_save_slot(env.ctx, session, slot)?;
            Ok(())
        }
        ReplayEvent::LoadSlot(target) => {
            env.ctx
                .load_save_target(session, target)
                .map_err(|error| error.message)?;
            view.refresh(renderer, env.ctx, session, env.camera, env.quiet)
                .map_err(|error| error.message)?;
            ui.enter_game();
            Ok(())
        }
        ReplayEvent::UseItem(token) => {
            let character = player_character_name(session);
            let found = find_player_item(session, &character, token);
            let object_id = found
                .as_ref()
                .map(|(_, object_id)| object_id.clone())
                .unwrap_or_else(|| token.clone());
            match session
                .use_item(&character, &object_id)
                .map_err(|error| format!("use_item '{token}' failed: {error}"))?
            {
                Some(_) => {
                    ui.sync_inventory_screen(session);
                    Ok(())
                }
                None => Err(format!(
                    "use_item '{token}' had no effect (item '{object_id}' is not in {character}'s backpack or has no item-use action)"
                )),
            }
        }
        ReplayEvent::EquipItem(token) => {
            let character = player_character_name(session);
            let Some((item_id, _)) = find_player_item(session, &character, token) else {
                return Err(format!(
                    "equip '{token}': item not found in {character}'s backpack"
                ));
            };
            session
                .equip_item(&character, item_id)
                .map_err(|error| format!("equip '{token}' failed: {error}"))?;
            ui.sync_inventory_screen(session);
            Ok(())
        }
        ReplayEvent::Fade {
            target,
            duration_ticks,
        } => {
            session.start_fade(*target, *duration_ticks);
            Ok(())
        }
        ReplayEvent::PalFade(arg) => {
            let args: Vec<&str> = if arg.is_empty() {
                Vec::new()
            } else {
                vec![arg.as_str()]
            };
            session
                .execute_action("PalFade", &args)
                .map_err(|error| format!("palfade failed: {error}"))
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct Dimensions {
    width: u32,
    height: u32,
}

#[derive(Debug, Clone, Serialize)]
struct CharacterSummary {
    name: String,
    x: u16,
    y: u16,
    z: i32,
    hp: i16,
    max_hp: i16,
    gold: u32,
    alive: bool,
}

#[derive(Debug, Clone, Serialize)]
struct EntitySummary {
    character_count: usize,
    object_count: usize,
    door_count: usize,
    characters: Vec<CharacterSummary>,
}

#[derive(Debug, Clone, Serialize)]
struct InventoryCharacterSummary {
    name: String,
    gold: u32,
    backpack_used: usize,
    backpack_capacity: usize,
}

#[derive(Debug, Clone, Serialize)]
struct InventorySummary {
    item_slots: usize,
    item_active: usize,
    item_pool_error: Option<String>,
    characters: Vec<InventoryCharacterSummary>,
    shop_count: usize,
}

#[derive(Debug, Clone, Serialize)]
struct DialogueChoiceSummary {
    row: usize,
    declared_index: u8,
    text: String,
}

#[derive(Debug, Clone, Serialize)]
struct DialogueSummary {
    speaking: bool,
    menu_active: bool,
    current_line_id: Option<String>,
    current_text: Option<String>,
    speaker: Option<String>,
    choices: Vec<DialogueChoiceSummary>,
    selected_row: Option<usize>,
    last_choice: i32,
    menu_exit: bool,
}

#[derive(Debug, Clone, Serialize)]
struct ScriptSummary {
    script_count: usize,
    parse_issue_count: usize,
    error_count: usize,
    current_script: Option<String>,
    pending_job: Option<String>,
    pending_block: Option<String>,
    pending_wait: Option<String>,
    global_setup_done: bool,
    level_setups_run: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ScreenSummary {
    in_game: bool,
    menu_selection: Option<usize>,
    menu_quit_confirm: bool,
    open_screens: Vec<String>,
    top_selection: Option<usize>,
    status: Option<String>,
}

/// One checkpoint JSON document written at a requested tick.
#[derive(Debug, Clone, Serialize)]
struct CheckpointDocument {
    /// Completed simulation tick when the checkpoint was captured.
    tick: u64,
    /// Deterministic simulation/AI/combat seed.
    seed: u64,
    /// Active map id/level.
    map: Option<String>,
    /// Active map width in cells.
    map_width: Option<u32>,
    /// Active map height in cells.
    map_height: Option<u32>,
    /// Captured frame dimensions.
    dimensions: Dimensions,
    /// SHA-256 of the debug serialization of `GameSnapshot::persistent_snapshot()`.
    persistent_snapshot_sha256: String,
    /// Session RNG state after the tick.
    rng_state: u64,
    /// Last deterministic random value drawn by the session.
    last_random: u64,
    /// Entity summary.
    entities: EntitySummary,
    /// Inventory/item-pool/shop summary.
    inventory: InventorySummary,
    /// Active dialogue/choice summary.
    dialogue: DialogueSummary,
    /// Script flags (`CFlags` VM variables), sorted by lowercase key.
    flags: BTreeMap<String, i16>,
    /// Script engine summary.
    scripts: ScriptSummary,
    /// Replay menu/screen stack summary.
    screens: ScreenSummary,
}

/// Build a checkpoint document from the live session.
fn build_checkpoint(
    tick: u64,
    seed: u64,
    width: u32,
    height: u32,
    session: &GameSession,
    screens: ScreenSummary,
) -> CheckpointDocument {
    let snapshot = session.game_snapshot();
    let persistent = snapshot.persistent_snapshot();
    let persistent_debug = format!("{persistent:?}");
    let persistent_snapshot_sha256 = crate::config::sha256_hex(persistent_debug.as_bytes());
    checkpoint_from_snapshot(
        tick,
        seed,
        width,
        height,
        &snapshot,
        persistent_snapshot_sha256,
        screens,
    )
}

fn checkpoint_from_snapshot(
    tick: u64,
    seed: u64,
    width: u32,
    height: u32,
    snapshot: &GameSnapshot,
    persistent_snapshot_sha256: String,
    screens: ScreenSummary,
) -> CheckpointDocument {
    let map_id = snapshot
        .map
        .as_ref()
        .map(|map| map.map_id.clone())
        .or_else(|| snapshot.save.area.clone());
    let map_width = snapshot.map.as_ref().map(|map| map.width);
    let map_height = snapshot.map.as_ref().map(|map| map.height);
    let entities = EntitySummary {
        character_count: snapshot.entities.characters.len(),
        object_count: snapshot.entities.objects.len(),
        door_count: snapshot.entities.doors.len(),
        characters: snapshot
            .entities
            .characters
            .iter()
            .map(|character| CharacterSummary {
                name: character.script_id.clone(),
                x: character.position.x,
                y: character.position.y,
                z: character.position.z,
                hp: character.hp,
                max_hp: character.max_hp,
                gold: character.gold,
                alive: character.alive,
            })
            .collect(),
    };
    let item_slots = snapshot.inventory.item_pool.slots.len();
    let item_active = snapshot
        .inventory
        .item_pool
        .slots
        .iter()
        .filter(|slot| slot.is_some())
        .count();
    let inventory = InventorySummary {
        item_slots,
        item_active,
        item_pool_error: snapshot.inventory.item_pool_error.clone(),
        characters: snapshot
            .inventory
            .characters
            .iter()
            .map(|character| InventoryCharacterSummary {
                name: character.name.clone(),
                gold: character.gold,
                backpack_used: character
                    .backpack
                    .slots
                    .iter()
                    .filter(|slot| slot.is_some())
                    .count(),
                backpack_capacity: character.backpack.capacity,
            })
            .collect(),
        shop_count: snapshot.inventory.shops.len(),
    };
    let dialogue = DialogueSummary {
        speaking: snapshot.dialogue.speaking,
        menu_active: snapshot.dialogue.menu_active,
        current_line_id: snapshot
            .dialogue
            .current_line
            .as_ref()
            .map(|line| line.id.clone()),
        current_text: snapshot.dialogue.current_text.clone(),
        speaker: snapshot.dialogue.speaker.clone(),
        choices: snapshot
            .dialogue
            .choices
            .iter()
            .map(|choice| DialogueChoiceSummary {
                row: choice.row,
                declared_index: choice.declared_index,
                text: choice.text.clone(),
            })
            .collect(),
        selected_row: snapshot.dialogue.selected_row,
        last_choice: snapshot.dialogue.last_choice,
        menu_exit: snapshot.dialogue.menu_exit,
    };
    let scripts = ScriptSummary {
        script_count: snapshot.scripts.script_count,
        parse_issue_count: snapshot.scripts.parse_issue_count,
        error_count: snapshot.scripts.error_count,
        current_script: snapshot.scripts.current_script.clone(),
        pending_job: snapshot.scripts.pending_job.clone(),
        pending_block: snapshot.scripts.pending_block.clone(),
        pending_wait: snapshot
            .scripts
            .pending_wait
            .as_ref()
            .map(|wait| format!("{wait:?}")),
        global_setup_done: snapshot.scripts.global_setup_done,
        level_setups_run: snapshot.scripts.level_setups_run.clone(),
    };
    CheckpointDocument {
        tick,
        seed,
        map: map_id,
        map_width,
        map_height,
        dimensions: Dimensions { width, height },
        persistent_snapshot_sha256,
        rng_state: snapshot.rng_state,
        last_random: snapshot.last_random,
        entities,
        inventory,
        dialogue,
        flags: snapshot.flags.clone(),
        scripts,
        screens,
    }
}

fn write_checkpoint(
    dir: &Path,
    tick: u64,
    seed: u64,
    width: u32,
    height: u32,
    session: &GameSession,
    screens: &ScreenSummary,
) -> AppResult<PathBuf> {
    let document = build_checkpoint(tick, seed, width, height, session, screens.clone());
    let mut text = serde_json::to_string_pretty(&document)
        .map_err(|error| AppError::runtime(format!("cannot serialize checkpoint: {error}")))?;
    text.push('\n');
    let path = dir.join(format!("checkpoint_{tick}.json"));
    write_atomic_bytes(&path, text.as_bytes()).map_err(|error| {
        AppError::runtime(format!(
            "cannot write checkpoint {}: {error}",
            path.display()
        ))
    })?;
    Ok(path)
}

#[derive(Debug, Clone, Serialize)]
struct ReplaySummary {
    requested_ticks: u64,
    checkpoint_ticks: Vec<u64>,
    inputs: Option<String>,
    frames_dir: Option<String>,
    save_on_exit: Option<String>,
    save: Option<String>,
}

/// Replace path-valued command arguments with a stable placeholder so two
/// replay runs into different staging directories write identical metadata.
fn normalize_command_args<I>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    fn is_path_flag(arg: &str) -> bool {
        matches!(
            arg,
            "--config"
                | "--data-root"
                | "--save-dir"
                | "--checkpoint-dir"
                | "--frames-dir"
                | "--inputs"
                | "--save"
                | "--save-on-exit"
        )
    }

    fn looks_like_path(arg: &str) -> bool {
        arg.contains('/') || arg.contains('\\') || arg.contains(':')
    }

    let mut args = args.into_iter();
    let mut result = Vec::new();
    if let Some(program) = args.next() {
        let name = Path::new(&program)
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .unwrap_or(program);
        result.push(name);
    }
    let args: Vec<String> = args.collect();
    let mut index = 0usize;
    while index < args.len() {
        let arg = &args[index];
        if let Some((flag, _value)) = arg.split_once('=') {
            if is_path_flag(flag) {
                result.push(format!("{flag}=<path>"));
                index += 1;
                continue;
            }
        }
        if is_path_flag(arg) {
            result.push(arg.clone());
            if let Some(value) = args.get(index + 1) {
                if value.starts_with('-') {
                    index += 1;
                    continue;
                }
                result.push("<path>".to_owned());
                index += 2;
                continue;
            }
            index += 1;
            continue;
        }
        if looks_like_path(arg) {
            result.push("<path>".to_owned());
        } else {
            result.push(arg.clone());
        }
        index += 1;
    }
    result
}

fn normalized_path_echo(path: &Option<PathBuf>) -> Option<String> {
    path.as_ref().map(|_| "<path>".to_owned())
}

/// `meta.json` written beside replay checkpoints/frames.
#[derive(Debug, Clone, Serialize)]
struct ReplayMeta {
    mode: &'static str,
    profile: String,
    menu_mode: bool,
    snapshot: SettingsSnapshot,
    seed: u64,
    map: Option<String>,
    tick: u64,
    dimensions: Dimensions,
    commands: Vec<String>,
    replay: ReplaySummary,
    parity_affecting: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn write_replay_meta(
    dir: &Path,
    resolved: &ResolvedConfig,
    args: &ReplayArgs,
    seed: u64,
    tick: u64,
    width: u32,
    height: u32,
    checkpoints: &[u64],
    session: &GameSession,
    menu_mode: bool,
) -> AppResult<()> {
    fs::create_dir_all(dir).map_err(|error| {
        AppError::runtime(format!(
            "cannot create replay output directory {}: {error}",
            dir.display()
        ))
    })?;
    let save = args
        .save_on_exit
        .as_ref()
        .or(args.save.as_ref())
        .map(|_| "<path>".to_owned());
    let mut snapshot = resolved.snapshot();
    // Keep the stable config identity hash but drop the run-specific path.
    snapshot.config_path = "<config>".to_owned();
    let profile = snapshot.profile.clone();
    let meta = ReplayMeta {
        mode: "replay",
        profile,
        menu_mode,
        snapshot,
        seed,
        map: session.map().map(|world| world.entry().level.clone()),
        tick,
        dimensions: Dimensions { width, height },
        commands: normalize_command_args(std::env::args()),
        replay: ReplaySummary {
            requested_ticks: args.ticks.unwrap_or(tick),
            checkpoint_ticks: checkpoints.to_vec(),
            inputs: normalized_path_echo(&args.inputs),
            frames_dir: normalized_path_echo(&args.frames_dir),
            save_on_exit: save.clone(),
            save,
        },
        parity_affecting: resolved.parity_affecting.clone(),
    };
    let mut text = serde_json::to_string_pretty(&meta)
        .map_err(|error| AppError::runtime(format!("cannot serialize meta.json: {error}")))?;
    text.push('\n');
    let path = dir.join("meta.json");
    write_atomic_bytes(&path, text.as_bytes())
        .map_err(|error| AppError::runtime(format!("cannot write {}: {error}", path.display())))?;
    Ok(())
}
