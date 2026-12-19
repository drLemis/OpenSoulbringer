use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::config::{
    CliOverrides, Config, ConfigEnv, ConfigError, ResolveRequest, launch_metadata_path,
    validate_root,
};
use opensoulbringer::launcher::{
    EngineCommand, LaunchMetadata, LauncherError, add_recent_root, build_engine_command,
    create_profile, delete_profile, duplicate_profile, prepare_launch, profile_names,
    remove_recent_root, reset_config, resolve_engine_program, select_profile, set_data_root,
    spawn_command, validate_recent_root,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-launcher-{label}-{}-{nanos}",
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

fn write(path: &Path, bytes: impl AsRef<[u8]>) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, bytes.as_ref()).expect("write file");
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

fn env_for(temp: &TempDir) -> ConfigEnv {
    ConfigEnv {
        appdata: Some(temp.path().join("appdata")),
        config: None,
        game_dir: None,
        engine: None,
        exe_dir: Some(temp.path().join("exe")),
    }
}

#[test]
fn recent_roots_deduplicate_case_insensitively_and_cap_at_eight() {
    let temp = TempDir::new("recents");
    let mut config = Config::default();
    let root = make_root(temp.path(), "Game");
    let second = make_root(temp.path(), "Second");

    assert!(add_recent_root(&mut config, &root).is_ok());
    add_recent_root(&mut config, &second).unwrap();
    assert_eq!(config.data.recent, vec![second.clone(), root.clone()]);

    // Re-adding the first root moves it to the front without duplicates.
    add_recent_root(&mut config, &root).unwrap();
    assert_eq!(config.data.recent, vec![root.clone(), second.clone()]);

    // Duplicate path resolution. Case-only aliases exist on Windows and
    // macOS. A lexical alias exercises the same deduplication on Linux.
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let alias = PathBuf::from(root.to_string_lossy().to_uppercase());
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let alias = root.join(".");
    add_recent_root(&mut config, &alias).unwrap();
    assert_eq!(config.data.recent.len(), 2);
    assert!(config.data.recent.iter().any(|entry| {
        entry
            .to_string_lossy()
            .eq_ignore_ascii_case(&root.to_string_lossy())
    }));

    // Invalid roots are rejected and not added.
    let invalid = temp.path().join("invalid");
    fs::create_dir_all(&invalid).unwrap();
    let error = add_recent_root(&mut config, &invalid).expect_err("invalid root");
    assert!(matches!(error, LauncherError::InvalidRoot { .. }));
    assert_eq!(config.data.recent.len(), 2);

    // Fill beyond the cap; newest first, capped at 8.
    let mut roots = Vec::new();
    for index in 0..9 {
        let path = make_root(temp.path(), &format!("Root{index}"));
        roots.push(path);
    }
    for root in &roots {
        add_recent_root(&mut config, root).unwrap();
    }
    assert_eq!(config.data.recent.len(), 8);
    assert_eq!(config.data.recent[0], roots[8]);
    assert_eq!(config.data.recent[7], roots[1]);

    assert!(remove_recent_root(&mut config, &roots[8]));
    assert_eq!(config.data.recent.len(), 7);
    assert!(!remove_recent_root(&mut config, &roots[8]));
}

#[test]
fn recent_validation_is_informational() {
    let temp = TempDir::new("recent-validate");
    let root = make_root(temp.path(), "Game");
    let report = validate_recent_root(&root);
    assert!(report.is_valid());
    let missing = temp.path().join("gone");
    let report = validate_recent_root(&missing);
    assert!(!report.is_valid());
}

