use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::config::{
    BackendSetting, CliOverrides, Config, ConfigEnv, ConfigError, ConfigPathSource, DisplayMode,
    InventorySort, LanguageSetting, LoadedConfig, OutputSetting, ResolveRequest, SubtitleContrast,
    apply_set, option_registry, parse_set_argument, resolve_config_path, sha256_hex,
    validate_profile_name,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-config-{label}-{}-{nanos}",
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

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, text).expect("write file");
}

fn toml_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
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

fn resolve_with_config(temp: &TempDir, config_path: &Path, cli: CliOverrides) -> ResolveRequest {
    let mut env = env_for(temp);
    if cli.config.is_some() {
        env.config = None;
    }
    let mut cli = cli;
    if cli.config.is_none() && cli.portable == false {
        cli.config = Some(config_path.to_path_buf());
    }
    ResolveRequest { cli, env }
}

#[test]
fn defaults_match_original_behavior() {
    let config = Config::default();
    assert_eq!(config.schema_version, 1);
    assert_eq!(config.profile, "default");
    assert!(config.data.root.as_os_str().is_empty());
    assert!(config.data.recent.is_empty());

    assert_eq!(config.render.backend, BackendSetting::Auto);
    assert_eq!(config.render.output, OutputSetting::Windowed);
    assert_eq!((config.render.width, config.render.height), (640, 480));

    assert_eq!(config.display.mode, DisplayMode::Windowed);
    assert_eq!((config.display.width, config.display.height), (640, 480));
    assert!(!config.display.keep_aspect);
    assert!(!config.display.integer_scale);
    assert!(!config.display.sharp_bilinear);
    assert!(config.display.vsync);
    assert_eq!(config.display.frame_limit, 0);
    assert!(!config.display.window_persist);

    assert_eq!(config.audio.master, 1.0);
    assert_eq!(config.audio.music, 0.75);
    assert_eq!(config.audio.sfx, 1.0);
    assert_eq!(config.audio.voice, 0.75);
    assert!(!config.audio.mute_on_focus_loss);

    assert!(config.save.dir.as_os_str().is_empty());
    assert!(config.save.atomic);
    assert!(config.save.backups);
    assert!(!config.save.quicksave);
    assert_eq!(config.language.current, LanguageSetting::Auto);

    assert!(!config.qol.key_rebinding);
    assert_eq!(config.qol.mouse_sensitivity, 1.0);
    assert!(!config.qol.invert_x);
    assert!(!config.qol.invert_y);
    assert!(!config.qol.pointer_capture);
    assert!(!config.qol.dialogue_log);
    assert!(!config.qol.number_choices);
    assert_eq!(config.qol.subtitle_contrast, SubtitleContrast::Original);
    assert_eq!(config.qol.inventory_sort, InventorySort::Original);
    assert!(!config.qol.inventory_filter);
    assert!(!config.qol.item_tooltips);
    assert_eq!(config.options.blood, opensoulbringer::config::BloodSetting::Normal);
    assert_eq!(
        config.options.effects,
        opensoulbringer::config::EffectsSetting::Normal
    );
    assert!(config.options.tooltips);
    assert_eq!(
        config.options.text_display,
        opensoulbringer::config::TextDisplaySetting::Medium
    );
    assert!(!config.options.always_run);
    assert!(config.profiles.is_empty());

    let effective = config
        .effective_for_profile("default")
        .expect("default valid");
    assert!(effective.parity_ok());
    assert!(effective.parity_affecting().is_empty());

    let render = effective.to_render_config().expect("valid render config");
    assert_eq!(
        render.backend,
        opensoulbringer::renderer::BackendPreference::Auto
    );
    assert_eq!(
        render.output,
        opensoulbringer::renderer::OutputMode::Windowed
    );
    assert_eq!((render.width, render.height), (640, 480));

    let volumes = effective.to_audio_volumes();
    assert_eq!(volumes.music, 0.75);
    assert_eq!(volumes.sfx, 1.0);
    assert_eq!(volumes.voice, 0.75);
    assert_eq!(volumes.master, 1.0);
}

