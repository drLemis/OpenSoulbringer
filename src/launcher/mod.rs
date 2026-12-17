//! Headless launcher core shared by the launcher binary and its optional UI.
//!
//! This module always compiles without GUI dependencies. It owns profile and
//! recent-root management, engine command construction, launch metadata, and
//! spawning the engine without a shell.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

use serde::{Deserialize, Serialize};

use crate::config::{
    Config, ConfigEnv, ConfigError, DEFAULT_PROFILE, EffectiveSettings, LoadedConfig,
    MAX_RECENT_ROOTS, ResolveRequest, ResolvedConfig, SaveOptions, SettingsSnapshot,
    ValidationReport, launch_metadata_path, lexical_absolute, validate_profile_name, validate_root,
    write_atomic_bytes,
};

pub mod args;
#[cfg(feature = "launcher")]
pub mod ui;

/// Launcher-level errors.
#[derive(Debug, Clone, PartialEq)]
pub enum LauncherError {
    /// Shared settings error.
    Config(ConfigError),
    /// File system error outside config save helpers.
    Io {
        /// Path involved.
        path: PathBuf,
        /// OS error text.
        message: String,
    },
    /// No data root is configured.
    NoDataRoot {
        /// Setup hint naming config path and flags.
        message: String,
    },
    /// Candidate root failed required validation.
    InvalidRoot {
        /// Structured report with the blocking checks.
        report: ValidationReport,
    },
    /// Profile already exists.
    ProfileExists {
        /// Existing profile name.
        name: String,
    },
    /// `default` cannot be deleted.
    CannotDeleteDefault,
    /// The engine executable path could not be determined.
    MissingEngine {
        /// Hint text.
        message: String,
    },
    /// Spawning the engine process failed.
    Spawn {
        /// Program path that was attempted.
        program: PathBuf,
        /// OS error text.
        message: String,
    },
}

impl From<ConfigError> for LauncherError {
    fn from(error: ConfigError) -> Self {
        Self::Config(error)
    }
}

impl fmt::Display for LauncherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "{error}"),
            Self::Io { path, message } => {
                write!(f, "launcher I/O error for {}: {message}", path.display())
            }
            Self::NoDataRoot { message } => f.write_str(message),
            Self::InvalidRoot { report } => {
                let lines = report.blocking_lines();
                if lines.is_empty() {
                    write!(f, "invalid data root: {}", report.input.display())
                } else {
                    write!(
                        f,
                        "invalid data root {}: {}",
                        report.input.display(),
                        lines.join("; ")
                    )
                }
            }
            Self::ProfileExists { name } => write!(f, "profile already exists: '{name}'"),
            Self::CannotDeleteDefault => f.write_str("the 'default' profile cannot be deleted"),
            Self::MissingEngine { message } => f.write_str(message),
            Self::Spawn { program, message } => {
                write!(f, "failed to start {}: {message}", program.display())
            }
        }
    }
}

impl std::error::Error for LauncherError {}

/// Engine command with separate program, argument array, and working directory.
///
/// The launcher never builds a shell string. JSON output uses the field names
/// `program`, `args`, and `cwd`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineCommand {
    /// Engine executable path.
    pub program: PathBuf,
    /// Argument array passed without a shell.
    pub args: Vec<String>,
    /// Working directory, set to the normalized game root.
    pub cwd: PathBuf,
}

impl EngineCommand {
    /// Render a quoted command line for diagnostics only (never used to spawn).
    pub fn display_line(&self) -> String {
        let mut parts = vec![quote_display(&self.program.to_string_lossy())];
        for arg in &self.args {
            parts.push(quote_display(arg));
        }
        parts.join(" ")
    }
}

fn quote_display(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_owned();
    }
    if value.chars().any(|ch| ch.is_whitespace() || ch == '"') {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        value.to_owned()
    }
}

