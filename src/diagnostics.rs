//! Local, size-limited crash and error diagnostics.
//!
//! Logs live under `%LOCALAPPDATA%\OpenSoulbringer\logs` by default. The
//! `OPENSOULBRINGER_LOG_DIR` environment variable overrides that directory.
//! Setting `OPENSOULBRINGER_LOG_DISABLED=1` or `true` disables log writes.
//!
//! Each log entry records the package version, component, error or panic
//! summary, an optional backtrace/cause summary, and config/data/save paths.
//! Log files never include original game asset bytes, save contents, or
//! capture contents. Writes are capped by size and rotate a fixed number of
//! files. Logging failures are never fatal: writes fall back to a temp
//! directory, and a failed write returns without a panic.

use std::backtrace::Backtrace;
use std::env;
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Environment variable that selects a custom log directory.
pub const LOG_DIR_ENV: &str = "OPENSOULBRINGER_LOG_DIR";
/// Environment variable that disables log writes when set to `1` or `true`.
pub const LOG_DISABLED_ENV: &str = "OPENSOULBRINGER_LOG_DISABLED";
/// Active diagnostic log file name.
pub const LOG_FILE_NAME: &str = "opensoulbringer-diagnostics.log";
/// Default maximum size of one log file in bytes.
pub const DEFAULT_LOG_MAX_BYTES: u64 = 64 * 1024;
/// Default number of rotated log files kept beside the active file.
pub const DEFAULT_LOG_MAX_ROTATED: usize = 3;
/// Maximum characters kept from one error message.
pub const MAX_MESSAGE_CHARS: usize = 2048;
/// Maximum characters kept from one backtrace or cause summary.
pub const MAX_BACKTRACE_CHARS: usize = 8192;

const DATA_POLICY_LINE: &str =
    "data_policy: original game asset bytes, save contents, and capture contents are never logged";

/// Kind of diagnostic entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// A Rust panic caught by the panic hook.
    Panic,
    /// A top-level process error.
    Error,
}

impl LogKind {
    /// Stable lowercase label used in log files.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Error => "error",
        }
    }
}

/// Size and rotation limits for diagnostic logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogLimits {
    /// Maximum active file size in bytes.
    pub max_bytes: u64,
    /// Number of rotated files to keep.
    pub max_rotated: usize,
}

impl Default for LogLimits {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_LOG_MAX_BYTES,
            max_rotated: DEFAULT_LOG_MAX_ROTATED,
        }
    }
}

/// Paths and component identity included in log entries and recovery text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagnosticContext {
    /// Binary or subsystem that reported the error.
    pub component: String,
    /// Active or candidate config file path.
    pub config_path: Option<PathBuf>,
    /// Game data root path.
    pub data_root: Option<PathBuf>,
    /// Save directory override path when known.
    pub save_dir: Option<PathBuf>,
}

impl DiagnosticContext {
    /// Make a context for one component with no paths.
    pub fn new(component: impl Into<String>) -> Self {
        Self {
            component: component.into(),
            ..Self::default()
        }
    }

    /// Build a context from process arguments and environment variables.
    ///
    /// Only flag values and path variables are read. This function does not
    /// open the config file, game root, save files, or any asset file.
    pub fn from_args(component: &str, args: &[String]) -> Self {
        let flag_value = |name: &str| -> Option<String> {
            let prefix = format!("{name}=");
            let mut index = 0usize;
            while index < args.len() {
                let arg = &args[index];
                if arg == name {
                    return args.get(index + 1).cloned();
                }
                if let Some(value) = arg.strip_prefix(&prefix) {
                    return Some(value.to_owned());
                }
                index += 1;
            }
            None
        };

        let portable = args
            .iter()
            .any(|arg| arg == "--portable" || arg.starts_with("--portable="));
        let config_arg = flag_value("--config").filter(|value| !value.is_empty());
        let config_env = env::var_os("OPENSOULBRINGER_CONFIG")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let config_path = if let Some(value) = config_arg {
            Some(PathBuf::from(value))
        } else if let Some(path) = config_env {
            Some(path)
        } else if portable {
            env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(|dir| dir.join("config.toml")))
        } else {
            env::var_os("APPDATA")
                .filter(|value| !value.is_empty())
                .map(|path| {
                    PathBuf::from(path)
                        .join("OpenSoulbringer")
                        .join("config.toml")
                })
        };