#[test]
fn toml_round_trip_preserves_unknown_keys_and_sections() {
    let text = r#"
schema_version = 1
profile = "default"
future_scalar = "keep-me"

[future_section]
enabled = true
count = 3

[data]
root = "C:\\Games\\Soulbringer"
recent = ["C:\\Games\\Soulbringer"]

[render]
backend = "vulkan"
output = "headless"
width = 800
height = 600
future_render_flag = true

[display]
mode = "borderless"
width = 1280
height = 960
keep_aspect = true
integer_scale = true
sharp_bilinear = true
vsync = false
frame_limit = 60
window_persist = true

[audio]
master = 0.5
music = 0.25
sfx = 0.75
voice = 0.8
mute_on_focus_loss = true

[save]
dir = "D:\\Saves"
atomic = false
backups = false
quicksave = true

[language]
current = "french"

[qol]
key_rebinding = true
mouse_sensitivity = 2.5
invert_x = true
invert_y = true
pointer_capture = true
dialogue_log = true
number_choices = true
subtitle_contrast = "backing"
inventory_sort = "category"
inventory_filter = true
item_tooltips = true
future_qol_hook = 42

[profiles.speed.render]
backend = "d3d12"
piece = "preserved-profile-key"

[profiles.speed.qol]
dialogue_log = true
"#;
    let loaded = Config::parse_toml(text).expect("parse config with unknown keys");
    assert!(loaded.config.qol.invert_x);
    assert!(loaded.config.qol.invert_y);
    assert!(
        loaded
            .config
            .render
            .extra
            .contains_key("future_render_flag")
    );
    assert!(loaded.config.qol.extra.contains_key("future_qol_hook"));
    assert!(loaded.config.extra.contains_key("future_scalar"));
    assert!(loaded.config.extra.contains_key("future_section"));
    let speed = loaded.config.profiles.get("speed").expect("profile parsed");
    assert!(
        speed
            .render
            .as_ref()
            .expect("render override")
            .extra
            .contains_key("piece")
    );
    assert_eq!(
        loaded.config.profiles["speed"]
            .render
            .as_ref()
            .unwrap()
            .backend,
        Some(BackendSetting::D3D12)
    );

    let serialized = loaded.config.to_toml_string().expect("serialize");
    assert!(serialized.contains("future_scalar"));
    assert!(serialized.contains("future_section"));
    assert!(serialized.contains("future_render_flag"));
    assert!(serialized.contains("future_qol_hook"));
    assert!(serialized.contains("invert_x = true"));
    assert!(serialized.contains("piece"));

    let round_trip = Config::parse_toml(&serialized).expect("round trip parse");
    assert_eq!(round_trip.config, loaded.config);
}

#[test]
fn missing_schema_version_is_v1_and_rewrite_keeps_version_backup() {
    let temp = TempDir::new("migrate-missing");
    let path = temp.path().join("config.toml");
    let original = "profile = \"default\"\n[render]\nwidth = 800\n";
    write(&path, original);

    let loaded = Config::load_file(&path).expect("load missing schema");
    assert!(loaded.exists);
    assert!(loaded.missing_schema_version);
    assert!(loaded.needs_rewrite);
    assert_eq!(loaded.config.schema_version, 1);
    assert_eq!(loaded.config.render.width, 800);
    assert!(!loaded.warnings.is_empty());

    let report = loaded.save_migrated(&path).expect("rewrite config");
    let v1_backup = temp.path().join("config.toml.v1.bak");
    assert!(v1_backup.exists(), "migration backup missing");
    assert_eq!(fs::read_to_string(&v1_backup).unwrap(), original);
    let rewritten = fs::read_to_string(&path).unwrap();
    assert!(rewritten.contains("schema_version = 1"));
    assert_eq!(report.backup.is_some(), true);

    let reloaded = Config::load_file(&path).expect("reload rewritten config");
    assert!(!reloaded.missing_schema_version);
    assert!(!reloaded.needs_rewrite);
    assert_eq!(reloaded.config.render.width, 800);
}

