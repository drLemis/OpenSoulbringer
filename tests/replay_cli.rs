#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::Fixture;
use opensoulbringer::config::sha256_hex;
use opensoulbringer::session::{GameSession, SessionConfig};
use serde_json::Value;

fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn write_synthetic_terrain_assets(fixture: &Fixture) {
    let mut palette = vec![0u8; 768];
    // Palette index 1 red, index 2 blue (6-bit components scaled by 4).
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 0, 63]);
    fixture.write("data/RPG.PAL", &palette);
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);
}

fn synthetic_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_terrain_assets(&fixture);
    fixture.write_text(
        "data/script/demo.s",
        r#"
SETUP
    AddCharacter P P
    Set gg_setup 1
    Set gg_count 5
END

VIG MessagePing MSG-iPing && !gg_pinged
    Add gg_pinged
    AddTo gg_count 3
END

VIG TimedPulse ONESEC && !gg_timed
    Add gg_timed
    AddTo gg_count 2
END
"#,
    );
    fixture.write_text("data/lang.dat", "english e\r\n");
    fixture.write(
        "data/lang/english/E_Stage1.uni",
        &utf16le_bom("e_as0001 - Ash Vo: \"Hello\"\r\ne_tx0001 \"Yes\"\r\ne_tx0003 \"Leave\"\r\n"),
    );
    fixture
}

fn write_inputs(fixture: &Fixture, name: &str, text: &str) -> PathBuf {
    fixture.write_text(name, text);
    fixture.path(name)
}

fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command.env_remove("SOULBRINGER_GAME_DIR");
    command.env_remove("OPENSOULBRINGER_CONFIG");
    command.env_remove("OPENSOULBRINGER_ENGINE");
    command
}

