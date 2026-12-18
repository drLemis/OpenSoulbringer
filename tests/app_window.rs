#[path = "world_common.rs"]
mod common;

use std::fs;
use std::process::Command;

use common::Fixture;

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