#[test]
fn future_and_zero_schema_versions_are_rejected_without_overwrite() {
    let temp = TempDir::new("migrate-future");
    let path = temp.path().join("config.toml");
    let original = "schema_version = 2\nprofile = \"default\"\n";
    write(&path, original);
    let error = Config::load_file(&path).expect_err("future version must fail");
    assert!(matches!(
        error,
        ConfigError::UnsupportedSchemaVersion {
            found: 2,
            supported: 1,
            ..
        }
    ));
    assert!(error.to_string().contains("newer"));
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    let err = Config::parse_toml("schema_version = 0\n").expect_err("v0 rejected");
    assert!(matches!(err, ConfigError::Validation { .. }));
    assert!(err.to_string().contains("schema_version"));

    let err = Config::parse_toml("schema_version = \"one\"\n").expect_err("non-int rejected");
    assert!(matches!(err, ConfigError::Parse { .. }));
}

#[test]
fn config_path_precedence_and_conflict() {
    let temp = TempDir::new("config-path");
    let env = env_for(&temp);
    let cli = temp.path().join("cli.toml");
    let env_cfg = temp.path().join("env.toml");
    let mut with_env = env.clone();
    with_env.config = Some(env_cfg.clone());

    // cli > env > portable > appdata
    let resolved = resolve_config_path(Some(&cli), false, &with_env).unwrap();
    assert_eq!(resolved.source, ConfigPathSource::Cli);
    assert_eq!(resolved.path, cli);

    let resolved = resolve_config_path(None, false, &with_env).unwrap();
    assert_eq!(resolved.source, ConfigPathSource::Env);
    assert_eq!(resolved.path, env_cfg);

    let resolved = resolve_config_path(None, true, &with_env).unwrap();
    assert_eq!(resolved.source, ConfigPathSource::Env);

    let mut portable_env = env.clone();
    portable_env.config = None;
    let resolved = resolve_config_path(None, true, &portable_env).unwrap();
    assert_eq!(resolved.source, ConfigPathSource::Portable);
    assert_eq!(resolved.path, temp.path().join("exe").join("config.toml"));

    let resolved = resolve_config_path(None, false, &portable_env).unwrap();
    assert_eq!(resolved.source, ConfigPathSource::AppData);
    assert_eq!(
        resolved.path,
        temp.path()
            .join("appdata")
            .join("OpenSoulbringer")
            .join("config.toml")
    );

    let err = resolve_config_path(Some(&cli), true, &env).expect_err("conflict");
    assert_eq!(err, ConfigError::ConfigPathConflict);

    let mut no_appdata = env.clone();
    no_appdata.appdata = None;
    let err = resolve_config_path(None, false, &no_appdata).expect_err("missing appdata");
    assert_eq!(err, ConfigError::MissingAppData);
}

#[test]
fn explicit_missing_config_errors_but_default_missing_uses_defaults() {
    let temp = TempDir::new("missing-config");
    let explicit = temp.path().join("does-not-exist.toml");
    let request = ResolveRequest {
        cli: CliOverrides {
            config: Some(explicit.clone()),
            ..Default::default()
        },
        env: env_for(&temp),
    };
    let err = Config::resolve(&request).expect_err("explicit missing must fail");
    assert!(matches!(err, ConfigError::MissingExplicitConfig { .. }));
    assert!(err.to_string().contains("does not exist"));

    let env_cfg = temp.path().join("env-missing.toml");
    let mut env = env_for(&temp);
    env.config = Some(env_cfg);
    let request = ResolveRequest {
        cli: CliOverrides::default(),
        env,
    };
    let err = Config::resolve(&request).expect_err("env explicit missing must fail");
    assert!(matches!(err, ConfigError::MissingExplicitConfig { .. }));

    let request = ResolveRequest {
        cli: CliOverrides::default(),
        env: env_for(&temp),
    };
    let resolved = Config::resolve(&request).expect("default missing uses defaults");
    assert!(!resolved.config_exists);
    assert_eq!(resolved.effective.render.width, 640);
    assert_eq!(resolved.config_path.source, ConfigPathSource::AppData);
}

