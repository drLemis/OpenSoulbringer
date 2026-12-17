#[path = "world_common.rs"]
mod common;

use std::process::{Command, Output};

use common::Fixture;

fn fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    fixture
}

fn run_play(fixture: &Fixture, extra: &[&str]) -> Output {
    let config = fixture.path("config.toml");
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG");
    command
        .arg("play")
        .arg("--config")
        .arg(&config)
        .arg("--data-root")
        .arg(&fixture.root);
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("run opensoulbringer play")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn headless_play_advances_ticks_and_saves_on_exit() {
    let fixture = fixture();
    let save_root = fixture.path("save_out");
    let output = run_play(
        &fixture,
        &[
            "--headless",
            "--map",
            "demo",
            "--seed",
            "5",
            "--auto-quit-after-ticks",
            "4",
            "--save-dir",
            save_root.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("map=demo"), "stdout: {stdout}");
    assert!(stdout.contains("ticks=4"), "stdout: {stdout}");
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        let path = save_root.join("save").join("save-1").join(file);
        assert!(path.is_file(), "missing {}", path.display());
    }
}

#[test]
fn play_option_and_startup_errors_are_clear_and_nonzero() {
    let fixture = fixture();

    let output = run_play(
        &fixture,
        &[
            "--headless",
            "--map",
            "nope",
            "--auto-quit-after-ticks",
            "1",
        ],
    );
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("cannot load map 'nope'"),
        "stderr: {}",
        stderr(&output)
    );

    let output = run_play(
        &fixture,
        &[
            "--headless",
            "--map",
            "demo",
            "--parity",
            "--set",
            "qol.dialogue_log=true",
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("--parity rejected"), "stderr: {err}");
    assert!(err.contains("qol.dialogue_log=true"), "stderr: {err}");

    let output = run_play(
        &fixture,
        &[
            "--headless",
            "--windowed",
            "--map",
            "demo",
            "--auto-quit-after-ticks",
            "1",
        ],
    );
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("mutually exclusive"),
        "stderr: {}",
        stderr(&output)
    );

    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(fixture.path("missing-root"))
        .arg("--headless")
        .output()
        .expect("run play");
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("does not exist"),
        "stderr: {}",
        stderr(&output)
    );
}
