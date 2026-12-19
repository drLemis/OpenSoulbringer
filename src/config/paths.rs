//! Config path resolution, environment inputs, atomic writes, and hashing.

use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use super::error::ConfigError;

/// Directory name under `%APPDATA%` and portable executables.
pub const CONFIG_DIR_NAME: &str = "OpenSoulbringer";
/// Config file name.
pub const CONFIG_FILE_NAME: &str = "config.toml";
/// Launch metadata file name next to the active config.
pub const LAUNCH_METADATA_FILE_NAME: &str = "launch-metadata.json";

/// Process environment or test-supplied environment inputs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigEnv {
    /// `APPDATA` (Roaming AppData on Windows).
    pub appdata: Option<PathBuf>,
    /// `OPENSOULBRINGER_CONFIG` explicit config path.
    pub config: Option<PathBuf>,
    /// `SOULBRINGER_GAME_DIR` game root override.
    pub game_dir: Option<PathBuf>,
    /// `OPENSOULBRINGER_ENGINE` engine executable override for the launcher.
    pub engine: Option<PathBuf>,
    /// Directory that contains the running executable, used by `--portable`.
    pub exe_dir: Option<PathBuf>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Default per-user config root for the current platform.
///
/// Windows uses `APPDATA`. macOS uses `$HOME/Library/Application Support`.
/// Other Unix targets use `XDG_CONFIG_HOME` when it is absolute, otherwise
/// `$HOME/.config`. `APPDATA` still overrides the platform default on every
/// platform so tests and portable wrappers can isolate the config location.
pub fn default_config_root() -> Option<PathBuf> {
    if let Some(appdata) = env_path("APPDATA") {
        return Some(appdata);
    }
    #[cfg(target_os = "macos")]
    {
        env_path("HOME").map(|home| home.join("Library").join("Application Support"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_path("XDG_CONFIG_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| env_path("HOME").map(|home| home.join(".config")))
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
    #[cfg(windows)]
    {
        None
    }
}

/// Default per-user state/log root for the current platform.
///
/// Windows uses `LOCALAPPDATA`. macOS uses `$HOME/Library/Logs`. Other Unix
/// targets use `XDG_STATE_HOME` when it is absolute, otherwise
/// `$HOME/.local/state`.
pub fn default_log_root() -> Option<PathBuf> {
    if let Some(local_appdata) = env_path("LOCALAPPDATA") {
        return Some(local_appdata);
    }
    #[cfg(target_os = "macos")]
    {
        env_path("HOME").map(|home| home.join("Library").join("Logs"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_path("XDG_STATE_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| env_path("HOME").map(|home| home.join(".local").join("state")))
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
    #[cfg(windows)]
    {
        None
    }
}

impl ConfigEnv {
    /// Capture environment variables from the current process.
    pub fn from_process() -> Self {
        let exe_dir = env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(Path::to_path_buf));
        Self {
            appdata: default_config_root(),
            config: env_path("OPENSOULBRINGER_CONFIG"),
            game_dir: env_path("SOULBRINGER_GAME_DIR"),
            engine: env_path("OPENSOULBRINGER_ENGINE"),
            exe_dir,
        }
    }
}

/// How the active config path was selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigPathSource {
    /// `--config <PATH>`.
    Cli,
    /// `OPENSOULBRINGER_CONFIG`.
    Env,
    /// `--portable` selects `<exe_dir>\config.toml`.
    Portable,
    /// `%APPDATA%\OpenSoulbringer\config.toml`.
    AppData,
}

impl ConfigPathSource {
    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cli => "cli",
            Self::Env => "env",
            Self::Portable => "portable",
            Self::AppData => "appdata",
        }
    }

    /// Explicit paths must exist; default and portable paths may be absent on
    /// first run.
    pub const fn is_explicit(self) -> bool {
        matches!(self, Self::Cli | Self::Env)
    }
}

/// Resolved config file path and how it was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedConfigPath {
    /// Absolute lexical path.
    pub path: PathBuf,
    /// Selection source.
    pub source: ConfigPathSource,
}

/// Resolve the active config path.
///
/// Selection order: `--config` > `OPENSOULBRINGER_CONFIG` > `--portable` >
/// `%APPDATA%\OpenSoulbringer\config.toml`. `--config` and `--portable`
/// together are an error.
pub fn resolve_config_path(
    cli_config: Option<&Path>,
    portable: bool,
    env: &ConfigEnv,
) -> Result<ResolvedConfigPath, ConfigError> {
    if cli_config.is_some() && portable {
        return Err(ConfigError::ConfigPathConflict);
    }
    if let Some(path) = cli_config {
        return Ok(ResolvedConfigPath {
            path: lexical_absolute(path),
            source: ConfigPathSource::Cli,
        });
    }
    if let Some(path) = env
        .config
        .as_deref()
        .filter(|path| !path.as_os_str().is_empty())
    {
        return Ok(ResolvedConfigPath {
            path: lexical_absolute(path),
            source: ConfigPathSource::Env,
        });
    }
    if portable {
        let exe_dir = env.exe_dir.as_deref().ok_or(ConfigError::MissingExeDir)?;
        return Ok(ResolvedConfigPath {
            path: lexical_absolute(&exe_dir.join(CONFIG_FILE_NAME)),
            source: ConfigPathSource::Portable,
        });
    }
    let appdata = env
        .appdata
        .as_deref()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or(ConfigError::MissingAppData)?;
    Ok(ResolvedConfigPath {
        path: lexical_absolute(&appdata.join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME)),
        source: ConfigPathSource::AppData,
    })
}

/// Return the launch metadata path beside the active config file.
pub fn launch_metadata_path(config_path: &Path) -> PathBuf {
    match config_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        Some(parent) => parent.join(LAUNCH_METADATA_FILE_NAME),
        None => PathBuf::from(LAUNCH_METADATA_FILE_NAME),
    }
}

/// Convert a path to an absolute lexical path without requiring it to exist.
///
/// Current-directory components and `..` components are folded lexically.
pub fn lexical_absolute(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    };
    clean_components(&absolute)
}

fn clean_components(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Never pop above the root/prefix; keep leading `..` on a
                // relative path when there is nothing to pop.
                if !out.pop() && !out.has_root() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() && path.is_absolute() {
        path.to_path_buf()
    } else {
        out
    }
}

/// Write bytes atomically: write `<path>.tmp` in the same directory, sync it,
/// then rename over `path`.
pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).map_err(|error| ConfigError::io(parent, error.to_string()))?;
    }
    let tmp = sibling_with_suffix(path, ".tmp");
    if tmp.exists() {
        let _ = fs::remove_file(&tmp);
    }
    {
        let mut file =
            File::create(&tmp).map_err(|error| ConfigError::io(&tmp, error.to_string()))?;
        file.write_all(bytes)
            .map_err(|error| ConfigError::io(&tmp, error.to_string()))?;
        file.flush()
            .map_err(|error| ConfigError::io(&tmp, error.to_string()))?;
        file.sync_all()
            .map_err(|error| ConfigError::io(&tmp, error.to_string()))?;
    }
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(ConfigError::io(path, error.to_string()));
    }
    Ok(())
}

fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

/// Lowercase hexadecimal SHA-256 of bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// SHA-256 of a file's bytes, or the SHA-256 of empty bytes when the file is
/// absent or unreadable.
pub fn sha256_file_or_empty(path: &Path) -> String {
    match fs::read(path) {
        Ok(bytes) => sha256_hex(&bytes),
        Err(_) => sha256_hex(&[]),
    }
}