#[test]
fn precedence_defaults_base_profile_env_cli_and_set() {
    let temp = TempDir::new("precedence");
    let config_path = temp.path().join("config.toml");
    let base_root = temp.path().join("base-root");
    let env_root = temp.path().join("env-root");
    let cli_root = temp.path().join("cli-root");
    write(
        &config_path,
        &format!(
            r#"
schema_version = 1
profile = "default"

[data]
root = "{}"

[render]
backend = "d3d12"
width = 800
height = 600

[qol]
dialogue_log = false
mouse_sensitivity = 1.5

[audio]
music = 0.6

[profiles.speed]
[profiles.speed.render]
width = 1024

[profiles.speed.qol]
dialogue_log = true
"#,
            toml_path(&base_root)
        ),
    );

    // Base path has no CLI override.
    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            sets: vec![
                parse_set_argument("render.height=720").unwrap(),
                parse_set_argument("qol.dialogue_log=false").unwrap(),
            ],
            ..Default::default()
        },
    );
    let resolved = Config::resolve(&request).expect("base resolve");
    assert_eq!(resolved.effective.render.width, 800);
    assert_eq!(resolved.effective.render.height, 720);
    assert_eq!(resolved.effective.render.backend, BackendSetting::D3D12);
    assert_eq!(resolved.effective.qol.mouse_sensitivity, 1.5);
    assert_eq!(resolved.effective.audio.music, 0.6);
    assert_eq!(resolved.effective.data.root, base_root);

    // Profile overrides, env root, CLI root, typed flag beats --set, --set beats profile.
    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            profile: Some("speed".to_owned()),
            data_root: Some(cli_root.clone()),
            width: Some(1280),
            save_dir: Some(temp.path().join("saves")),
            language: Some(LanguageSetting::French),
            sets: vec![
                parse_set_argument("render.width=1600").unwrap(),
                parse_set_argument("qol.dialogue_log=false").unwrap(),
            ],
            ..Default::default()
        },
    );
    let mut env = env_for(&temp);
    env.game_dir = Some(env_root.clone());
    let request = ResolveRequest {
        cli: request.cli,
        env,
    };
    let resolved = Config::resolve(&request).expect("profile resolve");
    assert_eq!(resolved.effective.profile, "speed");
    assert_eq!(
        resolved.effective.render.width, 1280,
        "typed --width beats --set"
    );
    assert_eq!(resolved.effective.render.height, 600, "base inherited");
    assert_eq!(resolved.effective.render.backend, BackendSetting::D3D12);
    assert_eq!(
        resolved.effective.data.root, cli_root,
        "CLI root beats env/profile/base"
    );
    assert!(!resolved.effective.qol.dialogue_log, "--set beats profile");
    assert_eq!(resolved.effective.qol.mouse_sensitivity, 1.5);
    assert_eq!(resolved.effective.save.dir, temp.path().join("saves"));
    assert_eq!(resolved.effective.language.current, LanguageSetting::French);

    // Env root applies when no CLI root is present.
    let mut env = env_for(&temp);
    env.game_dir = Some(env_root.clone());
    let request = ResolveRequest {
        cli: CliOverrides {
            config: Some(config_path.clone()),
            profile: Some("speed".to_owned()),
            ..Default::default()
        },
        env,
    };
    let resolved = Config::resolve(&request).expect("env resolve");
    assert_eq!(resolved.effective.data.root, env_root);
}

#[test]
fn unknown_profile_and_invalid_profile_names_are_errors() {
    let temp = TempDir::new("profiles");
    let config_path = temp.path().join("config.toml");
    write(
        &config_path,
        "schema_version = 1\nprofile = \"default\"\n[profiles.speed]\n[profiles.speed.render]\nwidth = 800\n",
    );
    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            profile: Some("missing".to_owned()),
            ..Default::default()
        },
    );
    let err = Config::resolve(&request).expect_err("unknown profile");
    assert!(matches!(err, ConfigError::UnknownProfile { .. }));
    let text = err.to_string();
    assert!(text.contains("speed"));
    assert!(text.contains("default"));

    for bad in ["", "has space", "a/b", &"x".repeat(33)] {
        assert!(validate_profile_name(bad).is_err(), "bad name {bad:?}");
    }
    for good in ["default", "speed_run", "Run-1", &"x".repeat(32)] {
        assert!(validate_profile_name(good).is_ok(), "good name {good:?}");
    }
}