fn run_replay(fixture: &Fixture, extra: &[&str]) -> Output {
    let config = fixture.path("config.toml");
    let root = fixture.root.clone();
    let mut command = binary();
    command
        .arg("replay")
        .arg("--config")
        .arg(&config)
        .arg("--data-root")
        .arg(&root);
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("run opensoulbringer replay")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn png_dimensions(path: &Path) -> (u32, u32) {
    let bytes = fs::read(path).expect("read png");
    assert!(bytes.len() >= 24, "short png");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    (width, height)
}

#[test]
fn help_lists_play_and_replay_commands() {
    let output = binary().arg("--help").output().expect("run help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("opensoulbringer replay"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("opensoulbringer [play]"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("--checkpoint-ticks"), "stdout: {stdout}");
    assert!(stdout.contains("--menu-screen"), "stdout: {stdout}");
    assert!(stdout.contains("opensoulbringer inspect [OPTIONS]"));
}

#[test]
fn replay_synthetic_deterministic_checkpoints_frames_and_save_reload() {
    let fixture = synthetic_fixture();
    let inputs = write_inputs(
        &fixture,
        "inputs.txt",
        "tick 0 post_message iPing\nwait 5\n",
    );
    let out_a = fixture.path("out_a");
    let out_b = fixture.path("out_b");
    let save_dir = fixture.path("save_exit");

    let args_a = [
        "--map",
        "demo",
        "--seed",
        "42",
        "--ticks",
        "12",
        "--checkpoint-ticks",
        "0,10,12",
        "--frames-dir",
        out_a.to_str().unwrap(),
        "--inputs",
        inputs.to_str().unwrap(),
        "--save-on-exit",
        save_dir.to_str().unwrap(),
        "--quiet",
    ];
    let output_a = run_replay(&fixture, &args_a);
    assert!(
        output_a.status.success(),
        "run A failed: {}",
        stderr(&output_a)
    );
    let args_b = [
        "--map",
        "demo",
        "--seed",
        "42",
        "--ticks",
        "12",
        "--checkpoint-ticks",
        "0,10,12",
        "--frames-dir",
        out_b.to_str().unwrap(),
        "--inputs",
        inputs.to_str().unwrap(),
        "--save-on-exit",
        save_dir.to_str().unwrap(),
        "--quiet",
    ];
    let output_b = run_replay(&fixture, &args_b);
    assert!(
        output_b.status.success(),
        "run B failed: {}",
        stderr(&output_b)
    );

    for tick in [0u64, 10, 12] {
        let checkpoint_a = out_a.join(format!("checkpoint_{tick}.json"));
        let checkpoint_b = out_b.join(format!("checkpoint_{tick}.json"));
        assert!(checkpoint_a.is_file(), "missing {}", checkpoint_a.display());
        assert!(checkpoint_b.is_file(), "missing {}", checkpoint_b.display());
        let bytes_a = fs::read(&checkpoint_a).expect("read checkpoint A");
        let bytes_b = fs::read(&checkpoint_b).expect("read checkpoint B");
        assert_eq!(bytes_a, bytes_b, "checkpoint tick {tick} must be identical");

        let frame_a = out_a.join(format!("frame_{tick}.png"));
        let frame_b = out_b.join(format!("frame_{tick}.png"));
        assert_eq!(png_dimensions(&frame_a), (640, 480));
        assert_eq!(png_dimensions(&frame_b), (640, 480));
        assert_eq!(
            fs::read(&frame_a).expect("read frame A"),
            fs::read(&frame_b).expect("read frame B"),
            "frame tick {tick} must be byte-identical"
        );
    }

    let checkpoint_12 =
        fs::read_to_string(out_a.join("checkpoint_12.json")).expect("read checkpoint 12");
    let json: Value = serde_json::from_str(&checkpoint_12).expect("checkpoint JSON");
    assert_eq!(json["tick"], 12);
    assert_eq!(json["seed"], 42);
    assert_eq!(json["map"], "demo");
    assert_eq!(json["dimensions"]["width"], 640);
    assert_eq!(json["dimensions"]["height"], 480);
    assert_eq!(json["entities"]["character_count"], 1);
    assert_eq!(json["entities"]["characters"][0]["name"], "P");
    assert_eq!(json["inventory"]["item_slots"], 0);
    assert_eq!(json["dialogue"]["speaking"], false);
    assert_eq!(json["flags"]["gg_setup"], 1);
    assert_eq!(json["flags"]["gg_pinged"], 0);
    assert_eq!(json["flags"]["gg_timed"], 0);
    assert_eq!(json["flags"]["gg_count"], 10);
    let digest = json["persistent_snapshot_sha256"]
        .as_str()
        .expect("persistent digest");
    assert_eq!(digest.len(), 64);

    let meta: Value =
        serde_json::from_str(&fs::read_to_string(out_a.join("meta.json")).expect("read meta.json"))
            .expect("meta JSON");
    assert_eq!(meta["mode"], "replay");
    assert_eq!(meta["seed"], 42);
    assert_eq!(meta["tick"], 12);
    assert_eq!(meta["dimensions"]["width"], 640);
    assert!(meta["snapshot"]["effective"].is_object());
    assert!(meta["commands"].is_array());
    assert!(
        meta["parity_affecting"]
            .as_array()
            .is_some_and(Vec::is_empty)
    );
    let meta_bytes_a = fs::read(out_a.join("meta.json")).expect("read meta A");
    let meta_bytes_b = fs::read(out_b.join("meta.json")).expect("read meta B");
    assert_eq!(
        meta_bytes_a, meta_bytes_b,
        "meta.json must be byte-identical across staging directories"
    );
    let meta_text = String::from_utf8(meta_bytes_a).expect("meta utf8");
    assert!(
        !meta_text.contains(out_a.to_str().unwrap()),
        "meta.json must not echo staging path: {meta_text}"
    );
    assert!(
        !meta_text.contains(out_b.to_str().unwrap()),
        "meta.json must not echo staging path: {meta_text}"
    );
    assert_eq!(meta["replay"]["frames_dir"], "<path>");
    assert_eq!(meta["replay"]["inputs"], "<path>");
    assert_eq!(meta["replay"]["save_on_exit"], "<path>");

    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert!(
            save_dir.join(file).is_file(),
            "missing save file {}",
            save_dir.join(file).display()
        );
    }
    let mut reloaded =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(42)).expect("fresh session");
    reloaded
        .load_from_path(&save_dir)
        .expect("load save-on-exit bundle");
    let reloaded_digest =
        sha256_hex(format!("{:?}", reloaded.game_snapshot().persistent_snapshot()).as_bytes());
    assert_eq!(
        reloaded_digest, digest,
        "save-on-exit reload must match final checkpoint persistent snapshot"
    );
}

