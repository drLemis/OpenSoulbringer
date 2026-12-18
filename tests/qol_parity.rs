#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::Fixture;

fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn synthetic_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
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
fn default_config_and_all_qol_toggles_produce_identical_replay_frames_and_checkpoints() {
    let fixture = synthetic_fixture();
    let inputs = write_inputs(
        &fixture,
        "inputs.txt",
        "tick 0 post_message iPing\nwait 2\nskip_speech\n",
    );
    let default_dir = fixture.path("default_qol_parity");
    let default_save = fixture.path("default_qol_save");
    let default_output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "11",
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

    let qol_dir = fixture.path("qol_parity");
    let qol_save = fixture.path("qol_save");
    let qol_output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "11",
            "--ticks",
            "4",
            "--checkpoint-ticks",
            "0,4",
            "--frames-dir",
            qol_dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--save-on-exit",
            qol_save.to_str().unwrap(),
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
            "--quiet",
        ],
    );
    assert!(
        qol_output.status.success(),
        "QoL-toggled replay failed: {}",
        stderr(&qol_output)
    );

    for tick in [0u64, 4] {
        assert_eq!(
            fs::read(default_dir.join(format!("checkpoint_{tick}.json"))).unwrap(),
            fs::read(qol_dir.join(format!("checkpoint_{tick}.json"))).unwrap(),
            "checkpoint tick {tick} must ignore QoL options"
        );
        let default_frame = default_dir.join(format!("frame_{tick}.png"));
        let qol_frame = qol_dir.join(format!("frame_{tick}.png"));
        assert_eq!(png_dimensions(&default_frame), (640, 480));
        assert_eq!(png_dimensions(&qol_frame), (640, 480));
        assert_eq!(
            fs::read(&default_frame).unwrap(),
            fs::read(&qol_frame).unwrap(),
            "frame tick {tick} must ignore QoL options"
        );
    }

    // Save bytes are also unchanged by QoL toggles.
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert_eq!(
            fs::read(default_save.join(file)).unwrap(),
            fs::read(qol_save.join(file)).unwrap(),
            "save file {file} must ignore QoL options"
        );
    }
}

#[test]
fn parity_guard_rejects_parity_affecting_qol_options_and_allows_non_parity_ones() {
    let fixture = synthetic_fixture();
    let rejected = [
        "qol.key_rebinding=true",
        "qol.mouse_sensitivity=2",
        "qol.invert_x=true",
        "qol.invert_y=true",
        "qol.dialogue_log=true",
        "qol.number_choices=true",
        "qol.subtitle_contrast=outline",
        "qol.subtitle_contrast=backing",
        "qol.inventory_sort=name",
        "qol.inventory_sort=category",
        "qol.inventory_filter=true",
        "qol.item_tooltips=true",
    ];
    for key in rejected {
        let output = run_replay(
            &fixture,
            &["--map", "demo", "--ticks", "1", "--parity", "--set", key],
        );
        assert!(!output.status.success(), "{key} must fail --parity");
        let err = stderr(&output);
        assert!(err.contains("--parity rejected"), "stderr: {err}");
        assert!(err.contains(key), "stderr for {key}: {err}");
    }

    let allowed = [
        "qol.pointer_capture=true",
        "save.quicksave=true",
        "save.atomic=false",
        "save.backups=false",
    ];
    let meta_dir = fixture.path("parity_allowed_meta");
    for key in allowed {
        let output = run_replay(
            &fixture,
            &[
                "--map",
                "demo",
                "--ticks",
                "1",
                "--checkpoint-dir",
                meta_dir.to_str().unwrap(),
                "--parity",
                "--set",
                key,
                "--quiet",
            ],
        );
        assert!(
            output.status.success(),
            "{key} must be allowed under --parity: {}",
            stderr(&output)
        );
    }
}