#[test]
fn profile_partial_override_does_not_reset_other_fields() {
    let config = Config::parse_toml(
        r#"
schema_version = 1
profile = "default"
[render]
width = 800
height = 600
backend = "vulkan"
[audio]
music = 0.4
[profiles.run]
[profiles.run.qol]
dialogue_log = true
"#,
    )
    .expect("parse");
    let effective = config
        .config
        .effective_for_profile("run")
        .expect("resolve run");
    assert_eq!(effective.render.width, 800);
    assert_eq!(effective.render.height, 600);
    assert_eq!(effective.render.backend, BackendSetting::Vulkan);
    assert_eq!(effective.audio.music, 0.4);
    assert!(effective.qol.dialogue_log);
    assert!(!effective.qol.number_choices);
}

#[test]
fn parity_registry_and_guard_derived_from_metadata() {
    let default = Config::default()
        .effective_for_profile("default")
        .expect("default");
    assert!(default.parity_ok());

    let cases = [
        ("render.width", "800", "render.width=800"),
        ("render.height", "600", "render.height=600"),
        ("display.keep_aspect", "true", "display.keep_aspect=true"),
        (
            "display.integer_scale",
            "true",
            "display.integer_scale=true",
        ),
        (
            "display.sharp_bilinear",
            "true",
            "display.sharp_bilinear=true",
        ),
        ("display.vsync", "false", "display.vsync=false"),
        ("display.frame_limit", "60", "display.frame_limit=60"),
        ("qol.key_rebinding", "true", "qol.key_rebinding=true"),
        ("qol.mouse_sensitivity", "2.0", "qol.mouse_sensitivity=2"),
        ("qol.invert_x", "true", "qol.invert_x=true"),
        ("qol.invert_y", "true", "qol.invert_y=true"),
        ("qol.dialogue_log", "true", "qol.dialogue_log=true"),
        ("qol.number_choices", "true", "qol.number_choices=true"),
        (
            "qol.subtitle_contrast",
            "backing",
            "qol.subtitle_contrast=backing",
        ),
        ("qol.inventory_sort", "name", "qol.inventory_sort=name"),
        ("qol.inventory_filter", "true", "qol.inventory_filter=true"),
        ("qol.item_tooltips", "true", "qol.item_tooltips=true"),
        ("options.blood", "gore", "options.blood=gore"),
        ("options.effects", "low", "options.effects=low"),
        ("options.tooltips", "false", "options.tooltips=false"),
        (
            "options.text_display",
            "slow",
            "options.text_display=slow",
        ),
        ("options.always_run", "true", "options.always_run=true"),
        ("language.current", "french", "language.current=french"),
    ];
    for (key, value, expected) in cases {
        let mut effective = default.clone();
        apply_set(&mut effective, key, value).expect("apply set");
        assert!(!effective.parity_ok(), "{key} should block parity");
        assert!(
            effective.parity_affecting().contains(&expected.to_owned()),
            "{key}: {:?}",
            effective.parity_affecting()
        );
        let meta = option_registry()
            .iter()
            .find(|meta| meta.key == key)
            .unwrap_or_else(|| panic!("missing metadata for {key}"));
        assert!(meta.parity_affecting, "{key} metadata");
    }

    // Options that never block frame parity.
    for (key, value) in [
        ("display.mode", "borderless"),
        ("display.window_persist", "true"),
        ("qol.pointer_capture", "true"),
        ("audio.mute_on_focus_loss", "true"),
        ("audio.music", "0.5"),
        ("audio.sfx", "0.8"),
        ("audio.voice", "0.6"),
        ("save.atomic", "false"),
        ("save.backups", "false"),
        ("save.quicksave", "true"),
        ("render.output", "headless"),
        ("render.backend", "vulkan"),
        ("render.backend", "metal"),
    ] {
        let mut effective = default.clone();
        apply_set(&mut effective, key, value).expect("apply non-parity set");
        assert!(effective.parity_ok(), "{key} must not block parity");
    }

    let temp = TempDir::new("parity");
    let config_path = temp.path().join("config.toml");
    write(
        &config_path,
        "schema_version = 1\nprofile = \"default\"\n[qol]\ndialogue_log = true\n",
    );
    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            parity: true,
            ..Default::default()
        },
    );
    let err = Config::resolve(&request).expect_err("parity guard fails");
    assert!(matches!(err, ConfigError::ParityBlocked { .. }));
    assert!(err.to_string().contains("qol.dialogue_log=true"));

    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            parity: true,
            sets: vec![parse_set_argument("qol.dialogue_log=false").unwrap()],
            ..Default::default()
        },
    );
    let resolved = Config::resolve(&request).expect("parity guard passes after override");
    assert!(resolved.parity_ok());
    let snapshot = resolved.snapshot();
    assert!(snapshot.parity_ok());
    assert!(snapshot.parity_affecting.is_empty());
}

