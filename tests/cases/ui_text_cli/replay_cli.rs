use std::fs;

use crate::common::{
    Fixture, binary, png_dimensions, replay_fixture as synthetic_fixture, run_replay, stderr,
    write_inputs,
};
use opensoulbringer::config::sha256_hex;
use opensoulbringer::session::{GameSession, SessionConfig};
use serde_json::Value;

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
    assert!(
        stdout.contains("--camera <save|default|capture|follow>"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("--camera <save|default|capture|follow>"),
        "stdout: {stdout}"
    );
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
fn qol_and_present_pass_options_do_not_change_headless_replay_output() {
    let fixture = synthetic_fixture();
    let inputs = write_inputs(
        &fixture,
        "inputs_qol.txt",
        "tick 0 post_message iPing\ntick 0 fade 100 4\nwait 2\nskip_speech\n",
    );
    let default_dir = fixture.path("default_parity");
    let default_save = fixture.path("default_parity_save");
    let toggled_dir = fixture.path("toggled_parity");
    let toggled_save = fixture.path("toggled_parity_save");

    let default_output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "9",
            "--ticks",
            "4",
            "--checkpoint-ticks",
            "0,4",
            "--frames-dir",
            default_dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--save-on-exit",
            default_save.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(
        default_output.status.success(),
        "default replay failed: {}",
        stderr(&default_output)
    );

    let toggled_output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "9",
            "--ticks",
            "4",
            "--checkpoint-ticks",
            "0,4",
            "--frames-dir",
            toggled_dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--save-on-exit",
            toggled_save.to_str().unwrap(),
            "--set",
            "qol.key_rebinding=true",
            "--set",
            "qol.mouse_sensitivity=2.5",
            "--set",
            "qol.invert_x=true",
            "--set",
            "qol.invert_y=true",
            "--set",
            "qol.pointer_capture=true",
            "--set",
            "qol.dialogue_log=true",
            "--set",
            "qol.number_choices=true",
            "--set",
            "qol.subtitle_contrast=backing",
            "--set",
            "qol.inventory_sort=name",
            "--set",
            "qol.inventory_filter=true",
            "--set",
            "qol.item_tooltips=true",
            "--set",
            "save.quicksave=true",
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
        toggled_output.status.success(),
        "toggled replay failed: {}",
        stderr(&toggled_output)
    );

    for tick in [0u64, 4] {
        assert_eq!(
            fs::read(default_dir.join(format!("checkpoint_{tick}.json"))).unwrap(),
            fs::read(toggled_dir.join(format!("checkpoint_{tick}.json"))).unwrap(),
            "checkpoint tick {tick} must ignore presentation QoL options"
        );
        let default_frame = default_dir.join(format!("frame_{tick}.png"));
        let toggled_frame = toggled_dir.join(format!("frame_{tick}.png"));
        assert_eq!(png_dimensions(&default_frame), (640, 480));
        assert_eq!(png_dimensions(&toggled_frame), (640, 480));
        assert_eq!(
            fs::read(&default_frame).unwrap(),
            fs::read(&toggled_frame).unwrap(),
            "frame tick {tick} must ignore presentation QoL options"
        );
    }
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert_eq!(
            fs::read(default_save.join(file)).unwrap(),
            fs::read(toggled_save.join(file)).unwrap(),
            "save file {file} must ignore presentation QoL options"
        );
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
}
