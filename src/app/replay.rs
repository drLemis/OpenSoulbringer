//! Headless deterministic replay and checkpoint capture front end.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::config::{
    CliOverrides, LanguageSetting, ResolvedConfig, SettingsSnapshot, write_atomic_bytes,
};
use crate::renderer::{OutputMode, Renderer};
use crate::session::{GameSession, GameSnapshot};
use crate::world::{WorldRenderResources, WorldTilePages};

use super::cli::ReplayArgs;
use super::common::{
    AppContext, AppError, AppResult, load_ui_assets_for_language, render_session_frame,
};
use super::replay_input::{ReplayEvent, ReplayScript};
use super::terrain::{CameraPreference, CameraSource, TerrainView};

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

    let mut terrain = prepare_terrain_view(
        &mut renderer,
        &ctx.game_root,
        &session,
        args.camera,
        args.quiet,
    );
    let mut world_resources = if terrain.is_none() {
        upload_world_resources(&mut renderer, &session, args.quiet)?
    } else {
        None
    };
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

    let mut final_tick = 0u64;
    let mut quit_requested = false;
    let checkpoint_dir_ref = checkpoint_dir.as_deref();
    let frames_dir_ref = frames_dir.as_deref();

    for tick in 0..=stop_tick {
        if let Some(events) = script.by_tick.get(&tick) {
            for scheduled in events {
                apply_event(&mut session, &scheduled.event).map_err(|message| {
                    AppError::runtime(format!(
                        "replay input line {} at tick {tick}: {message}",
                        scheduled.line
                    ))
                })?;
                if matches!(scheduled.event, ReplayEvent::Quit) {
                    quit_requested = true;
                    break;
                }
            }
        }

        if checkpoint_set.contains(&tick) {
            if let Some(dir) = checkpoint_dir_ref {
                write_checkpoint(dir, tick, seed, width, height, &session)?;
            }
        }
        if capture_ticks.contains(&tick) {
            if let Some(dir) = frames_dir_ref {
                let frame = render_session_frame(
                    &mut renderer,
                    &session,
                    terrain.as_mut(),
                    world_resources.as_ref(),
                    ui.as_ref(),
                    None,
                    false,
                )?;
                let path = dir.join(format!("frame_{tick}.png"));
                frame.save_png(&path).map_err(|error| {
                    AppError::runtime(format!(
                        "cannot write replay frame {}: {error}",
                        path.display()
                    ))
                })?;
            }
        }

        final_tick = session.tick_count();
        if quit_requested || tick == stop_tick {
            break;
        }
        session.tick();
        final_tick = session.tick_count();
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
        )?;
    }

    if let Some(assets) = ui.take() {
        assets.release(&mut renderer);
    }
    if let Some(mut view) = terrain.take() {
        view.release(&mut renderer);
    }
    if let Some(mut resources) = world_resources.take() {
        resources.release(&mut renderer);
    }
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
    match TerrainView::prepare(renderer, data_root, world, save_camera.as_ref(), preference) {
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

fn apply_event(session: &mut GameSession, event: &ReplayEvent) -> Result<(), String> {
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
        ReplayEvent::Quit => Ok(()),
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
}

/// Build a checkpoint document from the live session.
fn build_checkpoint(
    tick: u64,
    seed: u64,
    width: u32,
    height: u32,
    session: &GameSession,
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
    )
}

fn checkpoint_from_snapshot(
    tick: u64,
    seed: u64,
    width: u32,
    height: u32,
    snapshot: &GameSnapshot,
    persistent_snapshot_sha256: String,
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
    }
}

fn write_checkpoint(
    dir: &Path,
    tick: u64,
    seed: u64,
    width: u32,
    height: u32,
    session: &GameSession,
) -> AppResult<PathBuf> {
    let document = build_checkpoint(tick, seed, width, height, session);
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
    let meta = ReplayMeta {
        mode: "replay",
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