#[test]
fn set_overrides_validate_and_typed_cli_conflicts() {
    let mut effective = Config::default().effective_for_profile("default").unwrap();
    apply_set(&mut effective, "display.mode", "fullscreen").unwrap();
    assert_eq!(effective.display.mode, DisplayMode::Fullscreen);
    apply_set(&mut effective, "audio.music", "\"0.5\"").unwrap();
    assert_eq!(effective.audio.music, 0.5);
    apply_set(&mut effective, "qol.subtitle_contrast", "outline").unwrap();
    assert_eq!(effective.qol.subtitle_contrast, SubtitleContrast::Outline);
    apply_set(&mut effective, "qol.invert_x", "true").unwrap();
    assert!(effective.qol.invert_x);
    apply_set(&mut effective, "qol.invert_x", "false").unwrap();
    assert!(!effective.qol.invert_x);
    apply_set(&mut effective, "language.current", "german").unwrap();
    assert_eq!(effective.language.current, LanguageSetting::German);

    let err = apply_set(&mut effective, "render.width", "0").expect_err("zero width");
    assert!(matches!(err, ConfigError::Validation { .. }));
    let err = apply_set(&mut effective, "audio.music", "2").expect_err("loud");
    assert!(matches!(err, ConfigError::InvalidSet { .. }));
    let err = apply_set(&mut effective, "qol.dialogue_log", "maybe").expect_err("bad bool");
    assert!(matches!(err, ConfigError::InvalidSet { .. }));
    let err = apply_set(&mut effective, "qol.invert_x", "maybe").expect_err("bad invert bool");
    assert!(matches!(err, ConfigError::InvalidSet { .. }));
    let err = apply_set(&mut effective, "nope.key", "1").expect_err("unknown key");
    assert!(matches!(err, ConfigError::InvalidSet { .. }));
    let err = apply_set(&mut effective, "data.recent", "x").expect_err("recent array");
    assert!(err.to_string().contains("data.recent"));

    let err = parse_set_argument("missing-equals").expect_err("parse set");
    assert!(err.to_string().contains("key=value"));

    let temp = TempDir::new("cli-conflict");
    let request = ResolveRequest {
        cli: CliOverrides {
            config: Some(temp.path().join("cfg.toml")),
            headless: true,
            windowed: true,
            ..Default::default()
        },
        env: env_for(&temp),
    };
    write(&request.cli.config.clone().unwrap(), "schema_version = 1\n");
    let err = Config::resolve(&request).expect_err("headless+windowed conflict");
    assert!(err.to_string().contains("headless"));
}

#[test]
fn invert_x_parses_overrides_and_cli_set() {
    let temp = TempDir::new("invert-x");
    let config_path = temp.path().join("config.toml");
    write(
        &config_path,
        r#"schema_version = 1
profile = "default"

[qol]
invert_x = true
invert_y = false

[profiles.mirrored.qol]
invert_x = false
"#,
    );
    let request = resolve_with_config(&temp, &config_path, CliOverrides::default());
    let resolved = Config::resolve(&request).expect("base invert_x");
    assert!(resolved.effective.qol.invert_x);
    assert!(!resolved.effective.qol.invert_y);

    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            profile: Some("mirrored".to_owned()),
            ..Default::default()
        },
    );
    let resolved = Config::resolve(&request).expect("profile invert_x override");
    assert!(!resolved.effective.qol.invert_x);

    let request = resolve_with_config(
        &temp,
        &config_path,
        CliOverrides {
            profile: Some("mirrored".to_owned()),
            sets: vec![parse_set_argument("qol.invert_x=true").unwrap()],
            ..Default::default()
        },
    );
    let resolved = Config::resolve(&request).expect("cli --set invert_x");
    assert!(resolved.effective.qol.invert_x);
}

