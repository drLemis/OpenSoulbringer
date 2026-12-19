//! Error types for the shared settings layer.

use std::fmt;
use std::path::PathBuf;

/// Error returned while locating, parsing, validating, resolving, or saving
/// OpenSoulbringer settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// File system read or write failure.
    Io {
        /// Path involved in the operation.
        path: PathBuf,
        /// OS error text.
        message: String,
    },
    /// The TOML document could not be parsed or deserialized.
    Parse {
        /// Source path when the text came from a file.
        path: Option<PathBuf>,
        /// Parser or serde message (includes line/column when available).
        message: String,
    },
    /// A setting value or profile name failed validation.
    Validation {
        /// Source of the invalid value (`config`, `profile 'x'`, `cli --width`, ...).
        source: String,
        /// Dotted setting key (or `profile`).
        key: String,
        /// What was expected.
        message: String,
    },
    /// `schema_version` is newer than this build understands.
    UnsupportedSchemaVersion {
        /// Source path when the text came from a file.
        path: Option<PathBuf>,
        /// Version found in the document.
        found: i64,
        /// Version supported by this build.
        supported: u32,
    },
    /// The selected profile has no table and is not `default`.
    UnknownProfile {
        /// Requested profile name.
        profile: String,
        /// Available profile names, including `default`.
        available: Vec<String>,
    },
    /// A profile name violates the 1-32 character name rule.
    InvalidProfileName {
        /// Rejected name.
        name: String,
        /// Reason text.
        message: String,
    },
    /// `--set key=value` was malformed or named an unknown setting.
    InvalidSet {
        /// Dotted key passed to `--set`.
        key: String,
        /// Raw value passed to `--set`.
        value: String,
        /// Reason text.
        message: String,
    },
    /// Both `--config` and `--portable` were passed.
    ConfigPathConflict,
    /// Neither `--config`, `OPENSOULBRINGER_CONFIG`, `--portable`, nor
    /// `APPDATA` produced a config path.
    MissingAppData,
    /// An explicit `--config` or `OPENSOULBRINGER_CONFIG` path does not exist.
    MissingExplicitConfig {
        /// Missing path.
        path: PathBuf,
    },
    /// `--portable` was requested but the executable directory is unknown.
    MissingExeDir,
    /// A parity guard failed because parity-affecting options are non-default.
    ParityBlocked {
        /// Active non-default parity-affecting entries (`key=value`).
        active: Vec<String>,
    },
}

impl ConfigError {
    /// Convenience constructor for an I/O error.
    pub fn io(path: impl Into<PathBuf>, message: impl Into<String>) -> Self {
        Self::Io {
            path: path.into(),
            message: message.into(),
        }
    }

    /// Convenience constructor for a validation error.
    pub fn validation(
        source: impl Into<String>,
        key: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::Validation {
            source: source.into(),
            key: key.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => {
                write!(f, "config I/O error for {}: {message}", path.display())
            }
            Self::Parse { path, message } => match path {
                Some(path) => write!(
                    f,
                    "invalid config TOML in {}: {message}",
                    path.display()
                ),
                None => write!(f, "invalid config TOML: {message}"),
            },
            Self::Validation {
                source,
                key,
                message,
            } => write!(f, "{source}, key {key}: {message}"),
            Self::UnsupportedSchemaVersion {
                path,
                found,
                supported,
            } => {
                let location = path
                    .as_ref()
                    .map(|path| format!(" in {}", path.display()))
                    .unwrap_or_default();
                write!(
                    f,
                    "config{location} was written by a newer OpenSoulbringer (schema_version {found}, supported {supported})"
                )
            }
            Self::UnknownProfile {
                profile,
                available,
            } => write!(
                f,
                "unknown profile '{profile}' (available: {})",
                available.join(", ")
            ),
            Self::InvalidProfileName { name, message } => {
                write!(f, "invalid profile name '{name}': {message}")
            }
            Self::InvalidSet { key, value, message } => {
                write!(f, "invalid --set {key}={value}: {message}")
            }
            Self::ConfigPathConflict => {
                f.write_str("--config and --portable are mutually exclusive")
            }
            Self::MissingAppData => f.write_str(
                "cannot locate the config directory: set APPDATA, XDG_CONFIG_HOME, or HOME; or pass --config <PATH> or --portable",
            ),
            Self::MissingExplicitConfig { path } => {
                write!(f, "config file does not exist: {}", path.display())
            }
            Self::MissingExeDir => {
                f.write_str("cannot locate the executable directory for --portable")
            }
            Self::ParityBlocked { active } => write!(
                f,
                "--parity rejected non-default parity-affecting options: {}",
                active.join(", ")
            ),
        }
    }
}

impl std::error::Error for ConfigError {}
