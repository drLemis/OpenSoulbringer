//! Phase 7 P7.3 ignored original-data content audit and deterministic
//! playthrough segment tests.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test content_playthrough_real_data -- --ignored --nocapture --test-threads=1

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use opensoulbringer::audio::{
    AudioAssets, KNOWN_MISSING_MUSIC_FILES, KNOWN_MISSING_WAV_FILES, WavTable, WsfxTable,
};
use opensoulbringer::config::sha256_hex;
use opensoulbringer::data::bink::read_metadata;
use opensoulbringer::dialogue::{ProfileRegistry, load_stage1_dictionary};
use opensoulbringer::render3d::ObModel;
use opensoulbringer::render3d::pages::TextureCache;
use opensoulbringer::render3d::sprites::{CharacterProfile, Ty7Part};
use opensoulbringer::script::commands;
use opensoulbringer::script::parser::{
    Argument, BlockKind, Command, Script, Statement, parse_script_named,
};
use opensoulbringer::session::{GameSession, GameSnapshot, ScriptToggles, SessionConfig};
use opensoulbringer::text::{FontSet, GlyphPages};
use opensoulbringer::world::WorldTilePages;

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn audit_config(root: &Path) -> SessionConfig {
    let mut toggles = ScriptToggles::default();
    toggles.poll_vigs = false;
    SessionConfig::new(root)
        .with_seed(17)
        .with_script_toggles(toggles)
}

/// Drive a pending script job with deterministic speech/menu input.
/// Returns the number of ticks spent and whether the job completed.
fn drive_job(session: &mut GameSession, max_ticks: usize) -> (usize, bool) {
    let mut ticks = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() && ticks < max_ticks {
        if session.dialogue().is_speaking() {
            session.skip_speech();
        }
        if session.dialogue().menu_active() {
            let _ = session.choose_row(0);
        }
        session.tick();
        ticks += 1;
    }
    let completed = session.game_snapshot().scripts.pending_job.is_none();
    (ticks, completed)
}

fn script_files(root: &Path) -> Vec<PathBuf> {
    let script_dir = root.join("data").join("script");
    let mut files: Vec<PathBuf> = fs::read_dir(&script_dir)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", script_dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("s"))
        })
        .collect();
    files.sort_by(|left, right| {
        left.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .cmp(
                &right
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase(),
            )
    });
    files
}

fn parse_all_scripts(root: &Path) -> Vec<(String, Script)> {
    script_files(root)
        .into_iter()
        .map(|path| {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_owned();
            let source =
                fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {file_name}: {err}"));
            let script = parse_script_named(&file_name, &source)
                .unwrap_or_else(|errors| panic!("parse {file_name} failed: {errors:?}"));
            (file_name, script)
        })
        .collect()
}

fn visit_commands<F: FnMut(&Command)>(statements: &[Statement], visit: &mut F) {
    for statement in statements {
        match statement {
            Statement::Command(command) => visit(command),
            Statement::If {
                then_branch,
                else_branch,
                ..
            } => {
                visit_commands(then_branch, visit);
                if let Some(else_branch) = else_branch {
                    visit_commands(else_branch, visit);
                }
            }
            Statement::While { body, .. } => visit_commands(body, visit),
            Statement::Switch { cases, default, .. } => {
                for case in cases {
                    visit_commands(&case.body, visit);
                }
                if let Some(default) = default {
                    visit_commands(&default.body, visit);
                }
            }
        }
    }
}

fn argument_text(argument: &Argument) -> String {
    match argument {
        Argument::Int(value) => value.to_string(),
        Argument::String(value) | Argument::Word(value) => value.clone(),
    }
}