#[test]
fn validation_rejects_bad_values_with_source_and_key() {
    let temp = TempDir::new("validation");
    let path = temp.path().join("bad.toml");
    let cases = [
        ("[render]\nwidth = 0\n", "render.width"),
        ("[render]\nheight = 9000\n", "render.height"),
        ("[display]\nwidth = 0\n", "display.width"),
        ("[display]\nframe_limit = 1001\n", "display.frame_limit"),
        ("[audio]\nmusic = 1.5\n", "audio.music"),
        ("[audio]\nvoice = -0.1\n", "audio.voice"),
        ("[qol]\nmouse_sensitivity = 0.01\n", "qol.mouse_sensitivity"),
    ];
    for (body, key) in cases {
        write(&path, &format!("schema_version = 1\n{body}"));
        let err = Config::load_file(&path).expect_err("invalid config must fail");
        assert!(
            matches!(err, ConfigError::Validation { .. }),
            "{key}: {err:?}"
        );
        let text = err.to_string();
        assert!(text.contains(key), "missing key {key} in {text}");
        assert!(text.contains("bad.toml"), "missing source path in {text}");
    }

    write(
        &path,
        "schema_version = 1\n[render]\nbackend = \"software\"\n",
    );
    let err = Config::load_file(&path).expect_err("bad enum");
    assert!(matches!(err, ConfigError::Parse { .. }));
    assert!(err.to_string().contains("bad.toml"));

    write(
        &path,
        "schema_version = 1\n[profiles.bad]\n[profiles.bad.audio]\nmusic = 5.0\n",
    );
    let err = Config::load_file(&path).expect_err("bad profile value");
    assert!(err.to_string().contains("profile 'bad'"));
    assert!(err.to_string().contains("audio.music"));
}

#[test]
fn save_atomic_writes_keep_previous_valid_backup() {
    let temp = TempDir::new("atomic");
    let path = temp.path().join("nested").join("config.toml");
    let mut first = Config::default();
    first.render.width = 800;
    first
        .save_file(&path, &opensoulbringer::config::SaveOptions::default())
        .expect("first save");
    let first_text = fs::read_to_string(&path).unwrap();
    assert!(first_text.contains("width = 800"));
    assert!(!temp.path().join("nested").join("config.toml.tmp").exists());

    let mut second = Config::default();
    second.render.width = 1024;
    let report = second
        .save_file(&path, &opensoulbringer::config::SaveOptions::default())
        .expect("second save");
    let backup = report.backup.expect("backup path");
    assert_eq!(backup, temp.path().join("nested").join("config.toml.bak"));
    assert_eq!(fs::read_to_string(&backup).unwrap(), first_text);
    assert!(fs::read_to_string(&path).unwrap().contains("width = 1024"));
    let loaded = Config::load_file(&path).expect("reload");
    assert_eq!(loaded.config.render.width, 1024);
}