/// Build the engine command for an already-validated game root.
///
/// The command always passes `--config`, `--data-root`, and `--profile`
/// explicitly. Per-setting values come from the shared config file.
pub fn build_engine_command(
    program: &Path,
    config_path: &Path,
    game_root: &Path,
    profile: &str,
) -> EngineCommand {
    EngineCommand {
        program: program.to_path_buf(),
        args: vec![
            "--config".to_owned(),
            config_path.to_string_lossy().into_owned(),
            "--data-root".to_owned(),
            game_root.to_string_lossy().into_owned(),
            "--profile".to_owned(),
            profile.to_owned(),
        ],
        cwd: game_root.to_path_buf(),
    }
}

/// Resolve the engine executable path.
///
/// Order: `--engine <PATH>` > `OPENSOULBRINGER_ENGINE` >
/// `<exe_dir>\opensoulbringer.exe`.
pub fn resolve_engine_program(
    cli_engine: Option<&Path>,
    env: &ConfigEnv,
) -> Result<PathBuf, LauncherError> {
    if let Some(path) = cli_engine {
        return Ok(lexical_absolute(path));
    }
    if let Some(path) = env
        .engine
        .as_deref()
        .filter(|path| !path.as_os_str().is_empty())
    {
        return Ok(lexical_absolute(path));
    }
    let exe_dir = env.exe_dir.as_deref().ok_or_else(|| LauncherError::MissingEngine {
        message: "cannot locate the engine executable: pass --engine <PATH> or set OPENSOULBRINGER_ENGINE".to_owned(),
    })?;
    let name = if cfg!(windows) {
        "opensoulbringer.exe"
    } else {
        "opensoulbringer"
    };
    Ok(lexical_absolute(&exe_dir.join(name)))
}

/// Launch metadata written beside the active config before spawning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LaunchMetadata {
    /// Resolved settings snapshot, including parity metadata.
    pub snapshot: SettingsSnapshot,
    /// Exact command that was spawned.
    pub command: EngineCommand,
    /// Normalized game root used as the working directory.
    pub data_root: PathBuf,
    /// Active profile name.
    pub profile: String,
}

/// Fully prepared launch with validation report and command.
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchPlan {
    /// Resolved settings and config identity.
    pub resolved: ResolvedConfig,
    /// Command to execute.
    pub command: EngineCommand,
    /// Validation report for the selected root.
    pub report: ValidationReport,
    /// Launch metadata path beside the active config.
    pub metadata_path: PathBuf,
}

/// Resolve settings, validate the data root, and build the engine command.
///
/// When `write_config_if_missing` is true, a missing default/portable config is
/// created and a config needing schema migration is rewritten with backups.
/// Explicit `--config`/env paths that do not exist always fail in
/// [`Config::resolve`].
pub fn prepare_launch(
    request: &ResolveRequest,
    engine_override: Option<&Path>,
    write_config_if_missing: bool,
) -> Result<LaunchPlan, LauncherError> {
    let mut resolved = Config::resolve(request)?;
    if resolved.effective.data.root.as_os_str().is_empty() {
        return Err(LauncherError::NoDataRoot {
            message: resolved.missing_data_root_message(),
        });
    }
    let report = validate_root(&resolved.effective.data.root);
    if !report.is_valid() {
        return Err(LauncherError::InvalidRoot { report });
    }
    let game_root = report
        .game_root()
        .ok_or_else(|| LauncherError::InvalidRoot {
            report: report.clone(),
        })?
        .to_path_buf();

    if write_config_if_missing {
        if !resolved.config_exists {
            // First-run headless setup: persist the normalized data root and a
            // recent entry, while leaving other CLI overrides out of the file.
            let mut config = resolved.base_config.clone();
            config.data.root = game_root.clone();
            config
                .data
                .recent
                .retain(|entry| !paths_equal_ci(entry, &game_root));
            config.data.recent.insert(0, game_root.clone());
            if config.data.recent.len() > MAX_RECENT_ROOTS {
                config.data.recent.truncate(MAX_RECENT_ROOTS);
            }
            config.save_file(&resolved.config_path.path, &SaveOptions::default())?;
            resolved.base_config = config;
            resolved.config_exists = true;
            resolved.config_sha256 =
                crate::config::sha256_file_or_empty(&resolved.config_path.path);
        } else if resolved.needs_rewrite {
            let migrated_from = resolved
                .found_schema_version
                .filter(|version| *version < crate::config::CURRENT_SCHEMA_VERSION);
            let loaded = LoadedConfig {
                config: resolved.base_config.clone(),
                exists: true,
                found_schema_version: resolved.found_schema_version,
                missing_schema_version: resolved.missing_schema_version,
                migrated_from,
                needs_rewrite: true,
                warnings: resolved.warnings.clone(),
            };
            loaded.save_migrated(&resolved.config_path.path)?;
            resolved.config_sha256 =
                crate::config::sha256_file_or_empty(&resolved.config_path.path);
        }
    }

    let program = resolve_engine_program(engine_override, &request.env)?;
    let command = build_engine_command(
        &program,
        &resolved.config_path.path,
        &game_root,
        &resolved.effective.profile,
    );
    let metadata_path = launch_metadata_path(&resolved.config_path.path);
    Ok(LaunchPlan {
        resolved,
        command,
        report,
        metadata_path,
    })
}

