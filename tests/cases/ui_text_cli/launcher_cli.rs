use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-launcher-cli-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, bytes).expect("write file");
}

fn toml_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

fn make_root(base: &Path, name: &str) -> PathBuf {
    let root = base.join(name);
    write(
        &root.join("data").join("nwobj.dat"),
        b"1\r\ngem tiger1 tpalace 2 14069 29191 0 0 0 100\r\n",
    );
    write(
        &root.join("data").join("maps.dat"),
        b"ER\teriv\teast.map\tER_allis_hut_out\r\nTP\ttpalace\ttpal.map\tTP_TD\r\n",
    );
    write(&root.join("data").join("script").join("setup.s"), b"");
    fs::create_dir_all(root.join("levels").join("eriv")).unwrap();
    root
}

fn binary(temp: &TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer-launcher"));
    command
        .env("APPDATA", temp.path().join("appdata"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .env_remove("OPENSOULBRINGER_ENGINE");
    command
}

fn output(command: &mut Command) -> Output {
    command.output().expect("run launcher binary")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_config(temp: &TempDir, root: &Path, extra: &str) -> PathBuf {
    let path = temp.path().join("config.toml");
    write(
        &path,
        format!(
            "schema_version = 1\nprofile = \"default\"\n[data]\nroot = \"{}\"\n{extra}",
            toml_path(root)
        )
        .as_bytes(),
    );
    path
}

#[test]
fn help_and_version_succeed() {
    let temp = TempDir::new("help");
    let out = output(binary(&temp).arg("--help"));
    assert_eq!(out.status.code(), Some(0));
    let text = stdout(&out);
    assert!(text.contains("opensoulbringer-launcher [OPTIONS]"));
    assert!(text.contains("--print-command"));
    assert!(text.contains("--validate-root"));
    assert!(text.contains("--tab <play|data|graphics|audio|qol|advanced|about>"));
    assert!(text.contains("--screenshot-dir"));

    let out = output(binary(&temp).arg("--version"));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stdout(&out).trim(),
        format!("opensoulbringer-launcher {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn print_command_emits_expected_json_with_spaces_and_profile() {
    let temp = TempDir::new("print-command");
    let root = make_root(temp.path(), "Game Root With Spaces");
    let config_path = temp.path().join("Config Dir").join("config.toml");
    write(
        &config_path,
        format!(
            "schema_version = 1\nprofile = \"default\"\n[data]\nroot = \"{}\"\n[profiles.speed]\n[profiles.speed.render]\nwidth = 800\n",
            toml_path(&root)
        )
        .as_bytes(),
    );
    let engine = temp.path().join("Engine Dir").join("engine.exe");
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--profile")
            .arg("speed")
            .arg("--engine")
            .arg(&engine),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("print-command JSON");
    assert_eq!(json["program"], engine.to_string_lossy().as_ref());
    assert_eq!(json["cwd"], root.to_string_lossy().as_ref());
    let args: Vec<&str> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert_eq!(
        args,
        vec![
            "--config",
            config_path.to_string_lossy().as_ref(),
            "--data-root",
            root.to_string_lossy().as_ref(),
            "--profile",
            "speed",
        ]
    );
}

#[test]
fn print_command_forwards_typed_and_set_overrides_and_enforces_parity() {
    let temp = TempDir::new("print-overrides");
    let root = make_root(temp.path(), "Game");
    let config_path = write_config(&temp, &root, "");
    let engine = temp.path().join("engine.exe");

    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--engine")
            .arg(&engine)
            .arg("--set")
            .arg("qol.dialogue_log=true")
            .arg("--width")
            .arg("800")
            .arg("--backend")
            .arg("vulkan"),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let args: Vec<String> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--set", "qol.dialogue_log=true"])
    );
    assert!(args.windows(2).any(|pair| pair == ["--width", "800"]));
    assert!(args.windows(2).any(|pair| pair == ["--backend", "vulkan"]));

    // --parity rejects the active QoL option and names it.
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--engine")
            .arg(&engine)
            .arg("--set")
            .arg("qol.dialogue_log=true")
            .arg("--parity"),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("qol.dialogue_log=true"));

    // A clean config passes --parity.
    let clean_config = temp.path().join("clean.toml");
    write(
        &clean_config,
        format!(
            "schema_version = 1\n[data]\nroot = \"{}\"\n",
            toml_path(&root)
        )
        .as_bytes(),
    );
    let write_config = &clean_config;
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(write_config)
            .arg("--engine")
            .arg(&engine)
            .arg("--parity")
            .arg("--set")
            .arg("qol.dialogue_log=false"),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let args: Vec<String> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    assert!(args.contains(&"--parity".to_owned()));
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--set", "qol.dialogue_log=false"])
    );
}

#[test]
fn print_command_forwards_ui_text_readability_sets_and_enforces_parity() {
    let temp = TempDir::new("print-readability");
    let root = make_root(temp.path(), "Game");
    let config_path = write_config(&temp, &root, "");
    let engine = temp.path().join("engine.exe");

    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--engine")
            .arg(&engine)
            .arg("--set")
            .arg("qol.ui_text_scale=1.5")
            .arg("--set")
            .arg("qol.ui_text_contrast=true"),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let args: Vec<String> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--set", "qol.ui_text_scale=1.5"])
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--set", "qol.ui_text_contrast=true"])
    );

    // --parity rejects non-default readability options and names both.
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--engine")
            .arg(&engine)
            .arg("--set")
            .arg("qol.ui_text_scale=1.5")
            .arg("--set")
            .arg("qol.ui_text_contrast=true")
            .arg("--parity"),
    );
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("qol.ui_text_scale=1.5"), "stderr: {err}");
    assert!(err.contains("qol.ui_text_contrast=true"), "stderr: {err}");

    // Restoring defaults with --set passes --parity.
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--engine")
            .arg(&engine)
            .arg("--parity")
            .arg("--set")
            .arg("qol.ui_text_scale=1.0")
            .arg("--set")
            .arg("qol.ui_text_contrast=false"),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    let args: Vec<String> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    assert!(args.contains(&"--parity".to_owned()));
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--set", "qol.ui_text_scale=1.0"])
    );
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--set", "qol.ui_text_contrast=false"])
    );
}

