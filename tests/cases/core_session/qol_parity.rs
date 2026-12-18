//! QoL parity-guard unit coverage plus CLI smoke tests.

use crate::common::{Fixture, binary, run_replay, stderr};
use opensoulbringer::config::{CliOverrides, Config, ConfigEnv, ConfigError, ResolveRequest};

fn config_request(fixture: &Fixture, key: &str, value: &str) -> ResolveRequest {
    ResolveRequest {
        cli: CliOverrides {
            config: Some(fixture.path("config.toml")),
            sets: vec![(key.to_owned(), value.to_owned())],
            parity: true,
            ..CliOverrides::default()
        },
        env: ConfigEnv {
            appdata: None,
            config: None,
            game_dir: None,
            engine: None,
            exe_dir: None,
        },
    }
}

#[test]
fn parity_guard_rejects_parity_affecting_qol_options_and_allows_non_parity_ones() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");

    let rejected = [
        ("qol.key_rebinding", "true"),
        ("qol.mouse_sensitivity", "2"),
        ("qol.invert_x", "true"),
        ("qol.invert_y", "true"),
        ("qol.dialogue_log", "true"),
        ("qol.number_choices", "true"),
        ("qol.subtitle_contrast", "outline"),
        ("qol.subtitle_contrast", "backing"),
        ("qol.inventory_sort", "name"),
        ("qol.inventory_sort", "category"),
        ("qol.inventory_filter", "true"),
        ("qol.item_tooltips", "true"),
        ("display.keep_aspect", "true"),
        ("display.integer_scale", "true"),
        ("display.sharp_bilinear", "true"),
    ];
    for (key, value) in rejected {
        let request = config_request(&fixture, key, value);
        let error = Config::resolve(&request).expect_err(key);
        match error {
            ConfigError::ParityBlocked { active } => {
                assert!(!active.is_empty(), "{key} must report active options");
                assert!(
                    active.iter().any(|entry| entry.starts_with(key)),
                    "{key}: {active:?}"
                );
            }
            other => panic!("{key}: unexpected error {other}"),
        }
    }

    let allowed = [
        ("qol.pointer_capture", "true"),
        ("save.quicksave", "true"),
        ("save.atomic", "false"),
        ("save.backups", "false"),
        ("display.window_persist", "true"),
    ];
    for (key, value) in allowed {
        let request = config_request(&fixture, key, value);
        let resolved = Config::resolve(&request)
            .unwrap_or_else(|error| panic!("{key} must be allowed under --parity: {error}"));
        assert!(resolved.parity_ok(), "{key} must keep parity ok");
    }

    // CLI smoke: one rejected case and one allowed case exercise the binary
    // wiring; the remaining keys are covered in-process above.
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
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

    let mut command = binary();
    command
        .arg("replay")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--ticks")
        .arg("1")
        .arg("--checkpoint-dir")
        .arg(fixture.path("parity_allowed_out"))
        .args(["--parity", "--quiet"]);
    for (key, value) in allowed {
        command.args(["--set", &format!("{key}={value}")]);
    }
    let output = command.output().expect("run replay");
    assert!(
        output.status.success(),
        "allowed non-parity sets failed: {}",
        stderr(&output)
    );
}