        let mut set_data_root_value: Option<PathBuf> = None;
        let mut set_save_dir_value: Option<PathBuf> = None;
        let mut index = 0usize;
        while index < args.len() {
            let value = if args[index] == "--set" {
                let value = args.get(index + 1).cloned();
                index += 1;
                value
            } else {
                args[index].strip_prefix("--set=").map(str::to_owned)
            };
            if let Some(value) = value {
                if let Some(root) = set_data_root(&value) {
                    set_data_root_value = Some(root);
                }
                if let Some(dir) = set_save_dir(&value) {
                    set_save_dir_value = Some(dir);
                }
            }
            index += 1;
        }

        let data_root_arg = flag_value("--data-root").filter(|value| !value.is_empty());
        let data_root = if let Some(value) = data_root_arg {
            Some(PathBuf::from(value))
        } else if set_data_root_value.is_some() {
            set_data_root_value
        } else {
            env::var_os("SOULBRINGER_GAME_DIR")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };

        let save_dir_arg = flag_value("--save-dir").filter(|value| !value.is_empty());
        let save_dir = if let Some(value) = save_dir_arg {
            Some(PathBuf::from(value))
        } else {
            set_save_dir_value
        };

        Self {
            component: component.to_owned(),
            config_path,
            data_root,
            save_dir,
        }
    }
}

fn set_data_root(value: &str) -> Option<PathBuf> {
    value
        .trim()
        .strip_prefix("data.root=")
        .map(|root| PathBuf::from(unquote_set_value(root)))
}

fn set_save_dir(value: &str) -> Option<PathBuf> {
    value
        .trim()
        .strip_prefix("save.dir=")
        .map(|dir| PathBuf::from(unquote_set_value(dir)))
}

fn unquote_set_value(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        if (bytes[0] == b'"' && bytes[trimmed.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[trimmed.len() - 1] == b'\'')
        {
            return &trimmed[1..trimmed.len() - 1];
        }
    }
    trimmed
}

/// One diagnostic entry ready to serialize to a log file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticEntry {
    /// Entry kind.
    pub kind: LogKind,
    /// Short error or panic summary.
    pub message: String,
    /// Optional backtrace or cause summary.
    pub backtrace: Option<String>,
    /// Component and path context.
    pub context: DiagnosticContext,
    /// Unix timestamp in seconds.
    pub timestamp_unix_seconds: u64,
    /// Process identifier.
    pub pid: u32,
}

impl DiagnosticEntry {
    /// Create an entry with the current time and process id.
    pub fn new(kind: LogKind, message: impl Into<String>, context: DiagnosticContext) -> Self {
        let timestamp_unix_seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        Self {
            kind,
            message: message.into(),
            backtrace: None,
            context,
            timestamp_unix_seconds,
            pid: std::process::id(),
        }
    }

    /// Attach a backtrace or cause summary.
    pub fn with_backtrace(mut self, backtrace: impl Into<String>) -> Self {
        self.backtrace = Some(backtrace.into());
        self
    }
}