#[test]
fn profiles_create_duplicate_delete_and_select() {
    let mut config = Config::default();
    assert_eq!(profile_names(&config), vec!["default".to_owned()]);

    create_profile(&mut config, "speedrun").unwrap();
    create_profile(&mut config, "casual").unwrap();
    assert_eq!(
        profile_names(&config),
        vec![
            "default".to_owned(),
            "casual".to_owned(),
            "speedrun".to_owned()
        ]
    );
    assert!(matches!(
        create_profile(&mut config, "speedrun"),
        Err(LauncherError::ProfileExists { .. })
    ));
    assert!(create_profile(&mut config, "default").is_err());
    assert!(create_profile(&mut config, "bad name").is_err());

    // Duplicate copies overrides.
    config.profiles.get_mut("speedrun").unwrap().qol = Some(opensoulbringer::config::QolOverride {
        dialogue_log: Some(true),
        ..Default::default()
    });
    duplicate_profile(&mut config, "speedrun", "speedrun2").unwrap();
    assert_eq!(
        config.profiles["speedrun2"]
            .qol
            .as_ref()
            .unwrap()
            .dialogue_log,
        Some(true)
    );

    select_profile(&mut config, "speedrun").unwrap();
    assert_eq!(config.profile, "speedrun");
    let err = select_profile(&mut config, "nope").expect_err("unknown profile");
    assert!(matches!(
        err,
        LauncherError::Config(ConfigError::UnknownProfile { .. })
    ));
    assert!(err.to_string().contains("default"));
    select_profile(&mut config, "default").unwrap();

    // Deleting the active profile switches to default.
    select_profile(&mut config, "speedrun").unwrap();
    delete_profile(&mut config, "speedrun").unwrap();
    assert_eq!(config.profile, "default");
    assert!(!config.profiles.contains_key("speedrun"));
    assert!(matches!(
        delete_profile(&mut config, "default"),
        Err(LauncherError::CannotDeleteDefault)
    ));
}

#[test]
fn reset_config_preserves_recents_by_default() {
    let temp = TempDir::new("reset");
    let root = make_root(temp.path(), "Game");
    let mut config = Config::default();
    add_recent_root(&mut config, &root).unwrap();
    config.render.width = 1024;
    config.qol.dialogue_log = true;
    config.profile = "custom".to_owned();
    create_profile(&mut config, "custom").unwrap();

    reset_config(&mut config, false);
    assert_eq!(config.render.width, 640);
    assert!(!config.qol.dialogue_log);
    assert_eq!(config.profile, "default");
    assert!(config.profiles.is_empty());
    assert_eq!(config.data.recent, vec![root.clone()]);

    add_recent_root(&mut config, &root).unwrap();
    reset_config(&mut config, true);
    assert!(config.data.recent.is_empty());
}

#[test]
fn set_data_root_normalizes_and_updates_recent() {
    let temp = TempDir::new("set-root");
    let root = make_root(temp.path(), "Game");
    let mut config = Config::default();
    let normalized = set_data_root(&mut config, &root.join("data")).unwrap();
    assert_eq!(normalized, root);
    assert_eq!(config.data.root, root);
    assert_eq!(config.data.recent, vec![root.clone()]);

    let invalid = temp.path().join("missing");
    let err = set_data_root(&mut config, &invalid).expect_err("invalid root");
    assert!(matches!(err, LauncherError::InvalidRoot { .. }));
    assert_eq!(config.data.root, root);
}

#[test]
fn engine_command_has_exact_program_args_and_cwd_without_shell() {
    let program = PathBuf::from(r"C:\Tools\Open Soul\opensoulbringer.exe");
    let config = PathBuf::from(r"C:\Users\Test User\AppData\Roaming\OpenSoulbringer\config.toml");
    let root = PathBuf::from(r"E:\Games\Soul Bringer");
    let command = build_engine_command(&program, &config, &root, "speed run");
    assert_eq!(command.program, program);
    assert_eq!(
        command.args,
        vec![
            "--config".to_owned(),
            config.to_string_lossy().into_owned(),
            "--data-root".to_owned(),
            root.to_string_lossy().into_owned(),
            "--profile".to_owned(),
            "speed run".to_owned(),
        ]
    );
    assert_eq!(command.cwd, root);
    let json = serde_json::to_value(&command).unwrap();
    assert_eq!(json["program"], program.to_string_lossy().as_ref());
    assert_eq!(json["args"][0], "--config");
    assert_eq!(json["cwd"], root.to_string_lossy().as_ref());
    let round_trip: EngineCommand = serde_json::from_value(json).unwrap();
    assert_eq!(round_trip, command);
    assert!(command.display_line().contains("\"speed run\""));
}