fn for_each_script_command(root: &Path, mut visit: impl FnMut(&str, &Command)) -> usize {
    let scripts = parse_all_scripts(root);
    let mut count = 0usize;
    for (file_name, script) in &scripts {
        for block in &script.blocks {
            visit_commands(&block.body, &mut |command| {
                count += 1;
                visit(file_name, command);
            });
        }
    }
    count
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_all_maps_content_audit() {
    let root = game_root();
    let mut session = GameSession::new(audit_config(&root)).expect("session");

    let global_errors: BTreeMap<String, usize> = session
        .script_errors()
        .iter()
        .map(|error| {
            let key = error
                .command
                .clone()
                .unwrap_or_else(|| error.message.clone());
            (key, 1)
        })
        .fold(BTreeMap::new(), |mut map, (key, count)| {
            *map.entry(key).or_insert(0) += count;
            map
        });
    eprintln!("global setup errors: {global_errors:?}");
    eprintln!(
        "session scripts parsed: {} (parse issues: {})",
        session.script_count(),
        session.script_parse_issue_count()
    );
    session.clear_script_errors();

    let maps: Vec<String> = session
        .maps()
        .entries()
        .iter()
        .map(|entry| entry.level.clone())
        .collect();
    assert_eq!(maps.len(), 58, "expected 58 rows in data/maps.dat");
    assert_eq!(
        session.script_count(),
        69,
        "expected 69 scripts in data/script"
    );
    assert_eq!(session.script_parse_issue_count(), 0);

    let nwobj_maps: BTreeSet<String> = session
        .nwobj()
        .objects
        .iter()
        .map(|object| object.map.to_ascii_lowercase())
        .collect();
    eprintln!(
        "NWOBJ records={} contained={} distinct maps={}",
        session.nwobj().record_count(),
        session.nwobj().contained_item_count(),
        nwobj_maps.len()
    );
    assert_eq!(nwobj_maps.len(), 50, "expected 50 NWOBJ map names");
    for nwobj_map in &nwobj_maps {
        assert!(
            session.maps().resolve(nwobj_map).is_some(),
            "NWOBJ map '{nwobj_map}' is missing from maps.dat"
        );
    }

    let mut failures = Vec::new();
    let mut total_characters = 0usize;
    let mut total_objects = 0usize;
    let mut total_doors = 0usize;
    let mut total_dat_objects = 0usize;
    let mut total_placements = 0usize;
    let mut total_models = 0usize;
    let mut total_hooks = 0usize;
    let mut total_ticks = 0usize;
    let mut max_ticks = 0usize;

    for map in &maps {
        session.clear_script_errors();
        if let Err(error) = session.load_map(map) {
            failures.push(format!("{map}: load failed: {error}"));
            eprintln!("MAP {map} LOAD_ERROR {error}");
            continue;
        }
        let (
            width,
            height,
            dat_objects,
            placements,
            models,
            areas,
            spt,
            spg,
            level_script_blocks,
            setup_blocks,
            vig_blocks,
        ) = {
            let world = session.world().expect("loaded world");
            let level_script = session.scripts().iter().find(|loaded| {
                Path::new(&loaded.file_name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(map))
            });
            let (blocks, setup, vig) = level_script.map_or((0, 0, 0), |loaded| {
                let blocks = loaded.script.blocks.len();
                let setup = loaded
                    .script
                    .blocks
                    .iter()
                    .filter(|block| matches!(block.kind, BlockKind::Setup))
                    .count();
                (blocks, setup, blocks - setup)
            });
            (
                world.width(),
                world.height(),
                world.objects().len(),
                world.placements().len(),
                world.models().len(),
                world.areas().len(),
                world.spt().len(),
                world.spg().len(),
                blocks,
                setup,
                vig,
            )
        };

        let (ticks, completed) = drive_job(&mut session, 5000);
        total_ticks += ticks;
        max_ticks = max_ticks.max(ticks);
        let snapshot = session.game_snapshot();
        let errors = session.script_errors().to_vec();
        let characters = snapshot.entities.characters.len();
        let objects = snapshot.entities.objects.len();
        let doors = snapshot.entities.doors.len();
        let map_hooks = session.presentation().map_hook_runs.clone();
        let loaded_scripts = snapshot.scripts.loaded_script_files.len();
        total_characters += characters;
        total_objects += objects;
        total_doors += doors;
        total_dat_objects += dat_objects;
        total_placements += placements;
        total_models += models;
        total_hooks += map_hooks.len();

        eprintln!(
            "MAP {map}: map={width}x{height} cells={} scripts_loaded={} level_blocks={level_script_blocks} setup={setup_blocks} vig={vig_blocks} hooks={map_hooks:?} entities(chars={characters},objects={objects},doors={doors}) dat_objects={dat_objects} nwobj_placements={placements} models={models} areas={areas} spt={spt} spg={spg} ticks={ticks} completed={completed} errors={}",
            width as usize * height as usize,
            loaded_scripts,
            errors.len()
        );
        for error in &errors {
            eprintln!(
                "  ERROR {map}: {}:{} [{}] {:?} {}",
                error.script, error.line, error.block, error.command, error.message
            );
        }

        if !completed {
            failures.push(format!(
                "{map}: pending job after {ticks} ticks (errors={})",
                errors.len()
            ));
        }
        if !errors.is_empty() {
            failures.push(format!("{map}: {} script errors", errors.len()));
        }
    }

    eprintln!(
        "ALL MAPS AUDIT: maps={} characters={} objects={} doors={} dat_objects={} nwobj_placements={} model_list_entries={} hook_runs={} total_ticks={} max_ticks={max_ticks} failures={}",
        maps.len(),
        total_characters,
        total_objects,
        total_doors,
        total_dat_objects,
        total_placements,
        total_models,
        total_hooks,
        total_ticks,
        failures.len()
    );
    assert_eq!(global_errors, BTreeMap::new());
    assert!(failures.is_empty(), "all-map audit failures: {failures:#?}");
    assert_eq!(session.script_parse_issue_count(), 0);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_all_scripts_parse_and_route() {
    let root = game_root();
    let files = script_files(&root);
    assert_eq!(files.len(), 69, "expected 69 scripts in data/script");

    let mut total_blocks = 0usize;
    let mut total_setup_blocks = 0usize;
    let mut total_vig_blocks = 0usize;
    let mut total_commands = 0usize;
    let mut distinct_commands = BTreeSet::new();
    let mut unsupported = Vec::new();
    let mut per_file = Vec::new();

    for path in &files {
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_owned();
        let source =
            fs::read_to_string(path).unwrap_or_else(|err| panic!("read {file_name}: {err}"));
        let script = parse_script_named(&file_name, &source)
            .unwrap_or_else(|errors| panic!("parse {file_name} failed: {errors:?}"));
        let blocks = script.blocks.len();
        let mut setup = 0usize;
        let mut vig = 0usize;
        let mut commands_in_file = 0usize;
        for block in &script.blocks {
            match &block.kind {
                BlockKind::Setup => setup += 1,
                BlockKind::Vig { .. } => vig += 1,
            }
            visit_commands(&block.body, &mut |command| {
                commands_in_file += 1;
                distinct_commands.insert(command.name.clone());
                if !commands::is_known_command(&command.name) {
                    unsupported.push(format!(
                        "{file_name}:{}: unknown command '{}'",
                        command.line, command.source_name
                    ));
                }
            });
        }
        total_blocks += blocks;
        total_setup_blocks += setup;
        total_vig_blocks += vig;
        total_commands += commands_in_file;
        per_file.push(format!(
            "{file_name}(blocks={blocks},setup={setup},vig={vig},commands={commands_in_file})"
        ));
    }

    eprintln!(
        "SCRIPTS PARSE/ROUTE: files={} blocks={} setup={} vig={} commands={} distinct_commands={} unsupported={}",
        files.len(),
        total_blocks,
        total_setup_blocks,
        total_vig_blocks,
        total_commands,
        distinct_commands.len(),
        unsupported.len()
    );
    eprintln!("PER SCRIPT: {}", per_file.join(", "));
    eprintln!(
        "registry: action_commands={} corpus_action_commands={} builtin_commands={} control_keywords={}",
        commands::ACTION_COMMANDS.len(),
        commands::CORPUS_ACTION_COMMANDS.len(),
        commands::BUILTIN_COMMANDS.len(),
        commands::CONTROL_KEYWORDS.len()
    );
    for command in commands::CORPUS_ACTION_COMMANDS {
        assert!(
            commands::is_known_command(command),
            "corpus command not routed: {command}"
        );
    }
    assert!(
        unsupported.is_empty(),
        "unrouted commands: {unsupported:#?}"
    );
    assert!(total_commands > 0);
    assert!(distinct_commands.len() >= 200);
}

struct ScriptAssetRefs {
    music: BTreeSet<String>,
    sfx: BTreeSet<String>,
    portraits: BTreeSet<String>,
    captures: BTreeSet<String>,
    music_sentinels: BTreeSet<String>,
}

fn collect_script_asset_refs(root: &Path) -> ScriptAssetRefs {
    let mut refs = ScriptAssetRefs {
        music: BTreeSet::new(),
        sfx: BTreeSet::new(),
        portraits: BTreeSet::new(),
        captures: BTreeSet::new(),
        music_sentinels: BTreeSet::new(),
    };
    for_each_script_command(root, |_file_name, command| {
        let args: Vec<String> = command.args.iter().map(argument_text).collect();
        match command.name.as_str() {
            "playmusic" | "playloopedmusic" => {
                if let Some(first) = args.first() {
                    let trimmed = first.trim().trim_matches('"');
                    if trimmed.to_ascii_lowercase().ends_with(".wav") {
                        refs.music.insert(trimmed.to_ascii_lowercase());
                    } else {
                        refs.music_sentinels.insert(trimmed.to_owned());
                    }
                }
            }
            "cacheportrait" | "changeprofileportrait" => {
                for arg in &args {
                    let trimmed = arg.trim().trim_matches('"');
                    if trimmed.to_ascii_lowercase().ends_with(".bin") {
                        refs.portraits.insert(trimmed.to_ascii_lowercase());
                    }
                }
            }
            "capture" | "tdcapture" => {
                if let Some(animation) = args.get(1) {
                    refs.captures.insert(animation.clone());
                }
            }
            name if name.contains("sfx") => {
                if let Some(first) = args.first() {
                    let trimmed = first.trim().trim_matches('"');
                    if trimmed.to_ascii_lowercase().ends_with(".wav") {
                        refs.sfx.insert(trimmed.to_ascii_lowercase());
                    }
                }
            }
            _ => {}
        }
    });
    refs
}

fn collect_profile_dirs(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    let has_ty7 = paths.iter().any(|path| {
        path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ty7"))
    });
    if has_ty7 {
        out.insert(dir.to_path_buf());
    }
    for path in paths {
        if path.is_dir() {
            collect_profile_dirs(&path, out);
        }
    }
}

fn directory_lowercase_names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("read {}: {err}", dir.display()))
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_ascii_lowercase))
        .collect()
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_asset_reference_audit() {
    let root = game_root();
    let mut session =
        GameSession::new(SessionConfig::new(&root).without_scripts()).expect("asset audit session");
    let maps: Vec<String> = session
        .maps()
        .entries()
        .iter()
        .map(|entry| entry.level.clone())
        .collect();
    assert_eq!(maps.len(), 58);

    let mut total_cell_pages = 0usize;
    let mut missing_cell_pages = Vec::new();
    let mut total_level_containers = 0usize;
    let mut total_b16_pages = 0usize;
    let mut b16_container_errors = Vec::new();
    let mut total_placement_models = 0usize;
    let mut missing_placement_models = Vec::new();
    let mut model_parse_errors = Vec::new();
    let mut total_unreferenced_models = 0usize;
    let mut unreferenced_missing_models = BTreeSet::new();
    let mut total_profiles = 0usize;
    let mut total_ty7_parts = 0usize;
    let mut total_ty7_files = 0usize;
    let mut profile_errors = Vec::new();
    let mut profiles_without_proportions = 0usize;
    let mut profiles_without_scaling = 0usize;

    for map in &maps {
        session
            .load_map(map)
            .unwrap_or_else(|err| panic!("load {map}: {err}"));
        let (level_dir, cell_pages, placement_models, dat_models) = {
            let world = session.world().expect("world");
            let cell_pages: BTreeSet<u8> = world.cells().iter().map(|cell| cell.tpage).collect();
            let placement_models: BTreeSet<String> = world
                .objects()
                .iter()
                .map(|object| object.model.clone())
                .collect();
            let dat_models: BTreeSet<String> = world.models().iter().cloned().collect();
            (
                world.level_dir().to_path_buf(),
                cell_pages,
                placement_models,
                dat_models,
            )
        };

        // Terrain pages through the render3d texture cache (bins.bin overrides
        // then global data/tpageNN.bin).
        let cache = TextureCache::for_level(&root, &level_dir, false)
            .unwrap_or_else(|err| panic!("texture cache for {map}: {err}"));
        for page in cell_pages {
            total_cell_pages += 1;
            if let Err(error) = cache.decode_page(&root, page) {
                missing_cell_pages.push(format!("{map}: page {page}: {error}"));
            }
        }

        // Level `.b16` containers through WorldTilePages (the documented
        // level container loader).
        match WorldTilePages::load_for_world(session.world().expect("world")) {
            Ok(pages) => {
                total_level_containers += pages.sources.len();
                total_b16_pages += pages.page_count();
            }
            Err(error) => b16_container_errors.push(format!("{map}: {error}")),
        }

        // `.ob` models referenced by `.dat` object placements
        // (`render3d::objects::load_models` loads exactly these names).
        for model in &placement_models {
            total_placement_models += 1;
            let path = level_dir.join(model);
            if !path.is_file() {
                missing_placement_models.push(format!("{map}: {model}"));
                continue;
            }
            if let Err(error) = ObModel::load(&path) {
                model_parse_errors.push(format!("{map}: {model}: {error}"));
            }
        }
        // Also report `.dat` MODEL= entries that exist in the model list but
        // are not referenced by any object placement. They are not loaded by
        // `load_models`, so a missing file here is informational.
        for model in dat_models.difference(&placement_models) {
            total_unreferenced_models += 1;
            if !level_dir.join(model).is_file() {
                unreferenced_missing_models.insert(format!("{map}: {model}"));
            }
        }

        // `.ty7` character profiles under the level folder.
        let mut profile_dirs = BTreeSet::new();
        collect_profile_dirs(&level_dir, &mut profile_dirs);
        for dir in profile_dirs {
            total_profiles += 1;
            match CharacterProfile::load(&dir) {
                Ok(profile) => {
                    total_ty7_parts += profile.parts.len();
                    let has_ty7 = profile.parts.len() > 0;
                    if has_ty7 {
                        total_ty7_files += fs::read_dir(&dir)
                            .map(|entries| {
                                entries
                                    .filter_map(|entry| entry.ok())
                                    .filter(|entry| {
                                        entry
                                            .path()
                                            .extension()
                                            .and_then(|ext| ext.to_str())
                                            .is_some_and(|ext| ext.eq_ignore_ascii_case("ty7"))
                                    })
                                    .count()
                            })
                            .unwrap_or(0);
                    }
                    if profile.proportions.is_empty() {
                        profiles_without_proportions += 1;
                    }
                    if profile.scaling.is_empty() {
                        profiles_without_scaling += 1;
                    }
                }
                Err(error) => profile_errors.push(format!("{}: {error}", dir.display())),
            }
        }
        let _ = &cache;
    }

    // Global `.ty7` files in data/ (for example BODY.ty7, DOVE.ty7, WING.ty7).
    let data_dir = root.join("data");
    let mut global_ty7_files = 0usize;
    let mut global_ty7_errors = Vec::new();
    for entry in fs::read_dir(&data_dir).expect("read data dir") {
        let path = entry.expect("entry").path();
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ty7"))
        {
            global_ty7_files += 1;
            if let Err(error) = Ty7Part::load(&path) {
                global_ty7_errors.push(format!("{}: {error}", path.display()));
            }
        }
    }

    // Fonts, glyph pages, and dialogue dictionary.
    let fonts = FontSet::load_dir(&data_dir).expect("load .fnt fonts");
    let font_names: Vec<&str> = fonts.names().collect();
    let glyphs = GlyphPages::load(&data_dir).expect("load glyph pages");
    let dictionary = load_stage1_dictionary(&root).expect("load Stage1 dictionary");

    // Portraits referenced by cinfo.dat and by script portrait commands.
    let profiles =
        ProfileRegistry::load_cinfo(&data_dir.join("cinfo.dat")).expect("load cinfo.dat");
    let ports_dir = data_dir.join("ports");
    let available_ports = directory_lowercase_names(&ports_dir);
    let mut cinfo_portraits = BTreeSet::new();
    let mut missing_cinfo_portraits = BTreeSet::new();
    for profile in profiles.profiles() {
        if let Some(portrait) = &profile.portrait {
            let lower = portrait.to_ascii_lowercase();
            cinfo_portraits.insert(lower.clone());
            if !available_ports.contains(&lower) {
                missing_cinfo_portraits.insert(lower);
            }
        }
    }
    let script_refs = collect_script_asset_refs(&root);
    let mut missing_script_portraits = BTreeSet::new();
    for portrait in &script_refs.portraits {
        if !available_ports.contains(portrait) {
            missing_script_portraits.insert(portrait.clone());
        }
    }

    // Audio tables, script sound/music references, and intro cutscene.
    let assets = AudioAssets::new(&root);
    let wavs = WavTable::parse(&fs::read(data_dir.join("wavs.dat")).expect("read wavs.dat"))
        .expect("parse wavs.dat");
    let wsfx = WsfxTable::parse(&fs::read(data_dir.join("wsfx.dat")).expect("read wsfx.dat"))
        .expect("parse wsfx.dat");
    let missing_report = assets.missing_report(&wavs, &wsfx).expect("missing report");
    let missing_wav_rows: BTreeSet<usize> =
        missing_report.wav_rows.iter().map(|row| row.row).collect();
    let missing_wav_files: BTreeSet<String> = missing_report
        .wav_rows
        .iter()
        .map(|row| row.file.to_ascii_lowercase())
        .collect();
    let expected_missing_wav_files: BTreeSet<String> = KNOWN_MISSING_WAV_FILES
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let missing_script_music: BTreeSet<String> = script_refs
        .music
        .iter()
        .filter(|name| assets.resolve_music_file(name).is_none())
        .cloned()
        .collect();
    let expected_missing_music: BTreeSet<String> = KNOWN_MISSING_MUSIC_FILES
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let missing_script_sfx: BTreeSet<String> = script_refs
        .sfx
        .iter()
        .filter(|name| assets.resolve_sfx_file(name).is_none())
        .cloned()
        .collect();
    let intro_path = assets.intro_bik_path();
    let intro_metadata = intro_path
        .as_ref()
        .and_then(|path| read_metadata(path).ok());
    let wsfx_levels: BTreeSet<String> = wsfx
        .records()
        .iter()
        .map(|record| record.level.to_ascii_lowercase())
        .collect();
    let map_levels: BTreeSet<String> = maps.iter().map(|map| map.to_ascii_lowercase()).collect();
    let wsfx_unknown_levels: BTreeSet<String> =
        wsfx_levels.difference(&map_levels).cloned().collect();

    eprintln!(
        "ASSET AUDIT maps={} cell_pages_checked={} missing_cell_pages={} level_b16_containers={} b16_pages={} container_errors={}",
        maps.len(),
        total_cell_pages,
        missing_cell_pages.len(),
        total_level_containers,
        total_b16_pages,
        b16_container_errors.len()
    );
    eprintln!(
        "ASSET AUDIT models: placement_model_refs={} missing_placement_models={} parse_errors={} unreferenced_model_list_entries={} unreferenced_missing={}",
        total_placement_models,
        missing_placement_models.len(),
        model_parse_errors.len(),
        total_unreferenced_models,
        unreferenced_missing_models.len()
    );
    eprintln!(
        "ASSET AUDIT ty7: profile_dirs={} profile_parts={} profile_ty7_files={} profile_errors={} without_proportions={} without_scaling={} global_ty7_files={} global_ty7_errors={} distinct_capture_animations={}",
        total_profiles,
        total_ty7_parts,
        total_ty7_files,
        profile_errors.len(),
        profiles_without_proportions,
        profiles_without_scaling,
        global_ty7_files,
        global_ty7_errors.len(),
        script_refs.captures.len()
    );
    eprintln!(
        "ASSET AUDIT text: fonts={} ({:?}) glyph_pages={} dictionary_entries={} cinfo_portraits={} missing_cinfo_portraits={:?} script_portraits={} missing_script_portraits={:?}",
        fonts.len(),
        font_names,
        glyphs.len(),
        dictionary.len(),
        cinfo_portraits.len(),
        missing_cinfo_portraits,
        script_refs.portraits.len(),
        missing_script_portraits
    );
    eprintln!(
        "ASSET AUDIT audio: wavs_rows={} missing_wav_rows={:?} missing_wav_files={:?} wsfx_records={} missing_wsfx={} script_music={} missing_script_music={:?} music_sentinels={:?} script_sfx={} missing_script_sfx={:?} wsfx_levels={} wsfx_unknown_levels={:?} intro={:?}",
        wavs.len(),
        missing_wav_rows,
        missing_wav_files,
        wsfx.len(),
        missing_report.wsfx_records.len(),
        script_refs.music.len(),
        missing_script_music,
        script_refs.music_sentinels,
        script_refs.sfx.len(),
        missing_script_sfx,
        wsfx_levels.len(),
        wsfx_unknown_levels,
        intro_metadata
            .as_ref()
            .map(|meta| (meta.width, meta.height, meta.frame_count))
    );
    for line in &missing_cell_pages {
        eprintln!("MISSING CELL PAGE {line}");
    }
    for line in &b16_container_errors {
        eprintln!("CONTAINER ERROR {line}");
    }
    for line in &missing_placement_models {
        eprintln!("MISSING PLACEMENT MODEL {line}");
    }
    for line in &model_parse_errors {
        eprintln!("MODEL PARSE ERROR {line}");
    }
    for line in &unreferenced_missing_models {
        eprintln!("UNREFERENCED MISSING MODEL {line}");
    }
    for line in &profile_errors {
        eprintln!("PROFILE ERROR {line}");
    }
    for line in &global_ty7_errors {
        eprintln!("GLOBAL TY7 ERROR {line}");
    }

    // Strict checks for loaders that define missing assets as errors.
    assert!(missing_cell_pages.is_empty(), "{missing_cell_pages:#?}");
    assert!(b16_container_errors.is_empty(), "{b16_container_errors:#?}");
    assert!(
        missing_placement_models.is_empty(),
        "{missing_placement_models:#?}"
    );
    assert!(model_parse_errors.is_empty(), "{model_parse_errors:#?}");
    assert!(profile_errors.is_empty(), "{profile_errors:#?}");
    assert!(global_ty7_errors.is_empty(), "{global_ty7_errors:#?}");
    assert!(!fonts.is_empty());
    assert_eq!(glyphs.len(), 4);
    assert!(!dictionary.is_empty());
    assert_eq!(missing_report.wsfx_records.len(), 0);
    assert_eq!(missing_wav_rows, BTreeSet::from([2, 718, 766]));
    assert_eq!(missing_wav_files, expected_missing_wav_files);
    assert_eq!(missing_script_music, expected_missing_music);
    assert!(missing_script_sfx.is_empty(), "{missing_script_sfx:#?}");
    // cinfo portrait files are not loaded by the session loader; missing ones
    // are pinned in `original_missing_asset_gap_diagnostic`.
    assert_eq!(
        missing_script_portraits,
        BTreeSet::from(["lghtstrl.bin".to_owned()])
    );
    let metadata = intro_metadata.expect("intro.bik metadata");
    assert_eq!((metadata.width, metadata.height), (320, 240));
    assert_eq!(metadata.frame_count, 2461);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_missing_asset_gap_diagnostic() {
    let root = game_root();
    let data_dir = root.join("data");

    // Original-data gaps that do not fail map/session loading today. Pinned
    // here so the main asset audit can stay strict on required loaders.
    let assets = AudioAssets::new(&root);
    let wavs = WavTable::parse(&fs::read(data_dir.join("wavs.dat")).expect("wavs.dat"))
        .expect("parse wavs.dat");
    let wsfx = WsfxTable::parse(&fs::read(data_dir.join("wsfx.dat")).expect("wsfx.dat"))
        .expect("parse wsfx.dat");
    let report = assets.missing_report(&wavs, &wsfx).expect("report");
    let missing_wavs: BTreeSet<String> = report
        .wav_rows
        .iter()
        .map(|row| format!("row {} {} -> {}", row.row, row.id, row.file))
        .collect();
    let script_refs = collect_script_asset_refs(&root);
    let missing_music: BTreeSet<String> = script_refs
        .music
        .iter()
        .filter(|name| assets.resolve_music_file(name).is_none())
        .cloned()
        .collect();
    let available_ports = directory_lowercase_names(&data_dir.join("ports"));
    let missing_ports: BTreeSet<String> = script_refs
        .portraits
        .iter()
        .filter(|name| !available_ports.contains(*name))
        .cloned()
        .collect();
    let profiles =
        ProfileRegistry::load_cinfo(&data_dir.join("cinfo.dat")).expect("load cinfo.dat");
    let missing_cinfo_portraits: BTreeSet<String> = profiles
        .profiles()
        .filter_map(|profile| profile.portrait.as_deref())
        .map(str::to_ascii_lowercase)
        .filter(|name| !available_ports.contains(name))
        .collect();
    let odd_models = {
        let mut session =
            GameSession::new(SessionConfig::new(&root).without_scripts()).expect("session");
        let maps: Vec<String> = session
            .maps()
            .entries()
            .iter()
            .map(|entry| entry.level.clone())
            .collect();
        let mut missing = BTreeSet::new();
        for map in maps {
            let _ = session.load_map(&map);
            if let Some(world) = session.world() {
                let referenced: BTreeSet<&str> = world
                    .objects()
                    .iter()
                    .map(|object| object.model.as_str())
                    .collect();
                for model in world.models() {
                    if !referenced.contains(model.as_str())
                        && !world.level_dir().join(model).is_file()
                    {
                        missing.insert(format!("{map}: {model}"));
                    }
                }
            }
        }
        missing
    };

    eprintln!(
        "KNOWN GAPS: missing_wav_rows={:?} missing_script_music={:?} missing_script_portraits={:?} missing_cinfo_portraits={:?} unreferenced_missing_models={:?}",
        missing_wavs, missing_music, missing_ports, missing_cinfo_portraits, odd_models
    );
    assert_eq!(missing_wavs.len(), 3);
    assert_eq!(missing_music.len(), 4);
    assert_eq!(missing_ports, BTreeSet::from(["lghtstrl.bin".to_owned()]));
    assert_eq!(
        missing_cinfo_portraits,
        BTreeSet::from([
            "dwarevl.bin".to_owned(),
            "gargosdmn.bin".to_owned(),
            "gargoshmn.bin".to_owned(),
            "vampire.bin".to_owned(),
        ])
    );
    assert_eq!(odd_models, BTreeSet::from(["dhex1: Bpoly.ob".to_owned()]));
}

fn write_discrete_state(snapshot: &GameSnapshot, out: &mut String, include_volatile: bool) {
    writeln!(
        out,
        "map_id={:?}",
        snapshot.map.as_ref().map(|map| map.map_id.as_str())
    )
    .unwrap();
    writeln!(
        out,
        "map_file={:?}",
        snapshot.map.as_ref().map(|map| map.map_file.as_str())
    )
    .unwrap();
    writeln!(out, "flags={:?}", snapshot.flags).unwrap();
    for entry in snapshot.quest_log.entries() {
        writeln!(
            out,
            "quest id={:?} title={:?} body={:?} field_a={} field_b={}",
            entry.id, entry.title, entry.body, entry.field_a, entry.field_b
        )
        .unwrap();
    }
    for character in &snapshot.entities.characters {
        let volatile = if include_volatile {
            format!(
                " profile={:?} pos=({},{},{}) facing_bits={:08x}",
                character.profile,
                character.position.x,
                character.position.y,
                character.position.z,
                character.facing.to_bits()
            )
        } else {
            String::new()
        };
        let identity = if include_volatile {
            format!("id={} ", character.id.0)
        } else {
            String::new()
        };
        writeln!(
            out,
            "character {identity}script_id={:?}{} hp={} max_hp={} secondary={:?} ep={} level={} gold={} flags={} alive={} visible={} serial={}",
            character.script_id,
            volatile,
            character.hp,
            character.max_hp,
            character.secondary,
            character.ep,
            character.level,
            character.gold,
            character.flags,
            character.alive,
            character.visible,
            character.serial_id
        )
        .unwrap();
    }
    writeln!(
        out,
        "item_pool slots={} active={} error={:?}",
        snapshot.inventory.item_pool.slots.len(),
        snapshot
            .inventory
            .item_pool
            .slots
            .iter()
            .filter(|slot| slot.is_some())
            .count(),
        snapshot.inventory.item_pool_error
    )
    .unwrap();
    for slot in &snapshot.inventory.item_pool.slots {
        if let Some(item) = slot {
            writeln!(
                out,
                "item pool_index={:?} object_id={:?} name={:?} tag={:?} stack={} charges={} durability={} flags={} identified={} examined={} children={:?}",
                item.pool_index,
                item.object_id,
                item.name,
                item.tag,
                item.stack_count,
                item.charges,
                item.durability,
                item.flags_raw,
                item.identified,
                item.examined,
                item.children
            )
            .unwrap();
        }
    }
    for character in &snapshot.inventory.characters {
        let backpack_used = character
            .backpack
            .slots
            .iter()
            .filter(|slot| slot.is_some())
            .count();
        writeln!(
            out,
            "inventory character={:?} gold={} backpack_capacity={} backpack_used={} held={:?} mirror={:?} left_hand={:?} equipment_slots={:?}",
            character.name,
            character.gold,
            character.backpack.capacity,
            backpack_used,
            character.equipment.held,
            character.equipment.equipped_mirror,
            character.equipment.left_hand,
            character.equipment.slots
        )
        .unwrap();
    }
    for door in &snapshot.entities.doors {
        writeln!(
            out,
            "door name={:?} map={:?} state={:?} flags={} speed_bits={:08x} ratio_bits={:08x} components={}",
            door.name,
            door.map,
            door.state,
            door.flags,
            door.speed.to_bits(),
            door.closed_ratio.to_bits(),
            door.component_count
        )
        .unwrap();
    }
}

fn canonical_state(session: &GameSession) -> String {
    let snapshot = session.game_snapshot();
    let mut out = String::new();
    writeln!(out, "tick={}", snapshot.tick).unwrap();
    writeln!(out, "rng_state={}", snapshot.rng_state).unwrap();
    writeln!(out, "last_random={}", snapshot.last_random).unwrap();
    write_discrete_state(&snapshot, &mut out, true);
    writeln!(
        out,
        "dialogue speaking={} menu_active={} line={:?} widescreen={} queue={:?}",
        snapshot.dialogue.speaking,
        snapshot.dialogue.menu_active,
        snapshot
            .dialogue
            .current_line
            .as_ref()
            .map(|line| line.id.as_str()),
        snapshot.dialogue.widescreen,
        snapshot.dialogue.message_queue
    )
    .unwrap();
    writeln!(
        out,
        "scripts errors={} pending_job={:?} pending_block={:?}",
        snapshot.scripts.error_count, snapshot.scripts.pending_job, snapshot.scripts.pending_block
    )
    .unwrap();
    let persistent = snapshot.persistent_snapshot();
    let persistent_sha = sha256_hex(format!("{persistent:?}").as_bytes());
    writeln!(out, "persistent_snapshot_sha256={persistent_sha}").unwrap();
    out
}

fn reload_equivalence_state(session: &GameSession) -> String {
    let snapshot = session.game_snapshot();
    let mut out = String::new();
    write_discrete_state(&snapshot, &mut out, false);
    out
}

fn run_eriv_arrival_segment(root: &Path, seed: u64) -> String {
    let mut session =
        GameSession::new(SessionConfig::new(root).with_seed(seed)).expect("segment session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    session.tick();
    assert!(session.flag("gd_PLAYED_INTRO").is_some());
    assert_eq!(session.presentation().fade.level, 100);

    let (ticks, completed) = drive_job(&mut session, 900);
    assert!(completed, "ferry job did not complete within 900 ticks");
    assert_eq!(session.script_errors(), &[]);
    assert!(session.flag("gd_ALLIS_LOCKED_DOOR").is_some());
    assert_eq!(
        session
            .quest_log()
            .entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ql001", "ql002"]
    );

    session.advance_ticks(100);
    assert_eq!(session.script_errors(), &[]);
    let canonical = canonical_state(&session);
    eprintln!(
        "SEGMENT 1 eriv arrival: ferry_ticks={ticks} total_ticks={} canonical_bytes={} sha256={}",
        session.tick_count(),
        canonical.len(),
        sha256_hex(canonical.as_bytes())
    );
    canonical
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_arrival_segment_is_deterministic() {
    let root = game_root();
    let first = run_eriv_arrival_segment(&root, 7);
    let second = run_eriv_arrival_segment(&root, 7);
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "eriv arrival canonical state must be byte-identical across fresh sessions"
    );
    assert!(first.contains("persistent_snapshot_sha256="));
}

fn backpack_item_id(
    session: &GameSession,
    character: &str,
    object_id: &str,
) -> Option<opensoulbringer::inventory::ItemId> {
    session
        .character_inventory(character)?
        .backpack
        .find_by_id(session.items(), session.item_db(), object_id)
        .ok()
        .flatten()
}

fn temp_save_dir(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "opensoulbringer_content_playthrough_{label}_{}",
        std::process::id()
    ))
}