impl LaunchPlan {
    /// Snapshot for this launch (recomputes the config file hash).
    pub fn snapshot(&self) -> SettingsSnapshot {
        self.resolved.snapshot()
    }

    /// Build launch metadata for this plan.
    pub fn metadata(&self) -> LaunchMetadata {
        LaunchMetadata {
            snapshot: self.snapshot(),
            command: self.command.clone(),
            data_root: self.command.cwd.clone(),
            profile: self.resolved.effective.profile.clone(),
        }
    }

    /// Write launch metadata JSON atomically beside the active config.
    pub fn write_metadata(&self) -> Result<PathBuf, LauncherError> {
        write_launch_metadata(&self.metadata_path, &self.metadata())
    }

    /// Write launch metadata and spawn the engine without a shell.
    pub fn spawn(&self) -> Result<Child, LauncherError> {
        self.write_metadata()?;
        spawn_command(&self.command)
    }
}

/// Serialize and write launch metadata atomically.
pub fn write_launch_metadata(
    path: &Path,
    metadata: &LaunchMetadata,
) -> Result<PathBuf, LauncherError> {
    let mut text = serde_json::to_string_pretty(metadata).map_err(|error| LauncherError::Io {
        path: path.to_path_buf(),
        message: format!("cannot serialize launch metadata: {error}"),
    })?;
    text.push('\n');
    write_atomic_bytes(path, text.as_bytes())?;
    Ok(path.to_path_buf())
}

/// Spawn an engine command without invoking a shell.
pub fn spawn_command(command: &EngineCommand) -> Result<Child, LauncherError> {
    Command::new(&command.program)
        .args(&command.args)
        .current_dir(&command.cwd)
        .spawn()
        .map_err(|error| LauncherError::Spawn {
            program: command.program.clone(),
            message: error.to_string(),
        })
}

/// Case-insensitive comparison used for recent roots and profile paths.
pub fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    let a = lexical_absolute(a);
    let b = lexical_absolute(b);
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Validate and normalize a candidate root.
pub fn validate_game_root(input: &Path) -> Result<PathBuf, LauncherError> {
    let report = validate_root(input);
    if !report.is_valid() {
        return Err(LauncherError::InvalidRoot { report });
    }
    let root = report
        .game_root()
        .map(Path::to_path_buf)
        .ok_or_else(|| LauncherError::InvalidRoot { report })?;
    Ok(root)
}

/// Add a validated root to `data.recent`. Deduplicates case-insensitively,
/// inserts at the front, and caps the list at 8 entries.
pub fn add_recent_root(config: &mut Config, root: &Path) -> Result<PathBuf, LauncherError> {
    let game_root = validate_game_root(root)?;
    config
        .data
        .recent
        .retain(|entry| !paths_equal_ci(entry, &game_root));
    config.data.recent.insert(0, game_root.clone());
    if config.data.recent.len() > MAX_RECENT_ROOTS {
        config.data.recent.truncate(MAX_RECENT_ROOTS);
    }
    Ok(game_root)
}