/// True when a disabled environment value is set to an enabled-looking bool.
pub fn disabled_value(value: Option<&OsStr>) -> bool {
    let Some(value) = value.and_then(OsStr::to_str) else {
        return false;
    };
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

/// Return true when diagnostic log writes are disabled by the environment.
pub fn logging_disabled() -> bool {
    disabled_value(env::var_os(LOG_DISABLED_ENV).as_deref())
}

/// Select the primary log directory from explicit inputs.
///
/// Order: override directory > `%LOCALAPPDATA%\OpenSoulbringer\logs` > temp
/// fallback. A disabled value returns `None`.
pub fn select_log_buffer(
    override_dir: Option<&Path>,
    local_appdata: Option<&Path>,
    fallback: &Path,
    disabled: bool,
) -> Option<PathBuf> {
    if disabled {
        return None;
    }
    if let Some(dir) = override_dir.filter(|dir| !dir.as_os_str().is_empty()) {
        return Some(dir.to_path_buf());
    }
    if let Some(appdata) = local_appdata.filter(|dir| !dir.as_os_str().is_empty()) {
        return Some(appdata.join("OpenSoulbringer").join("logs"));
    }
    Some(fallback.to_path_buf())
}

/// Resolve the primary diagnostic log directory for this process.
pub fn log_directory() -> PathBuf {
    let override_dir = env::var_os(LOG_DIR_ENV).map(PathBuf::from);
    let appdata = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let fallback = temp_log_directory();
    select_log_buffer(
        override_dir.as_deref(),
        appdata.as_deref(),
        &fallback,
        false,
    )
    .unwrap_or(fallback)
}

/// Fallback log directory under the OS temp directory.
pub fn temp_log_directory() -> PathBuf {
    env::temp_dir().join("OpenSoulbringer").join("logs")
}

/// Remove control characters, NUL bytes, and excess length from a summary.
pub fn sanitize_message(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut truncated = false;
    for ch in input.chars() {
        let mapped = match ch {
            '\0' => continue,
            '\r' | '\n' => ' ',
            value if value.is_control() => '?',
            value => value,
        };
        if count >= max_chars {
            truncated = true;
            break;
        }
        out.push(mapped);
        count += 1;
    }
    if truncated {
        out.push_str("...[truncated]");
    }
    out.trim().to_owned()
}

/// Sanitize a multi-line backtrace or cause summary.
pub fn sanitize_backtrace(input: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut truncated = false;
    for ch in input.chars() {
        let mapped = match ch {
            '\0' => continue,
            '\r' => '\n',
            value if value.is_control() && value != '\n' && value != '\t' => '?',
            value => value,
        };
        if count >= max_chars {
            truncated = true;
            break;
        }
        out.push(mapped);
        count += 1;
    }
    if truncated {
        out.push_str("\n...[truncated]");
    }
    out.trim().to_owned()
}

fn path_line(line: &str, path: Option<&Path>) -> String {
    match path {
        Some(path) => format!("{line}: {}", path.display()),
        None => format!("{line}: (not set)"),
    }
}

/// Format one diagnostic entry as text.
pub fn format_entry(entry: &DiagnosticEntry) -> String {
    let component = if entry.context.component.trim().is_empty() {
        "unknown"
    } else {
        entry.context.component.trim()
    };
    let message = sanitize_message(&entry.message, MAX_MESSAGE_CHARS);
    let message = if message.is_empty() {
        "(empty message)"
    } else {
        message.as_str()
    };
    let mut text = String::new();
    text.push_str("=== OpenSoulbringer diagnostic report ===\n");
    text.push_str(&format!("version: {}\n", crate::VERSION));
    text.push_str(&format!("component: {component}\n"));
    text.push_str(&format!("kind: {}\n", entry.kind.as_str()));
    text.push_str(&format!(
        "time_unix_seconds: {}\n",
        entry.timestamp_unix_seconds
    ));
    text.push_str(&format!("pid: {}\n", entry.pid));
    text.push_str(&format!(
        "os: {} ({})\n",
        env::consts::OS,
        env::consts::ARCH
    ));
    text.push_str(&format!("panic/error: {message}\n"));
    text.push_str(&path_line(
        "config_path",
        entry.context.config_path.as_deref(),
    ));
    text.push('\n');
    text.push_str(&path_line("data_root", entry.context.data_root.as_deref()));
    text.push('\n');
    text.push_str(&path_line("save_dir", entry.context.save_dir.as_deref()));
    text.push('\n');
    match entry.backtrace.as_deref() {
        Some(backtrace) => {
            let backtrace = sanitize_backtrace(backtrace, MAX_BACKTRACE_CHARS);
            if backtrace.is_empty() {
                text.push_str("backtrace/cause: (empty)\n");
            } else {
                text.push_str("backtrace/cause:\n");
                text.push_str(&backtrace);
                text.push('\n');
            }
        }
        None => text.push_str("backtrace/cause: (not available)\n"),
    }
    text.push_str(DATA_POLICY_LINE);
    text.push_str("\n=== end diagnostic report ===\n");
    text
}

fn truncate_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn rotated_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("{LOG_FILE_NAME}.{index}"))
}