#[test]
fn engine_program_resolution_precedence() {
    let temp = TempDir::new("engine-path");
    let env = env_for(&temp);
    let cli = temp.path().join("cli-engine.exe");
    let resolved = resolve_engine_program(Some(&cli), &env).unwrap();
    assert_eq!(resolved, cli);

    let mut with_env = env.clone();
    with_env.engine = Some(temp.path().join("env-engine.exe"));
    let resolved = resolve_engine_program(None, &with_env).unwrap();
    assert_eq!(resolved, temp.path().join("env-engine.exe"));

    let resolved = resolve_engine_program(None, &env).unwrap();
    assert!(resolved.ends_with(if cfg!(windows) {
        "opensoulbringer.exe"
    } else {
        "opensoulbringer"
    }));
    assert_eq!(resolved.parent().unwrap(), temp.path().join("exe"));

    let mut no_exe = env.clone();
    no_exe.exe_dir = None;
    let err = resolve_engine_program(None, &no_exe).expect_err("no exe dir");
    assert!(matches!(err, LauncherError::MissingEngine { .. }));
}

fn request_for(temp: &TempDir, config_path: &Path, profile: Option<&str>) -> ResolveRequest {
    ResolveRequest {
        cli: CliOverrides {
            config: Some(config_path.to_path_buf()),
            profile: profile.map(str::to_owned),
            ..Default::default()
        },
        env: env_for(temp),
    }
}

#[test]
fn prepare_launch_builds_command_and_writes_metadata_snapshot() {
    let temp = TempDir::new("prepare");
    let root = make_root(temp.path(), "Game With Space");
    let config_path = temp.path().join("config.toml");
    write(
        &config_path,
        format!(
            "schema_version = 1\nprofile = \"default\"\n[data]\nroot = \"{}\"\n[qol]\ndialogue_log = true\n",
            toml_path(&root)
        ),
    );
    let request = request_for(&temp, &config_path, None);
    let plan = prepare_launch(&request, None, false).expect("prepare launch");
    assert!(plan.report.is_valid());
    assert_eq!(plan.command.cwd, root);
    assert_eq!(
        plan.command.args,
        vec![
            "--config".to_owned(),
            config_path.to_string_lossy().into_owned(),
            "--data-root".to_owned(),
            root.to_string_lossy().into_owned(),
            "--profile".to_owned(),
            "default".to_owned(),
        ]
    );
    assert_eq!(plan.metadata_path, launch_metadata_path(&config_path));
    assert_eq!(plan.metadata_path, temp.path().join("launch-metadata.json"));
    assert!(
        !plan.metadata_path.exists(),
        "prepare does not write metadata"
    );

    let metadata_path = plan.write_metadata().expect("write metadata");
    assert_eq!(metadata_path, plan.metadata_path);
    let text = fs::read_to_string(&metadata_path).unwrap();
    let metadata: LaunchMetadata = serde_json::from_str(&text).expect("metadata JSON");
    assert_eq!(metadata.command, plan.command);
    assert_eq!(metadata.data_root, root);
    assert_eq!(metadata.profile, "default");
    assert_eq!(metadata.snapshot.profile, "default");
    assert!(metadata.snapshot.effective.qol.dialogue_log);
    assert_eq!(
        metadata.snapshot.parity_affecting,
        vec!["qol.dialogue_log=true".to_owned()]
    );
    assert_eq!(metadata.snapshot.config_path, config_path.to_string_lossy());
    assert_eq!(
        metadata.snapshot.config_sha256,
        opensoulbringer::config::sha256_hex(&fs::read(&config_path).unwrap())
    );
}