fn run_eriv_talk_item_save_segment(root: &Path, seed: u64, label: &str) -> String {
    let mut session =
        GameSession::new(SessionConfig::new(root).with_seed(seed)).expect("segment session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    session.tick();
    let (ferry_ticks, completed) = drive_job(&mut session, 900);
    assert!(completed, "ferry job did not complete");
    assert_eq!(session.script_errors(), &[]);
    assert!(session.quest_log().get("ql001").is_some());
    assert!(session.quest_log().get("ql002").is_some());

    // Gift dialogue path: kill the brigand and interact with ALLIS.
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill brigand");
    session.post_message("iALLIS").expect("post iALLIS");
    session.tick();
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "TalkToAllis dialogue did not start"
    );
    let (talk_ticks, completed) = drive_job(&mut session, 300);
    assert!(completed, "TalkToAllis gift flow did not complete");
    assert_eq!(session.script_errors(), &[]);
    assert!(session.quest_log().get("ql002").is_some());
    assert!(session.flag("gt_ALLIS_GIVEN_RUNE_OF_KNIVES").is_some());

    // Item use: award a real apple and a real armor piece, heal HP, then equip.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.max_hp = 100;
        player.set_hp(40);
    }
    session
        .execute_action("AwardOb", &["P", "apple", "apple", "2"])
        .expect("award apple");
    let apple = backpack_item_id(&session, "P", "apple").expect("apple in P backpack");
    let apple_before = session
        .items()
        .get_active(apple)
        .expect("apple active before use")
        .stack_count;
    assert!(
        apple_before >= 2,
        "expected awarded apple stack, got {apple_before}"
    );
    let use_outcome = session
        .use_item("P", "apple")
        .expect("use apple")
        .expect("apple has item-use spec");
    assert_eq!(use_outcome.spec.action_id, 0);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("player")
            .hp,
        60
    );
    assert_eq!(
        session
            .items()
            .get_active(apple)
            .expect("apple still active")
            .stack_count,
        apple_before - 1
    );
    session
        .execute_action("AwardOb", &["P", "ar_plt_hd_merc", "Merc Helm"])
        .expect("award merc helm");
    let helm = backpack_item_id(&session, "P", "ar_plt_hd_merc").expect("merc helm in P backpack");
    let equip = session.equip_item("P", helm).expect("equip merc helm");
    let inventory = session.character_inventory("P").expect("P inventory");
    assert_eq!(inventory.equipment.slots[equip.slot], Some(helm));

    let save_dir = temp_save_dir(label);
    let _ = fs::remove_dir_all(&save_dir);
    session.take_pending_events();
    session.reset_dialogue_transient();
    let before_reload_state = reload_equivalence_state(&session);
    let before_canonical = canonical_state(&session);
    session.save_to_path(&save_dir).expect("save segment");
    let save_hashes: Vec<String> = ["s_main.sav", "s_script.sav", "s_ai.sav"]
        .iter()
        .map(|file| {
            let bytes = fs::read(save_dir.join(file))
                .unwrap_or_else(|err| panic!("read saved {file} in {}: {err}", save_dir.display()));
            format!("{file}={}", sha256_hex(&bytes))
        })
        .collect();

    let mut reloaded =
        GameSession::new(SessionConfig::new(root).with_seed(seed + 100)).expect("reload session");
    reloaded
        .load_from_path(&save_dir)
        .expect("load saved segment");
    assert_eq!(reloaded.script_errors(), &[]);
    let after_reload_state = reload_equivalence_state(&reloaded);
    assert_eq!(
        before_reload_state, after_reload_state,
        "saved segment persisted discrete state must reload equivalently"
    );
    let after_canonical = canonical_state(&reloaded);
    let _ = fs::remove_dir_all(&save_dir);

    let combined = format!(
        "BEFORE\n{before_canonical}AFTER_RELOAD\n{after_canonical}SAVE_FILES {save_hashes:?}\n"
    );
    eprintln!(
        "SEGMENT 2 eriv talk/item/save: ferry_ticks={ferry_ticks} talk_ticks={talk_ticks} canonical_bytes={} sha256={} save_files={save_hashes:?}",
        combined.len(),
        sha256_hex(combined.as_bytes())
    );
    combined
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_talk_item_save_segment_is_deterministic() {
    let root = game_root();
    let first = run_eriv_talk_item_save_segment(&root, 11, "seg2_a");
    let second = run_eriv_talk_item_save_segment(&root, 11, "seg2_b");
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "eriv talk/item/save reload canonical state must be byte-identical across fresh runs"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_generated_save_reload_gap_diagnostic() {
    let root = game_root();
    let seed = 11;
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(seed)).expect("session");
    session.load_map("eriv").expect("load eriv");
    session.tick();
    let (_, completed) = drive_job(&mut session, 900);
    assert!(completed, "ferry job did not complete");
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill brigand");
    session.post_message("iALLIS").expect("post iALLIS");
    session.tick();
    let (_, completed) = drive_job(&mut session, 300);
    assert!(completed, "TalkToAllis did not complete");
    assert_eq!(session.script_errors(), &[]);

    let before = session.game_snapshot();
    let save_dir = temp_save_dir("reload_gap");
    let _ = fs::remove_dir_all(&save_dir);
    session.save_to_path(&save_dir).expect("save");
    let mut reloaded =
        GameSession::new(SessionConfig::new(&root).with_seed(seed + 100)).expect("reload session");
    reloaded.load_from_path(&save_dir).expect("load");
    let after = reloaded.game_snapshot();

    let mut gaps = Vec::new();
    let before_p = before
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "P");
    let after_p = after
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "P");
    if before_p.map(|character| character.facing.to_bits())
        != after_p.map(|character| character.facing.to_bits())
    {
        gaps.push(format!(
            "P facing before={:?} after={:?}",
            before_p.map(|character| character.facing),
            after_p.map(|character| character.facing)
        ));
    }
    let before_allis = before
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "ALLIS");
    let after_allis = after
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "ALLIS");
    if before_allis.map(|character| character.position)
        != after_allis.map(|character| character.position)
    {
        gaps.push(format!(
            "ALLIS position before={:?} after={:?}",
            before_allis.map(|character| character.position),
            after_allis.map(|character| character.position)
        ));
    }
    if before_allis.map(|character| character.profile.as_str())
        != after_allis.map(|character| character.profile.as_str())
    {
        gaps.push(format!(
            "ALLIS profile before={:?} after={:?}",
            before_allis.map(|character| character.profile.as_str()),
            after_allis.map(|character| character.profile.as_str())
        ));
    }
    let before_keys: BTreeMap<&str, &[String]> = before
        .entities
        .doors
        .iter()
        .map(|door| (door.name.as_str(), door.keys.as_slice()))
        .collect();
    let after_keys: BTreeMap<&str, &[String]> = after
        .entities
        .doors
        .iter()
        .map(|door| (door.name.as_str(), door.keys.as_slice()))
        .collect();
    if before_keys != after_keys {
        gaps.push(format!(
            "door keys before={before_keys:?} after={after_keys:?}"
        ));
    }
    if before.ai.actors.len() != after.ai.actors.len() {
        gaps.push(format!(
            "AI actors before={} after={}",
            before.ai.actors.len(),
            after.ai.actors.len()
        ));
    }
    if before.scripts.current_script != after.scripts.current_script {
        gaps.push(format!(
            "current_script before={:?} after={:?}",
            before.scripts.current_script, after.scripts.current_script
        ));
    }
    if before.scripts.player_model != after.scripts.player_model {
        gaps.push(format!(
            "player_model before={:?} after={:?}",
            before.scripts.player_model, after.scripts.player_model
        ));
    }
    eprintln!("KNOWN GENERATED-SAVE RELOAD GAPS: {gaps:#?}");
    assert!(gaps.is_empty(), "generated-save reload gaps: {gaps:#?}");
    assert_eq!(
        reload_equivalence_state(&session),
        reload_equivalence_state(&reloaded),
        "persisted discrete fields must still match across reload"
    );
    let _ = fs::remove_dir_all(&save_dir);
}