fn rotate_logs(dir: &Path, max_rotated: usize) -> std::io::Result<()> {
    let active = dir.join(LOG_FILE_NAME);
    if max_rotated == 0 {
        if active.exists() {
            fs::remove_file(&active)?;
        }
        return Ok(());
    }
    let oldest = rotated_path(dir, max_rotated);
    if oldest.exists() {
        fs::remove_file(&oldest)?;
    }
    for index in (2..=max_rotated).rev() {
        let source = rotated_path(dir, index - 1);
        let target = rotated_path(dir, index);
        if source.exists() {
            if target.exists() {
                let _ = fs::remove_file(&target);
            }
            fs::rename(&source, &target)?;
        }
    }
    if active.exists() {
        let first = rotated_path(dir, 1);
        if first.exists() {
            let _ = fs::remove_file(&first);
        }
        fs::rename(&active, &first)?;
    }
    Ok(())
}

/// Write one diagnostic entry to a specific directory with explicit limits.
///
/// The active file never exceeds `limits.max_bytes`. When an append would
/// exceed the limit, existing files rotate up to `limits.max_rotated` files.
pub fn write_diagnostic(
    dir: &Path,
    limits: LogLimits,
    entry: &DiagnosticEntry,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(LOG_FILE_NAME);
    let max_bytes = usize::try_from(limits.max_bytes.max(1)).unwrap_or(usize::MAX);
    let rendered = format_entry(entry);
    let content = truncate_utf8(&rendered, max_bytes);

    let existing_len = match fs::metadata(&path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    if existing_len > 0 && existing_len.saturating_add(content.len() as u64) > limits.max_bytes {
        rotate_logs(dir, limits.max_rotated)?;
    }

    let mut options = OpenOptions::new();
    options.create(true).append(true);
    let mut file = options.open(&path)?;
    file.write_all(content.as_bytes())?;
    file.flush()?;
    Ok(path)
}

/// Write one entry with fallback behavior, never panicking.
///
/// `primary` is `None` when logging is disabled. If the primary write fails,
/// the function tries `fallback`. A failed write returns `None`.
pub fn write_log_to(
    primary: Option<&Path>,
    fallback: &Path,
    limits: LogLimits,
    entry: &DiagnosticEntry,
) -> Option<PathBuf> {
    let primary = primary?;
    match write_diagnostic(primary, limits, entry) {
        Ok(path) => Some(path),
        Err(_) => write_diagnostic(fallback, limits, entry).ok(),
    }
}

/// Write one entry to the process log directory with environment overrides.
pub fn write_log(entry: &DiagnosticEntry) -> Option<PathBuf> {
    if logging_disabled() {
        return None;
    }
    let override_dir = env::var_os(LOG_DIR_ENV).map(PathBuf::from);
    let appdata = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let fallback = temp_log_directory();
    let primary = select_log_buffer(
        override_dir.as_deref(),
        appdata.as_deref(),
        &fallback,
        false,
    )?;
    write_log_to(Some(&primary), &fallback, LogLimits::default(), entry)
}

/// Format a user-facing recovery message for stderr.
pub fn format_recovery_message(
    context: &DiagnosticContext,
    log_path: Option<&Path>,
    kind: &str,
) -> String {
    let component = if context.component.trim().is_empty() {
        "OpenSoulbringer"
    } else {
        context.component.trim()
    };
    let mut text = String::new();
    text.push_str(&format!(
        "OpenSoulbringer {component} reported a {kind}. Your saves were not deleted or modified.\n"
    ));
    text.push_str(
        "Recovery: restart OpenSoulbringer. Use the save backups (`.bak` files beside your save slots under the save directory) if a save is incomplete.\n",
    );
    if let Some(save_dir) = &context.save_dir {
        text.push_str(&format!("Save directory: {}\n", save_dir.display()));
    } else if let Some(data_root) = &context.data_root {
        text.push_str(&format!(
            "Default save directory: {}\n",
            data_root.join("data").join("save").display()
        ));
    }
    match log_path {
        Some(path) => text.push_str(&format!("Diagnostic log: {}\n", path.display())),
        None => text.push_str("Diagnostic log: not written (logging disabled or unavailable)\n"),
    }
    text.push_str(
        "The log contains only a summary and paths, with no original game asset bytes, save contents, or capture contents.",
    );
    text
}

/// Print a recovery message to stderr.
pub fn print_recovery_message(context: &DiagnosticContext, log_path: Option<&Path>, kind: &str) {
    eprintln!("{}", format_recovery_message(context, log_path, kind));
}

/// Log a top-level error exit and print a clear recovery message.
pub fn report_process_failure(context: &DiagnosticContext, exit_code: i32) -> Option<PathBuf> {
    let entry = DiagnosticEntry::new(
        LogKind::Error,
        format!("process exited with code {exit_code}"),
        context.clone(),
    );
    let log_path = write_log(&entry);
    print_recovery_message(context, log_path.as_deref(), "error");
    log_path
}

/// Install a panic hook that logs a summary and prints a recovery message.
///
/// The hook does not modify saves or game files. It replaces the default hook
/// with one that prints the panic summary, a save/backup recovery hint, and
/// the diagnostic log path.
pub fn install_panic_hook(context: DiagnosticContext) {
    std::panic::set_hook(Box::new(move |info| {
        let payload = if let Some(message) = info.payload().downcast_ref::<&str>() {
            (*message).to_owned()
        } else if let Some(message) = info.payload().downcast_ref::<String>() {
            message.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        let location = match info.location() {
            Some(location) => format!(
                "{}:{}:{}",
                location.file(),
                location.line(),
                location.column()
            ),
            None => "unknown location".to_owned(),
        };
        let message = format!("{payload} (at {location})");
        let backtrace = Backtrace::force_capture().to_string();
        let entry = DiagnosticEntry::new(LogKind::Panic, message.clone(), context.clone())
            .with_backtrace(backtrace);
        let log_path = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write_log(&entry)))
            .ok()
            .flatten();
        eprintln!("OpenSoulbringer panic: {message}");
        print_recovery_message(&context, log_path.as_deref(), "panic");
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_log_buffer_prefers_override_then_appdata_then_fallback() {
        let fallback = Path::new(r"C:\Temp\fallback");
        let override_dir = Path::new(r"D:\Custom\logs");
        let appdata = Path::new(r"C:\Users\Test\AppData\Local");
        assert_eq!(
            select_log_buffer(Some(override_dir), Some(appdata), fallback, false),
            Some(override_dir.to_path_buf())
        );
        assert_eq!(
            select_log_buffer(None, Some(appdata), fallback, false),
            Some(appdata.join("OpenSoulbringer").join("logs"))
        );
        assert_eq!(
            select_log_buffer(None, None, fallback, false),
            Some(fallback.to_path_buf())
        );
        assert_eq!(
            select_log_buffer(Some(override_dir), Some(appdata), fallback, true),
            None
        );
    }

    #[test]
    fn disabled_values_parse_common_true_tokens() {
        assert!(disabled_value(Some(OsStr::new("1"))));
        assert!(disabled_value(Some(OsStr::new("true"))));
        assert!(disabled_value(Some(OsStr::new(" YES "))));
        assert!(!disabled_value(Some(OsStr::new("0"))));
        assert!(!disabled_value(Some(OsStr::new("false"))));
        assert!(!disabled_value(None));
    }

    #[test]
    fn format_entry_sanitizes_control_bytes_and_limits_text() {
        let context = DiagnosticContext::new("engine");
        let entry = DiagnosticEntry::new(
            LogKind::Error,
            format!("bad\0payload\u{0001}{}", "x".repeat(MAX_MESSAGE_CHARS + 50)),
            context,
        );
        let text = format_entry(&entry);
        assert!(!text.contains('\0'));
        assert!(!text.contains('\u{0001}'));
        assert!(text.contains("badpayload?"));
        assert!(text.contains("[truncated]"));
    }
}
