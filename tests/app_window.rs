#[path = "world_common.rs"]
mod common;

use std::process::Command;

use common::Fixture;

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
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        let path = save_root.join("save").join("save-1").join(file);
        assert!(
            path.is_file(),
            "missing save-on-exit file {}",
            path.display()
        );
    }
}