#[test]
fn prepare_launch_errors_no_root_and_invalid_root() {
    let temp = TempDir::new("prepare-errors");
    let config_path = temp.path().join("config.toml");
    write(&config_path, "schema_version = 1\n");
    let request = request_for(&temp, &config_path, None);
    let err = prepare_launch(&request, None, false).expect_err("no root");
    assert!(matches!(err, LauncherError::NoDataRoot { .. }));
    let text = err.to_string();
    assert!(text.contains("--data-root"));
    assert!(text.contains("SOULBRINGER_GAME_DIR"));

    let bad_root = temp.path().join("not-a-game");
    fs::create_dir_all(&bad_root).unwrap();
    write(
        &config_path,
        format!(
            "schema_version = 1\n[data]\nroot = \"{}\"\n",
            toml_path(&bad_root)
        ),
    );
    let err = prepare_launch(&request, None, false).expect_err("invalid root");
    assert!(matches!(err, LauncherError::InvalidRoot { .. }));
    assert!(err.to_string().contains("invalid data root"));
}

#[test]
fn prepare_launch_creates_missing_default_config_when_requested() {
    let temp = TempDir::new("prepare-create");
    let root = make_root(temp.path(), "Game");
    let mut env = env_for(&temp);
    env.game_dir = Some(root.clone());
    let request = ResolveRequest {
        cli: CliOverrides::default(),
        env: env.clone(),
    };
    let plan = prepare_launch(&request, None, true).expect("prepare with missing default config");
    let expected_config = temp
        .path()
        .join("appdata")
        .join("OpenSoulbringer")
        .join("config.toml");
    assert_eq!(plan.resolved.config_path.path, expected_config);
    assert!(expected_config.exists(), "launcher created default config");
    let loaded = Config::load_file(&expected_config).expect("reload created config");
    assert!(loaded.exists);
    assert!(loaded.config.schema_version == 1);

    // Explicit missing config still fails even when creation is requested.
    let request = ResolveRequest {
        cli: CliOverrides {
            config: Some(temp.path().join("missing.toml")),
            ..Default::default()
        },
        env,
    };
    let err = prepare_launch(&request, None, true).expect_err("explicit missing stays error");
    assert!(matches!(
        err,
        LauncherError::Config(ConfigError::MissingExplicitConfig { .. })
    ));
}

#[test]
fn spawn_command_reports_spawn_errors_without_a_shell() {
    let temp = TempDir::new("spawn");
    let root = make_root(temp.path(), "Game");
    let missing_program = temp.path().join("missing-engine.exe");
    let command = build_engine_command(
        &missing_program,
        &temp.path().join("config.toml"),
        &root,
        "default",
    );
    let err = spawn_command(&command).expect_err("missing engine fails");
    assert!(matches!(err, LauncherError::Spawn { .. }));
    assert!(err.to_string().contains("failed to start"));
}

#[test]
fn launch_plan_spawn_writes_metadata_before_failing_spawn() {
    let temp = TempDir::new("plan-spawn");
    let root = make_root(temp.path(), "Game");
    let config_path = temp.path().join("config.toml");
    write(
        &config_path,
        format!(
            "schema_version = 1\n[data]\nroot = \"{}\"\n",
            toml_path(&root)
        ),
    );
    let request = request_for(&temp, &config_path, None);
    let missing_engine = temp.path().join("missing-engine.exe");
    let plan = prepare_launch(&request, Some(&missing_engine), false).expect("prepare");
    let err = plan.spawn().expect_err("spawn fails");
    assert!(matches!(err, LauncherError::Spawn { .. }));
    assert!(plan.metadata_path.exists());
    assert!(validate_root(&root).is_valid());
}