#[test]
fn print_command_errors_use_exit_code_two() {
    let temp = TempDir::new("print-errors");
    let root = make_root(temp.path(), "Game");
    let config_path = write_config(&temp, &root, "");

    // Explicit missing config.
    let missing = temp.path().join("missing.toml");
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&missing),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("does not exist"));

    // No data root configured.
    let empty_root_config = temp.path().join("empty.toml");
    write(&empty_root_config, b"schema_version = 1\n");
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&empty_root_config),
    );
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("no data root"), "stderr: {err}");
    assert!(err.contains("SOULBRINGER_GAME_DIR"));

    // Invalid data root lists blocking checks.
    let bad_root = temp.path().join("bad-root");
    fs::create_dir_all(bad_root.join("data")).unwrap();
    fs::create_dir_all(bad_root.join("levels")).unwrap();
    let bad_config = temp.path().join("bad.toml");
    write(
        &bad_config,
        format!(
            "schema_version = 1\n[data]\nroot = \"{}\"\n",
            toml_path(&bad_root)
        )
        .as_bytes(),
    );
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&bad_config),
    );
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("invalid data root"), "stderr: {err}");
    assert!(err.contains("nwobj.dat"), "stderr: {err}");

    // --config + --portable conflict.
    let out = output(
        binary(&temp)
            .arg("--print-command")
            .arg("--config")
            .arg(&config_path)
            .arg("--portable"),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("mutually exclusive"));

    // Unknown argument and unknown tab are usage errors.
    let out = output(binary(&temp).arg("--nope"));
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("unknown argument"));
    assert!(stderr(&out).contains("Usage:"));

    let out = output(binary(&temp).arg("--tab").arg("bogus"));
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("unknown tab"));
}

#[test]
fn validate_root_prints_json_and_uses_zero_or_one_exit_codes() {
    let temp = TempDir::new("validate");
    let root = make_root(temp.path(), "Game");
    let out = output(
        binary(&temp)
            .arg("--validate-root")
            .arg(&root)
            .stdin(std::process::Stdio::null()),
    );
    assert_eq!(out.status.code(), Some(0), "stderr: {}", stderr(&out));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).expect("report JSON");
    assert_eq!(json["blocking"], false);
    assert_eq!(json["flavor"], "retail");
    assert_eq!(
        json["resolved"]["game_root"],
        root.to_string_lossy().as_ref()
    );
    assert_eq!(json["required"].as_array().unwrap().len(), 4);
    assert!(
        json["required"]
            .as_array()
            .unwrap()
            .iter()
            .all(|check| check["state"] == "ok")
    );

    // Data folder also accepted.
    let out = output(binary(&temp).arg("--validate-root").arg(root.join("data")));
    assert_eq!(out.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        json["resolved"]["game_root"],
        root.to_string_lossy().as_ref()
    );

    // Invalid layout exits 1 with blocking list.
    let broken = temp.path().join("broken");
    fs::create_dir_all(broken.join("data")).unwrap();
    fs::create_dir_all(broken.join("levels")).unwrap();
    let out = output(binary(&temp).arg("--validate-root").arg(&broken));
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(json["blocking"], true);
    assert!(
        json["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|check| check["state"] == "missing")
    );

    // Nonexistent path exits 1 with an error field.
    let missing = temp.path().join("missing");
    let out = output(binary(&temp).arg("--validate-root").arg(&missing));
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(json["blocking"], true);
    assert!(json["error"].as_str().unwrap().contains("does not exist"));

    // Combining with --print-command is a usage error.
    let out = output(
        binary(&temp)
            .arg("--validate-root")
            .arg(&root)
            .arg("--print-command"),
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("cannot be combined"));
}

#[cfg(not(feature = "launcher"))]
#[test]
fn plain_start_without_launcher_feature_prints_build_hint_and_exits_two() {
    let temp = TempDir::new("no-ui");
    let mut cmd = binary(&temp);
    let out = output(&mut cmd);
    assert_eq!(out.status.code(), Some(2));
    let err = stderr(&out);
    assert!(err.contains("--features launcher"), "stderr: {err}");
    assert!(err.contains("--print-command"), "stderr: {err}");
}

#[cfg(feature = "launcher")]
#[test]
fn screenshot_exit_without_directory_is_a_usage_error() {
    let temp = TempDir::new("screenshot-usage");
    let out = output(binary(&temp).arg("--screenshot-exit"));
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("--screenshot-dir"));
}
