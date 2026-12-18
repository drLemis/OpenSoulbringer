use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::diagnostics::{
    DiagnosticContext, DiagnosticEntry, LOG_FILE_NAME, LogKind, LogLimits, MAX_BACKTRACE_CHARS,
    MAX_MESSAGE_CHARS, disabled_value, format_entry, format_recovery_message, sanitize_backtrace,
    sanitize_message, write_diagnostic, write_log_to,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-diag-{label}-{}-{nanos}",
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

fn context() -> DiagnosticContext {
    DiagnosticContext {
        component: "engine".to_owned(),
        config_path: Some(PathBuf::from(
            r"C:\Users\Test\AppData\Roaming\OpenSoulbringer\config.toml",
        )),
        data_root: Some(PathBuf::from(r"E:\Games\Soulbringer")),
        save_dir: Some(PathBuf::from(r"D:\Saves\OpenSoulbringer")),
    }
}

#[test]
fn log_creation_includes_version_message_paths_and_policy() {
    let temp = TempDir::new("create");
    let log_dir = temp.path().join("logs");
    let entry = DiagnosticEntry::new(
        LogKind::Error,
        "OS error: failed to read config: access denied",
        context(),
    )
    .with_backtrace("cause: permission denied\n  at src/config/mod.rs:10");
    let path = write_diagnostic(&log_dir, LogLimits::default(), &entry).expect("write log");
    assert_eq!(path, log_dir.join(LOG_FILE_NAME));
    let text = fs::read_to_string(&path).expect("read log");
    assert!(text.contains(&format!("version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(text.contains("component: engine"));
    assert!(text.contains("kind: error"));
    assert!(text.contains("panic/error: OS error: failed to read config: access denied"));
    assert!(
        text.contains(r"config_path: C:\Users\Test\AppData\Roaming\OpenSoulbringer\config.toml")
    );
    assert!(text.contains(r"data_root: E:\Games\Soulbringer"));
    assert!(text.contains(r"save_dir: D:\Saves\OpenSoulbringer"));
    assert!(text.contains("backtrace/cause:"));
    assert!(text.contains("permission denied"));
    assert!(text.contains("data_policy:"));
    assert!(!text.as_bytes().contains(&0));
}

#[test]
fn log_rotation_caps_file_size_and_rotated_file_count() {
    let temp = TempDir::new("rotate");
    let log_dir = temp.path().join("logs");
    let limits = LogLimits {
        max_bytes: 420,
        max_rotated: 2,
    };
    let mut last_path = PathBuf::new();
    for index in 1..=5 {
        let entry = DiagnosticEntry::new(
            LogKind::Panic,
            format!("MARKER-{index}: {}", "x".repeat(2000)),
            context(),
        );
        last_path = write_diagnostic(&log_dir, limits, &entry).expect("write log");
    }
    assert_eq!(last_path, log_dir.join(LOG_FILE_NAME));
    let active = fs::read(&last_path).expect("active log");
    assert!(active.len() as u64 <= limits.max_bytes);
    assert!(String::from_utf8_lossy(&active).contains("MARKER-5"));
    for index in 1..=limits.max_rotated {
        let rotated = log_dir.join(format!("{LOG_FILE_NAME}.{index}"));
        let bytes = fs::read(&rotated).expect("rotated log");
        assert!(bytes.len() as u64 <= limits.max_bytes);
    }
    let oldest_overflow = log_dir.join(format!("{LOG_FILE_NAME}.{}", limits.max_rotated + 1));
    assert!(!oldest_overflow.exists());
}

#[test]
fn log_does_not_include_asset_save_or_capture_contents() {
    let temp = TempDir::new("no-assets");
    let root = temp.path().join("Game");
    fs::create_dir_all(root.join("data").join("save")).unwrap();
    let asset = root.join("data").join("nwobj.dat");
    let save = root.join("data").join("save").join("s_main.sav");
    let capture = root.join("capture.png");
    fs::write(&asset, b"\0ORIGINAL_ASSET_SECRET_BYTES\0").unwrap();
    fs::write(&save, b"ORIGINAL_SAVE_SECRET_BYTES").unwrap();
    fs::write(&capture, b"CAPTURE_SECRET_BYTES").unwrap();

    let log_dir = temp.path().join("logs");
    let message = format!(
        "failed to read {} ({} bytes)\0\u{0001}",
        asset.display(),
        fs::metadata(&asset).unwrap().len()
    );
    let entry = DiagnosticEntry::new(LogKind::Error, message, context());
    let path = write_diagnostic(&log_dir, LogLimits::default(), &entry).expect("write log");
    let text = fs::read_to_string(&path).expect("read log");
    assert!(text.contains("nwobj.dat"), "path should be present");
    for secret in [
        "ORIGINAL_ASSET_SECRET_BYTES",
        "ORIGINAL_SAVE_SECRET_BYTES",
        "CAPTURE_SECRET_BYTES",
    ] {
        assert!(!text.contains(secret), "log leaked {secret}");
    }
    assert!(!text.as_bytes().contains(&0));

    assert!(!sanitize_message("a\0b\u{0007}c", 100).contains('\0'));
    assert_eq!(sanitize_message("a\r\nb", 100), "a  b");
    assert!(
        sanitize_backtrace(&"z".repeat(MAX_BACKTRACE_CHARS + 50), MAX_BACKTRACE_CHARS)
            .contains("[truncated]")
    );
    assert!(
        sanitize_message(&"z".repeat(MAX_MESSAGE_CHARS + 50), MAX_MESSAGE_CHARS)
            .contains("[truncated]")
    );
}

#[test]
fn disabled_and_unwritable_log_directories_fall_back_without_panicking() {
    let temp = TempDir::new("fallback");
    let entry = DiagnosticEntry::new(LogKind::Error, "test error", context());
    let limits = LogLimits::default();

    // A file where a directory is expected makes the primary target unwritable.
    let blocker = temp.path().join("not-a-directory");
    fs::write(&blocker, b"file").unwrap();
    let fallback = temp.path().join("fallback-logs");
    let path = write_log_to(Some(&blocker), &fallback, limits, &entry).expect("fallback log");
    assert_eq!(path, fallback.join(LOG_FILE_NAME));
    assert!(fs::read_to_string(&path).unwrap().contains("test error"));

    // Disabled logging returns None and writes nothing to the fallback.
    let disabled_fallback = temp.path().join("disabled-logs");
    assert_eq!(write_log_to(None, &disabled_fallback, limits, &entry), None);
    assert!(!disabled_fallback.exists());

    // A direct write to an invalid directory returns an error, not a panic.
    assert!(write_diagnostic(&blocker, limits, &entry).is_err());

    assert!(disabled_value(Some(std::ffi::OsStr::new("1"))));
    assert!(disabled_value(Some(std::ffi::OsStr::new("true"))));
    assert!(!disabled_value(Some(std::ffi::OsStr::new("false"))));
}

#[test]
fn recovery_message_is_clear_and_points_to_save_backups_and_log() {
    let log_path = PathBuf::from(
        r"C:\Users\Test\AppData\Local\OpenSoulbringer\logs\opensoulbringer-diagnostics.log",
    );
    let message = format_recovery_message(&context(), Some(&log_path), "panic");
    assert!(message.contains("Your saves were not deleted or modified"));
    assert!(message.contains("Recovery:"));
    assert!(message.contains(".bak"));
    assert!(message.contains(r"D:\Saves\OpenSoulbringer"));
    assert!(message.contains(&log_path.to_string_lossy().to_string()));
    assert!(message.contains("no original game asset bytes"));

    let missing = format_recovery_message(&DiagnosticContext::new("launcher"), None, "error");
    assert!(missing.contains("launcher"));
    assert!(missing.contains("not written"));
    assert!(missing.contains("Your saves were not deleted or modified"));
}

#[test]
fn context_from_args_reads_paths_without_opening_files() {
    let args: Vec<String> = [
        "play",
        "--config",
        r"C:\Config Dir\config.toml",
        r"--data-root=E:\Games\Soulbringer",
        "--save-dir",
        r"D:\Saves",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let context = DiagnosticContext::from_args("engine", &args);
    assert_eq!(context.component, "engine");
    assert_eq!(
        context.config_path.as_deref(),
        Some(Path::new(r"C:\Config Dir\config.toml"))
    );
    assert_eq!(
        context.data_root.as_deref(),
        Some(Path::new(r"E:\Games\Soulbringer"))
    );
    assert_eq!(context.save_dir.as_deref(), Some(Path::new(r"D:\Saves")));

    let set_args: Vec<String> = [
        "play",
        "--set",
        r"data.root=E:\Games\Soulbringer",
        "--set",
        r"save.dir=D:\Saves",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let context = DiagnosticContext::from_args("engine", &set_args);
    assert_eq!(
        context.data_root.as_deref(),
        Some(Path::new(r"E:\Games\Soulbringer"))
    );
    assert_eq!(context.save_dir.as_deref(), Some(Path::new(r"D:\Saves")));
}

#[test]
fn format_entry_truncates_large_entries() {
    let entry = DiagnosticEntry::new(
        LogKind::Panic,
        "x".repeat(MAX_MESSAGE_CHARS + 500),
        DiagnosticContext::new("engine"),
    );
    let text = format_entry(&entry);
    assert!(text.contains("[truncated]"));
    assert!(text.len() < 20_000);
}

#[test]
fn launcher_error_exit_writes_log_and_recovery_message() {
    let temp = TempDir::new("launcher-wiring");
    let log_dir = temp.path().join("logs");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_opensoulbringer-launcher"))
        .arg("--nope")
        .env("OPENSOULBRINGER_LOG_DIR", &log_dir)
        .env("APPDATA", temp.path().join("appdata"))
        .env_remove("OPENSOULBRINGER_LOG_DISABLED")
        .output()
        .expect("run launcher binary");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unknown argument: --nope"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("Your saves were not deleted or modified"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("Recovery:"), "stderr: {stderr}");
    let log_path = log_dir.join(LOG_FILE_NAME);
    assert!(
        stderr.contains(&log_path.to_string_lossy().to_string()),
        "stderr: {stderr}"
    );
    let log = fs::read_to_string(&log_path).expect("launcher error log");
    assert!(log.contains(&format!("version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(log.contains("component: launcher"));
    assert!(log.contains("kind: error"));
    assert!(log.contains("process exited with code 2"));
    assert!(log.contains("data_policy:"));
}

#[test]
fn panic_hook_helper_runs_only_as_child() {
    if std::env::var_os("OSB_PANIC_HOOK_CHILD").is_none() {
        return;
    }
    let context = DiagnosticContext {
        component: "test-child".to_owned(),
        config_path: Some(PathBuf::from(r"C:\Test\config.toml")),
        data_root: Some(PathBuf::from(r"E:\Test\Game")),
        save_dir: Some(PathBuf::from(r"E:\Test\Saves")),
    };
    opensoulbringer::diagnostics::install_panic_hook(context);
    panic!("simulated release panic");
}

#[test]
fn panic_hook_writes_log_and_recovery_message_in_child_process() {
    let temp = TempDir::new("panic-hook");
    let log_dir = temp.path().join("logs");
    let exe = std::env::current_exe().expect("test executable");
    let output = std::process::Command::new(exe)
        .arg("--exact")
        .arg("release_diagnostics::panic_hook_helper_runs_only_as_child")
        .arg("--nocapture")
        .env("OSB_PANIC_HOOK_CHILD", "1")
        .env("OPENSOULBRINGER_LOG_DIR", &log_dir)
        .env_remove("OPENSOULBRINGER_LOG_DISABLED")
        .output()
        .expect("run panic child test");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("OpenSoulbringer panic: simulated release panic"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("Your saves were not deleted or modified"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("Recovery:"), "stderr: {stderr}");
    assert!(stderr.contains(".bak"), "stderr: {stderr}");
    let log_path = log_dir.join(LOG_FILE_NAME);
    assert!(
        stderr.contains(&log_path.to_string_lossy().to_string()),
        "stderr: {stderr}"
    );
    let log = fs::read_to_string(&log_path).expect("panic log");
    assert!(log.contains(&format!("version: {}", env!("CARGO_PKG_VERSION"))));
    assert!(log.contains("component: test-child"));
    assert!(log.contains("kind: panic"));
    assert!(log.contains("simulated release panic"));
    assert!(log.contains("config_path:"));
    assert!(log.contains("data_root:"));
    assert!(log.contains("backtrace/cause:"));
    assert!(log.contains("data_policy:"));
}