#[test]
fn commit_effective_changes_targets_base_or_profile() {
    let mut config = Config::parse_toml(
        "schema_version = 1\nprofile = \"default\"\n[render]\nwidth = 800\n[profiles.run]\n[profiles.run.qol]\ndialogue_log = false\n",
    )
    .expect("parse")
    .config;
    let before = config.effective_for_profile("run").unwrap();
    let mut edited = before.clone();
    edited.render.width = 1024;
    edited.qol.dialogue_log = true;
    edited.qol.invert_x = true;
    edited.qol.invert_y = false; // unchanged
    edited.options.blood = opensoulbringer::config::BloodSetting::Off;
    edited.options.always_run = true;
    edited.audio.music = 0.4;
    config
        .commit_effective_changes("run", &before, &edited)
        .expect("commit profile");
    assert_eq!(config.render.width, 800, "base untouched");
    let run = config.profiles.get("run").unwrap();
    assert_eq!(run.render.as_ref().unwrap().width, Some(1024));
    assert_eq!(run.qol.as_ref().unwrap().dialogue_log, Some(true));
    assert_eq!(run.qol.as_ref().unwrap().invert_x, Some(true));
    assert_eq!(run.qol.as_ref().unwrap().invert_y, None);
    assert_eq!(
        run.options.as_ref().unwrap().blood,
        Some(opensoulbringer::config::BloodSetting::Off)
    );
    assert_eq!(run.options.as_ref().unwrap().always_run, Some(true));
    assert_eq!(run.audio.as_ref().unwrap().music, Some(0.4));
    assert_eq!(
        config.effective_for_profile("run").unwrap().render.width,
        1024
    );

    let before_default = config.effective_for_profile("default").unwrap();
    let mut edited_default = before_default.clone();
    edited_default.audio.music = 0.5;
    edited_default.qol.invert_x = true;
    edited_default.options.tooltips = false;
    edited_default.options.text_display = opensoulbringer::config::TextDisplaySetting::Fast;
    config
        .commit_effective_changes("default", &before_default, &edited_default)
        .expect("commit base");
    assert_eq!(config.audio.music, 0.5);
    assert_eq!(config.render.width, 800);
    assert!(config.qol.invert_x);
    assert!(!config.options.tooltips);
    let round_trip = Config::parse_toml(&config.to_toml_string().expect("toml"))
        .expect("reparse")
        .config
        .effective_for_profile("default")
        .expect("effective");
    assert_eq!(round_trip.audio.music, 0.5);
    assert!(!round_trip.options.tooltips);
    assert_eq!(
        round_trip.options.text_display,
        opensoulbringer::config::TextDisplaySetting::Fast
    );
}

#[test]
fn snapshot_json_contains_identity_hash_effective_and_parity() {
    let temp = TempDir::new("snapshot");
    let path = temp.path().join("config.toml");
    write(
        &path,
        "schema_version = 1\nprofile = \"default\"\n[qol]\ndialogue_log = true\n",
    );
    let request = resolve_with_config(&temp, &path, CliOverrides::default());
    let resolved = Config::resolve(&request).expect("resolve");
    let snapshot = resolved.snapshot();
    assert_eq!(snapshot.schema_version, 1);
    assert_eq!(snapshot.profile, "default");
    assert_eq!(snapshot.config_path, path.to_string_lossy());
    let bytes = fs::read(&path).unwrap();
    assert_eq!(snapshot.config_sha256, sha256_hex(&bytes));
    assert_eq!(resolved.config_sha256, sha256_hex(&bytes));
    assert!(snapshot.effective.qol.dialogue_log);
    assert_eq!(
        snapshot.parity_affecting,
        vec!["qol.dialogue_log=true".to_owned()]
    );
    assert!(!snapshot.parity_ok());

    let json = serde_json::to_value(&snapshot).expect("snapshot json");
    assert_eq!(json["profile"], "default");
    assert_eq!(json["config_sha256"], sha256_hex(&bytes));
    assert!(json["effective"]["qol"]["dialogue_log"].as_bool().unwrap());
    assert_eq!(json["parity_affecting"][0], "qol.dialogue_log=true");
    let decoded: opensoulbringer::config::SettingsSnapshot =
        serde_json::from_value(json).expect("snapshot decode");
    assert_eq!(decoded, snapshot);
}

#[test]
fn load_effective_alias_matches_resolve_and_missing_root_message() {
    let temp = TempDir::new("alias");
    let request = ResolveRequest {
        cli: CliOverrides::default(),
        env: env_for(&temp),
    };
    let resolved = Config::load_effective(&request).expect("alias");
    let message = resolved.missing_data_root_message();
    assert!(message.contains("--data-root"));
    assert!(message.contains("SOULBRINGER_GAME_DIR"));
    assert!(message.contains("config.toml"));
    assert_eq!(resolved.effective.profile, "default");
    assert!(matches!(
        LoadedConfig::missing(),
        LoadedConfig { exists: false, .. }
    ));
}
