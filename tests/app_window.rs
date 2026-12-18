#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::Fixture;
use opensoulbringer::entity::WorldPosition;
use opensoulbringer::session::{CameraMode, GameSession, SessionConfig};

fn assert_save_files(save_root: &std::path::Path) {
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        let path = save_root.join("save").join("save-1").join(file);
        assert!(
            path.is_file(),
            "missing save-on-exit file {}",
            path.display()
        );
    }
}

#[test]
#[ignore = "opens a real window briefly; run manually with --ignored"]
fn windowed_play_synthetic_map_auto_quits_and_saves_on_exit() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    let save_root = fixture.path("save_out");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("1")
        .arg("--width")
        .arg("320")
        .arg("--height")
        .arg("240")
        .arg("--auto-quit-after-ticks")
        .arg("3")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run opensoulbringer play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "window run failed: {stderr}");
    assert_save_files(&save_root);
}

#[test]
#[ignore = "opens a real window briefly; run manually with --ignored"]
fn windowed_play_present_qol_options_and_window_persistence_smoke() {
    let fixture = Fixture::new();
    // Put the active config outside the synthetic game root so the persistence
    // sidecar is allowed beside it.
    let config_path = fixture.root.with_extension("present-config.toml");
    let sidecar_path = fixture
        .root
        .with_extension("present-config.toml.window.json");
    let _ = fs::remove_file(&config_path);
    let _ = fs::remove_file(&sidecar_path);
    fs::write(
        &config_path,
        r#"schema_version = 1

[display]
mode = "windowed"
width = 320
height = 240
keep_aspect = true
integer_scale = true
sharp_bilinear = true
vsync = true
window_persist = true
"#,
    )
    .expect("write config");
    let save_root = fixture.path("save_out_qol");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .arg("play")
        .arg("--config")
        .arg(&config_path)
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("2")
        .arg("--auto-quit-after-ticks")
        .arg("3")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run opensoulbringer play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "window run failed: {stderr}");
    assert_save_files(&save_root);
    let sidecar =
        fs::read_to_string(&sidecar_path).expect("window placement sidecar written on exit");
    assert!(sidecar.contains("\"width\""), "sidecar: {sidecar}");
    let value: serde_json::Value = serde_json::from_str(&sidecar).expect("sidecar JSON");
    assert!(value["width"].as_u64().is_some_and(|w| w > 0 && w <= 8192));
    assert!(value["height"].as_u64().is_some_and(|h| h > 0 && h <= 8192));
    let _ = fs::remove_file(&sidecar_path);
    let _ = fs::remove_file(&config_path);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR; opens a real window briefly"]
fn windowed_save_quit_relaunch_load_restores_live_state_with_real_data() {
    let root = PathBuf::from(
        std::env::var_os("SOULBRINGER_GAME_DIR")
            .expect("set SOULBRINGER_GAME_DIR to the original game root before running this test"),
    );
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");

    let original_slot = root.join("data").join("save").join("save-1");
    let prepared = fixture.path("prepared").join("save2");
    fs::create_dir_all(&prepared).expect("create prepared slot");
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(original_slot.join(file), prepared.join(file)).expect("copy original component");
    }
    if original_slot.join("s_live.json").is_file() {
        fs::copy(
            original_slot.join("s_live.json"),
            prepared.join("s_live.json"),
        )
        .expect("copy original sidecar");
    }

    let mut session =
        GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("prepare session");
    session
        .load_from_path(&prepared)
        .expect("load prepared slot");
    let expected_position = WorldPosition::new(1234, 2345, 99);
    let expected_facing = 0.625f32;
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.position = expected_position;
        player.facing = expected_facing;
    }
    session
        .execute_action("SetPCModel", &["PCstage1"])
        .expect("SetPCModel");
    session
        .execute_action("CamCut", &["pos01", "45"])
        .expect("CamCut");
    session
        .execute_action("CamNLock", &["45"])
        .expect("CamNLock");
    session
        .execute_action("AddControl", &["P", "LookAtFollow", "P"])
        .expect("AddControl LookAtFollow");
    session.save_to_path(&prepared).expect("save prepared slot");
    let prepared_snapshot = session.game_snapshot();
    let prepared_p = prepared_snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case("P"))
        .expect("prepared P actor");
    assert!(!prepared_p.controllers.is_empty());

    let run_window = |load_dir: &Path, save_root: &Path| -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
            .env_remove("SOULBRINGER_GAME_DIR")
            .env_remove("OPENSOULBRINGER_CONFIG")
            .env("OPENSOULBRINGER_AUDIO", "null")
            .arg("play")
            .arg("--config")
            .arg(fixture.path("config.toml"))
            .arg("--data-root")
            .arg(&root)
            .arg("--load")
            .arg(load_dir)
            .arg("--seed")
            .arg("5")
            .arg("--skip-intro")
            .arg("--width")
            .arg("320")
            .arg("--height")
            .arg("240")
            .arg("--auto-quit-after-ticks")
            .arg("1")
            .arg("--save-dir")
            .arg(save_root)
            .output()
            .expect("run opensoulbringer play");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            output.status.success(),
            "window run loading {} failed: {stderr}",
            load_dir.display()
        );
        stderr
    };

    let save_root_one = fixture.path("window_save_1");
    let stderr_one = run_window(&prepared, &save_root_one);
    let saved_one = save_root_one.join("save").join("save2");
    assert!(
        saved_one.join("s_main.sav").is_file(),
        "window save missing ({stderr_one})"
    );

    // Quit, relaunch the windowed game from the generated save, and save again.
    let save_root_two = fixture.path("window_save_2");
    let stderr_two = run_window(&saved_one, &save_root_two);
    let saved_two = save_root_two.join("save").join("save2");
    assert!(
        saved_two.join("s_main.sav").is_file(),
        "second window save missing ({stderr_two})"
    );

    let mut reloaded =
        GameSession::new(SessionConfig::new(&root).with_seed(9)).expect("reload session");
    reloaded
        .load_from_path(&saved_two)
        .expect("load final window save");
    let after = reloaded.game_snapshot();
    let player = after
        .entities
        .characters
        .iter()
        .find(|character| character.script_id.eq_ignore_ascii_case("P"))
        .expect("player P after reload");
    assert_eq!(
        player.position, expected_position,
        "windowed load must keep the moved position instead of using the preview start"
    );
    assert_eq!(player.facing.to_bits(), expected_facing.to_bits());
    assert_eq!(after.scripts.player_model.as_deref(), Some("PCstage1"));
    assert_eq!(after.presentation.camera.mode, CameraMode::Locked);
    assert_eq!(
        after.presentation.camera.current_preset.as_deref(),
        Some("pos01")
    );
    let p_actor = after
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case("P"))
        .expect("P actor after reload");
    assert!(
        p_actor.controllers.iter().any(|controller| matches!(
            controller.kind,
            opensoulbringer::ai::ControllerKind::LookAt(_)
        )),
        "AI controller must survive window save, quit, relaunch, and load"
    );
}