#[test]
fn present_pass_qol_options_do_not_change_headless_replay_output() {
    let fixture = synthetic_fixture();
    let inputs = write_inputs(
        &fixture,
        "inputs_qol.txt",
        "tick 0 post_message iPing\nwait 2\n",
    );
    let default_dir = fixture.path("default_present");
    let qol_dir = fixture.path("qol_present");

    let default_output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "9",
            "--ticks",
            "3",
            "--checkpoint-ticks",
            "0,3",
            "--frames-dir",
            default_dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(
        default_output.status.success(),
        "default replay failed: {}",
        stderr(&default_output)
    );

    let qol_output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "9",
            "--ticks",
            "3",
            "--checkpoint-ticks",
            "0,3",
            "--frames-dir",
            qol_dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--set",
            "display.keep_aspect=true",
            "--set",
            "display.integer_scale=true",
            "--set",
            "display.sharp_bilinear=true",
            "--set",
            "display.window_persist=true",
            "--set",
            "display.vsync=false",
            "--set",
            "display.frame_limit=30",
            "--quiet",
        ],
    );
    assert!(
        qol_output.status.success(),
        "present-option replay failed: {}",
        stderr(&qol_output)
    );

    for tick in [0u64, 3] {
        let default_checkpoint = default_dir.join(format!("checkpoint_{tick}.json"));
        let qol_checkpoint = qol_dir.join(format!("checkpoint_{tick}.json"));
        assert_eq!(
            fs::read(&default_checkpoint).expect("read default checkpoint"),
            fs::read(&qol_checkpoint).expect("read qol checkpoint"),
            "checkpoint tick {tick} must ignore present-pass QoL options"
        );
        let default_frame = default_dir.join(format!("frame_{tick}.png"));
        let qol_frame = qol_dir.join(format!("frame_{tick}.png"));
        assert_eq!(png_dimensions(&default_frame), (640, 480));
        assert_eq!(png_dimensions(&qol_frame), (640, 480));
        assert_eq!(
            fs::read(&default_frame).expect("read default frame"),
            fs::read(&qol_frame).expect("read qol frame"),
            "frame tick {tick} must ignore present-pass QoL options"
        );
    }

    // The parity guard still rejects active present-pass options even though
    // headless replay would ignore them.
    for key in [
        "display.keep_aspect=true",
        "display.integer_scale=true",
        "display.sharp_bilinear=true",
    ] {
        let output = run_replay(
            &fixture,
            &["--map", "demo", "--ticks", "1", "--parity", "--set", key],
        );
        assert!(!output.status.success(), "{key} must fail --parity");
        let err = stderr(&output);
        assert!(err.contains("--parity rejected"), "stderr: {err}");
        assert!(err.contains(key), "stderr: {err}");
    }
}

