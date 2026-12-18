use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::config::{
    CheckState, CliOverrides, Config, ConfigEnv, ConfigPathSource, ResolveRequest, validate_root,
};
use opensoulbringer::launcher::{LauncherError, prepare_launch};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-setup-{label}-{}-{nanos}",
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

const VALID_NWOBJ: &[u8] = b"1\r\ngem tiger1 tpalace 2 14069 29191 0 0 0 100\r\n";
const VALID_MAPS: &[u8] =
    b"ER\teriv\teast.map\tER_allis_hut_out\r\nTP\ttpalace\ttpal.map\tTP_TD\r\n";

fn make_root(base: &Path, name: &str) -> PathBuf {
    let root = base.join(name);
    write(&root.join("data").join("nwobj.dat"), VALID_NWOBJ);
    write(&root.join("data").join("maps.dat"), VALID_MAPS);
    write(&root.join("data").join("script").join("setup.s"), b"");
    write(
        &root.join("data").join("script").join("eriv.s"),
        b"SETUP\nEND\n",
    );
    fs::create_dir_all(root.join("levels").join("eriv")).expect("create level");
    write(
        &root.join("flags.dat"),
        b"SFX=0\r\nMUSIC=1\r\nFRONTEND=1\r\n",
    );
    write(&root.join("data").join("intro.bik"), b"BIK-original-marker");
    fs::create_dir_all(root.join("data").join("save").join("save-1")).expect("create save slot");
    write(
        &root
            .join("data")
            .join("save")
            .join("save-1")
            .join("s_main.sav"),
        b"ORIGINAL_SAVE_BYTES",
    );
    root
}