/// Remove a path from `data.recent` case-insensitively.
pub fn remove_recent_root(config: &mut Config, root: &Path) -> bool {
    let before = config.data.recent.len();
    config
        .data
        .recent
        .retain(|entry| !paths_equal_ci(entry, root));
    config.data.recent.len() != before
}

/// Validate one recent root entry without modifying the config.
pub fn validate_recent_root(root: &Path) -> ValidationReport {
    validate_root(root)
}

/// Validate a root, store the normalized game root in base `data.root`, and
/// add it to `data.recent`.
pub fn set_data_root(config: &mut Config, input: &Path) -> Result<PathBuf, LauncherError> {
    let game_root = validate_game_root(input)?;
    config.data.root = game_root.clone();
    add_recent_root(config, &game_root)?;
    Ok(game_root)
}

/// Return available profile names, `default` first.
pub fn profile_names(config: &Config) -> Vec<String> {
    config.available_profiles()
}

/// Create an empty non-default profile.
pub fn create_profile(config: &mut Config, name: &str) -> Result<(), LauncherError> {
    validate_profile_name(name)?;
    if name == DEFAULT_PROFILE || config.profiles.contains_key(name) {
        return Err(LauncherError::ProfileExists {
            name: name.to_owned(),
        });
    }
    config
        .profiles
        .insert(name.to_owned(), crate::config::Profile::default());
    Ok(())
}

/// Duplicate a profile's partial overrides under a new name.
pub fn duplicate_profile(
    config: &mut Config,
    source: &str,
    new_name: &str,
) -> Result<(), LauncherError> {
    validate_profile_name(new_name)?;
    if new_name == DEFAULT_PROFILE || config.profiles.contains_key(new_name) {
        return Err(LauncherError::ProfileExists {
            name: new_name.to_owned(),
        });
    }
    if source != DEFAULT_PROFILE && !config.profiles.contains_key(source) {
        return Err(ConfigError::UnknownProfile {
            profile: source.to_owned(),
            available: config.available_profiles(),
        }
        .into());
    }
    let cloned = config.profiles.get(source).cloned().unwrap_or_default();
    config.profiles.insert(new_name.to_owned(), cloned);
    Ok(())
}

/// Delete a non-default profile. If it was active, switch to `default`.
pub fn delete_profile(config: &mut Config, name: &str) -> Result<(), LauncherError> {
    validate_profile_name(name)?;
    if name == DEFAULT_PROFILE {
        return Err(LauncherError::CannotDeleteDefault);
    }
    if config.profiles.remove(name).is_none() {
        return Err(ConfigError::UnknownProfile {
            profile: name.to_owned(),
            available: config.available_profiles(),
        }
        .into());
    }
    if config.profile == name {
        config.profile = DEFAULT_PROFILE.to_owned();
    }
    Ok(())
}

/// Select an existing profile as the active config profile.
pub fn select_profile(config: &mut Config, name: &str) -> Result<(), LauncherError> {
    validate_profile_name(name)?;
    if name != DEFAULT_PROFILE && !config.profiles.contains_key(name) {
        return Err(ConfigError::UnknownProfile {
            profile: name.to_owned(),
            available: config.available_profiles(),
        }
        .into());
    }
    config.profile = name.to_owned();
    Ok(())
}

/// Reset a config to defaults while preserving `data.recent` unless
/// `clear_recents` is true.
pub fn reset_config(config: &mut Config, clear_recents: bool) {
    let recent = if clear_recents {
        Vec::new()
    } else {
        config.data.recent.clone()
    };
    *config = Config::default();
    config.data.recent = recent;
}

/// True when an effective snapshot uses any parity-affecting non-default value.
pub fn parity_ok(effective: &EffectiveSettings) -> bool {
    effective.parity_ok()
}

/// Read an existing config file unchanged (helper for tests/tools).
pub fn read_config_bytes(path: &Path) -> Result<Vec<u8>, LauncherError> {
    fs::read(path).map_err(|error| LauncherError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })
}