#[test]
fn replay_move_input_changes_player_position_and_respects_collision() {
    let fixture = synthetic_fixture();
    let dir = fixture.path("move_case");
    let free_input = write_inputs(&fixture, "move_free.txt", "tick 0 move 0 -0.5\n");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "1",
            "--ticks",
            "1",
            "--checkpoint-ticks",
            "1",
            "--checkpoint-dir",
            dir.to_str().unwrap(),
            "--inputs",
            free_input.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let json: Value = serde_json::from_str(
        &fs::read_to_string(dir.join("checkpoint_1.json")).expect("checkpoint 1"),
    )
    .expect("checkpoint JSON");
    // Synthetic player start is (182, 282) in cell (0, 1); moving north 0.5
    // cells reaches the walkable cell (0, 0) at y = 154.
    assert_eq!(json["entities"]["characters"][0]["x"], 182);
    assert_eq!(json["entities"]["characters"][0]["y"], 154);

    let blocked_input = write_inputs(&fixture, "move_blocked.txt", "tick 0 move 0.5 0\n");
    let blocked_dir = fixture.path("move_blocked");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "1",
            "--ticks",
            "1",
            "--checkpoint-ticks",
            "1",
            "--checkpoint-dir",
            blocked_dir.to_str().unwrap(),
            "--inputs",
            blocked_input.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let json: Value = serde_json::from_str(
        &fs::read_to_string(blocked_dir.join("checkpoint_1.json")).expect("checkpoint 1"),
    )
    .expect("checkpoint JSON");
    // Cell (1, 1) has hard collision in the synthetic fixture and is rejected.
    assert_eq!(json["entities"]["characters"][0]["x"], 182);
    assert_eq!(json["entities"]["characters"][0]["y"], 282);
}

#[test]
fn replay_errors_are_clear_and_nonzero() {
    let fixture = synthetic_fixture();

    // Missing data root.
    let missing = fixture.path("does_not_exist");
    let output = binary()
        .arg("replay")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&missing)
        .arg("--ticks")
        .arg("1")
        .output()
        .expect("run");
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(
        err.contains("data root") && err.contains("does not exist"),
        "stderr: {err}"
    );

    // Unknown map.
    let output = run_replay(&fixture, &["--map", "nope", "--ticks", "1"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("cannot load map 'nope'"), "stderr: {err}");

    // Invalid option.
    let output = binary()
        .arg("replay")
        .arg("--not-a-real-option")
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(2));
    let err = stderr(&output);
    assert!(err.contains("unknown argument"), "stderr: {err}");
    assert!(err.contains("Usage:"), "stderr: {err}");

    // Config error.
    fixture.write_text("bad_config.toml", "schema_version = \"bad\"\n");
    let output = binary()
        .arg("replay")
        .arg("--config")
        .arg(fixture.path("bad_config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--ticks")
        .arg("1")
        .output()
        .expect("run");
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("config"), "stderr: {err}");

    // Parity guard violation.
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "1",
            "--parity",
            "--set",
            "qol.dialogue_log=true",
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("--parity rejected"), "stderr: {err}");
    assert!(err.contains("qol.dialogue_log=true"), "stderr: {err}");

    let output = run_replay(
        &fixture,
        &[
            "--map", "demo", "--ticks", "1", "--parity", "--width", "800",
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("render.width=800"), "stderr: {err}");

    // Bad replay input script.
    let bad_inputs = write_inputs(&fixture, "bad_inputs.txt", "tick 0 teleport 1 2\n");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "2",
            "--inputs",
            bad_inputs.to_str().unwrap(),
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("invalid replay input"), "stderr: {err}");
    assert!(err.contains("line 1"), "stderr: {err}");

    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "2",
            "--inputs",
            fixture.path("missing_inputs.txt").to_str().unwrap(),
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("cannot read replay input"), "stderr: {err}");

    // Checkpoint beyond replay end tick.
    let output = run_replay(
        &fixture,
        &["--map", "demo", "--ticks", "5", "--checkpoint-ticks", "9"],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("checkpoint tick 9"), "stderr: {err}");
    assert!(err.contains("replay end tick 5"), "stderr: {err}");

    // Bad save target directory (a file exists where the directory is needed).
    fixture.write_text("not_a_dir", "x");
    let checkpoint_dir = fixture.path("checkpoints_bad_save");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "1",
            "--checkpoint-dir",
            checkpoint_dir.to_str().unwrap(),
            "--save-on-exit",
            fixture.path("not_a_dir").to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("save-on-exit failed"), "stderr: {err}");

    // Bad script fails session startup with the file name.
    fixture.write_text("data/script/broken.s", "SETUP\nIF (\nEND\n");
    let output = run_replay(&fixture, &["--map", "demo", "--ticks", "1"]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("broken.s"), "stderr: {err}");
}