fn snapshot_tree(root: &Path) -> BTreeMap<PathBuf, (u64, Vec<u8>)> {
    fn walk(dir: &Path, base: &Path, out: &mut BTreeMap<PathBuf, (u64, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| entry.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            let relative = path.strip_prefix(base).unwrap().to_path_buf();
            let metadata = fs::metadata(&path).expect("metadata");
            if metadata.is_dir() {
                out.insert(
                    relative,
                    (
                        metadata
                            .modified()
                            .unwrap()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_nanos() as u64,
                        vec![1],
                    ),
                );
                walk(&path, base, out);
            } else {
                out.insert(
                    relative,
                    (
                        metadata
                            .modified()
                            .unwrap()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_nanos() as u64,
                        fs::read(&path).expect("read"),
                    ),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn launcher_binary(temp: &TempDir) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer-launcher"));
    command
        .env("APPDATA", temp.path().join("appdata"))
        .env("OPENSOULBRINGER_LOG_DIR", temp.path().join("logs"))
        .env_remove("OPENSOULBRINGER_CONFIG")
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_ENGINE")
        .env_remove("OPENSOULBRINGER_LOG_DISABLED");
    command
}

fn show(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn required_state(report: &opensoulbringer::config::ValidationReport, name: &str) -> CheckState {
    report
        .required
        .iter()
        .find(|check| check.name == name)
        .unwrap_or_else(|| panic!("missing required check {name}"))
        .state
}

#[test]
fn valid_root_has_per_check_status_and_install_is_never_modified() {
    let temp = TempDir::new("valid");
    let root = make_root(temp.path(), "Soulbringer Root With Spaces");
    let before = snapshot_tree(&root);

    let report = validate_root(&root);
    assert!(report.is_valid(), "{:?}", report.blocking_lines());
    for name in [
        "data\\nwobj.dat",
        "data\\maps.dat",
        "data\\script\\*.s",
        "levels\\",
    ] {
        assert_eq!(required_state(&report, name), CheckState::Ok, "{name}");
    }

    // Headless validate-root returns the full report and exit 0.
    let out = launcher_binary(&temp)
        .arg("--validate-root")
        .arg(&root)
        .output()
        .expect("run validate-root");
    assert_eq!(out.status.code(), Some(0));
    let stdout = show(&out).0;
    let json: serde_json::Value = serde_json::from_str(&stdout).expect("validation JSON");
    assert_eq!(json["blocking"], false);
    assert_eq!(
        json["resolved"]["game_root"],
        root.to_string_lossy().as_ref()
    );
    assert_eq!(json["required"].as_array().unwrap().len(), 4);

    // Headless print-command also leaves the original install untouched.
    let engine = temp.path().join("opensoulbringer.exe");
    let out = launcher_binary(&temp)
        .arg("--print-command")
        .arg("--data-root")
        .arg(&root)
        .arg("--engine")
        .arg(&engine)
        .output()
        .expect("run print-command");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", show(&out).1);
    let json: serde_json::Value = serde_json::from_str(&show(&out).0).expect("print-command JSON");
    let args: Vec<&str> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(args.contains(&"--data-root"));
    assert!(args.contains(&root.to_string_lossy().as_ref()));

    assert_eq!(before, snapshot_tree(&root), "setup modified the install");
    assert!(!root.join("config.toml").exists());
}

#[test]
fn headless_setup_writes_config_to_appdata_and_stores_normalized_root() {
    let temp = TempDir::new("appdata");
    let root = make_root(temp.path(), "Game");
    let data_input = root.join("data");
    let before = snapshot_tree(&root);
    let engine = temp.path().join("opensoulbringer.exe");

    let out = launcher_binary(&temp)
        .arg("--print-command")
        .arg("--data-root")
        .arg(&data_input)
        .arg("--engine")
        .arg(&engine)
        .output()
        .expect("run print-command");
    assert_eq!(out.status.code(), Some(0), "stderr: {}", show(&out).1);

    let expected_config = temp
        .path()
        .join("appdata")
        .join("OpenSoulbringer")
        .join("config.toml");
    assert!(
        expected_config.is_file(),
        "expected config at {}",
        expected_config.display()
    );
    let json: serde_json::Value = serde_json::from_str(&show(&out).0).expect("print-command JSON");
    let args: Vec<String> = json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap().to_owned())
        .collect();
    let config_arg_index = args.iter().position(|arg| arg == "--config").unwrap();
    assert_eq!(
        args[config_arg_index + 1],
        expected_config.to_string_lossy()
    );

    let loaded = Config::load_file(&expected_config).expect("load written config");
    assert!(loaded.exists);
    assert_eq!(loaded.config.schema_version, 1);
    assert_eq!(loaded.config.data.root, root);
    assert_eq!(loaded.config.data.recent.first(), Some(&root));

    assert_eq!(
        before,
        snapshot_tree(&root),
        "headless setup modified the install"
    );
    assert!(!root.join("config.toml").exists());
}

#[test]
fn portable_setup_writes_config_beside_launcher_not_install_or_appdata() {
    let temp = TempDir::new("portable");
    let root = make_root(temp.path(), "Game");
    let before = snapshot_tree(&root);
    let portable_dir = temp.path().join("portable dist");
    let appdata = temp.path().join("appdata");
    let env = ConfigEnv {
        appdata: Some(appdata.clone()),
        config: None,
        game_dir: None,
        engine: Some(temp.path().join("opensoulbringer.exe")),
        exe_dir: Some(portable_dir.clone()),
    };
    let request = ResolveRequest {
        cli: CliOverrides {
            portable: true,
            data_root: Some(root.clone()),
            ..CliOverrides::default()
        },
        env,
    };
    let plan = prepare_launch(&request, None, true).expect("prepare portable launch");
    assert_eq!(plan.resolved.config_path.source, ConfigPathSource::Portable);
    let expected_config = portable_dir.join("config.toml");
    assert_eq!(plan.resolved.config_path.path, expected_config);
    assert!(expected_config.is_file());
    assert_eq!(
        plan.command.program,
        temp.path().join("opensoulbringer.exe")
    );
    assert!(!appdata.join("OpenSoulbringer").join("config.toml").exists());
    assert!(!root.join("config.toml").exists());
    assert_eq!(before, snapshot_tree(&root));

    let loaded = Config::load_file(&expected_config).expect("load portable config");
    assert_eq!(loaded.config.data.root, root);
}

#[test]
fn missing_partial_and_wrong_roots_report_clear_checks_and_messages() {
    let temp = TempDir::new("roots");
    let engine = temp.path().join("opensoulbringer.exe");

    // Missing path.
    let missing = temp.path().join("missing-install");
    let report = validate_root(&missing);
    assert!(!report.is_valid());
    assert!(
        report
            .error
            .as_deref()
            .is_some_and(|error| error.contains("does not exist"))
    );
    let out = launcher_binary(&temp)
        .arg("--validate-root")
        .arg(&missing)
        .output()
        .expect("validate missing");
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_str(&show(&out).0).unwrap();
    assert_eq!(json["blocking"], true);
    assert!(json["error"].as_str().unwrap().contains("does not exist"));

    // Wrong root: an existing directory that is not a game or data folder.
    let wrong = temp.path().join("wrong-root");
    fs::create_dir_all(&wrong).unwrap();
    let before_wrong = snapshot_tree(&wrong);
    let report = validate_root(&wrong);
    assert!(!report.is_valid());
    assert!(
        report
            .error
            .as_deref()
            .is_some_and(|error| error.contains("not a Soulbringer game or data folder"))
    );
    let out = launcher_binary(&temp)
        .arg("--print-command")
        .arg("--data-root")
        .arg(&wrong)
        .arg("--engine")
        .arg(&engine)
        .output()
        .expect("print-command wrong root");
    assert_eq!(out.status.code(), Some(2));
    assert!(
        show(&out)
            .1
            .contains("not a Soulbringer game or data folder"),
        "stderr: {}",
        show(&out).1
    );
    assert_eq!(before_wrong, snapshot_tree(&wrong));

    // Partial root: has data\ and levels\ but missing required files and levels.
    let partial = temp.path().join("partial-root");
    fs::create_dir_all(partial.join("data")).unwrap();
    fs::create_dir_all(partial.join("levels")).unwrap();
    let before_partial = snapshot_tree(&partial);
    let report = validate_root(&partial);
    assert!(!report.is_valid());
    assert_eq!(
        required_state(&report, "data\\nwobj.dat"),
        CheckState::Missing
    );
    assert_eq!(
        required_state(&report, "data\\maps.dat"),
        CheckState::Missing
    );
    assert_eq!(
        required_state(&report, "data\\script\\*.s"),
        CheckState::Missing
    );
    assert_eq!(required_state(&report, "levels\\"), CheckState::Invalid);
    let blocking = report.blocking_lines().join("\n");
    for needle in ["nwobj.dat", "maps.dat", "script\\*.s", "levels\\"] {
        assert!(blocking.contains(needle), "missing {needle} in: {blocking}");
    }

    let out = launcher_binary(&temp)
        .arg("--validate-root")
        .arg(&partial)
        .output()
        .expect("validate partial");
    assert_eq!(out.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_str(&show(&out).0).unwrap();
    assert_eq!(json["blocking"], true);
    let required = json["required"].as_array().unwrap();
    assert_eq!(required.len(), 4);
    for check in required {
        assert_eq!(
            check["state"],
            if check["name"] == "levels\\" {
                "invalid"
            } else {
                "missing"
            }
        );
        assert!(
            check["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
    }

    let out = launcher_binary(&temp)
        .arg("--print-command")
        .arg("--data-root")
        .arg(&partial)
        .arg("--engine")
        .arg(&engine)
        .output()
        .expect("print-command partial");
    assert_eq!(out.status.code(), Some(2));
    let err = show(&out).1;
    for needle in ["nwobj.dat", "maps.dat", "script\\*.s", "levels\\"] {
        assert!(err.contains(needle), "stderr missing {needle}: {err}");
    }
    assert_eq!(before_partial, snapshot_tree(&partial));

    // A blocked setup does not create a config file.
    assert!(
        !temp
            .path()
            .join("appdata")
            .join("OpenSoulbringer")
            .join("config.toml")
            .exists()
    );
}

#[test]
fn prepare_launch_rejects_bad_roots_without_writing_config() {
    let temp = TempDir::new("reject");
    let appdata = temp.path().join("appdata");
    let env = ConfigEnv {
        appdata: Some(appdata),
        config: None,
        game_dir: None,
        engine: None,
        exe_dir: Some(temp.path().join("exe")),
    };
    let partial = temp.path().join("partial");
    fs::create_dir_all(partial.join("data")).unwrap();
    let request = ResolveRequest {
        cli: CliOverrides {
            data_root: Some(partial.clone()),
            ..CliOverrides::default()
        },
        env: env.clone(),
    };
    let err = prepare_launch(&request, None, true).expect_err("partial root rejected");
    assert!(matches!(err, LauncherError::InvalidRoot { .. }));
    assert!(err.to_string().contains("nwobj.dat"));
    assert!(!temp.path().join("appdata").exists());

    let request = ResolveRequest {
        cli: CliOverrides {
            data_root: Some(temp.path().join("missing")),
            ..CliOverrides::default()
        },
        env,
    };
    let err = prepare_launch(&request, None, true).expect_err("missing root rejected");
    assert!(matches!(err, LauncherError::InvalidRoot { .. }));
}