#[test]
#[ignore = "opens a real borderless window briefly; run manually with --ignored"]
fn windowed_play_borderless_option_auto_quits_after_ticks() {
    let fixture = Fixture::new();
    let config_path = fixture.root.with_extension("borderless-config.toml");
    let _ = fs::remove_file(&config_path);
    fs::write(
        &config_path,
        r#"schema_version = 1

[display]
mode = "borderless"
keep_aspect = true
"#,
    )
    .expect("write config");
    let save_root = fixture.path("save_out_borderless");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .arg("play")
        .arg("--config")
        .arg(&config_path)
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("4")
        .arg("--auto-quit-after-ticks")
        .arg("2")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run opensoulbringer play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "window run failed: {stderr}");
    assert_save_files(&save_root);
    let _ = fs::remove_file(&config_path);
}

#[test]
#[ignore = "opens a real window briefly; run manually with --ignored"]
fn windowed_play_audio_enabled_and_skip_intro_smoke() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\nFRONTEND=1\n");
    // Invalid intro bytes prove --skip-intro bypasses opening the asset.
    fixture.write("data/intro.bik", b"not a bink file");
    let save_root = fixture.path("save_out_audio_skip_intro");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .env("OPENSOULBRINGER_AUDIO", "real")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("5")
        .arg("--skip-intro")
        .arg("--auto-quit-after-ticks")
        .arg("3")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run opensoulbringer play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "window run failed: {stderr}");
    assert_save_files(&save_root);
    assert!(
        !stderr.contains("intro cutscene"),
        "--skip-intro should not open intro: {stderr}"
    );
}

#[test]
#[ignore = "opens a real window briefly; run manually with --ignored"]
fn windowed_play_scene_transition_fade_smoke() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    let save_root = fixture.path("save_out_fade_transition");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("7")
        .arg("--width")
        .arg("320")
        .arg("--height")
        .arg("240")
        .arg("--auto-quit-after-ticks")
        .arg("2")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run opensoulbringer play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "window run failed: {stderr}");
    assert_save_files(&save_root);
}

#[test]
#[ignore = "opens a real window briefly; run manually with --ignored"]
fn windowed_play_invalid_intro_falls_back_to_map() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\nFRONTEND=1\n");
    fixture.write("data/intro.bik", b"not a bink file");
    let save_root = fixture.path("save_out_bad_intro");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .env("OPENSOULBRINGER_AUDIO", "null")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("6")
        .arg("--auto-quit-after-ticks")
        .arg("2")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run opensoulbringer play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "window run failed: {stderr}");
    assert!(
        stderr.contains("cannot start intro cutscene"),
        "expected intro fallback warning, stderr: {stderr}"
    );
    assert_save_files(&save_root);
}
