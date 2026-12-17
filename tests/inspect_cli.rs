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
            "opensoulbringer-{label}-{}-{nanos}",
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

fn inspect(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .arg("inspect")
        .args(args)
        .env_remove("SOULBRINGER_GAME_DIR")
        .output()
        .expect("run inspect")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn inspect_help_prints_usage_and_succeeds() {
    let output = inspect(&["--help"]);
    assert!(output.status.success());
    let out = stdout(&output);
    assert!(
        out.contains("opensoulbringer inspect [OPTIONS]"),
        "stdout: {out}"
    );
    assert!(out.contains("--data-root"), "stdout: {out}");
}

#[test]
fn unknown_format_is_a_usage_error() {
    let output = inspect(&["--format", "png"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("unknown format"));
}

#[test]
fn missing_data_root_is_a_usage_error() {
    let output = inspect(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("no data root"));
}

#[test]
fn script_scan_reports_file_and_aggregate_counts() {
    let temp = TempDir::new("script-scan");
    let script_dir = temp.path().join("data").join("script");
    fs::create_dir_all(&script_dir).expect("create script dir");
    fs::write(script_dir.join("a.s"), "SETUP\nPlaceC A\nEND\n").expect("write a.s");
    fs::write(script_dir.join("b.s"), "VIG X FALSE\nMessage \"hi\"\nEND\n").expect("write b.s");

    let root = temp.path().to_string_lossy().into_owned();
    let output = inspect(&["--data-root", &root, "--format", "script"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(
        out.contains("files: 2, parsed: 2, failed: 0"),
        "stdout: {out}"
    );
    assert!(
        out.contains("summary: lines=6, distinct_first_tokens=5, distinct_commands=2"),
        "stdout: {out}"
    );
    assert!(out.contains("[ok] data/script/a.s"), "stdout: {out}");
    assert!(out.contains("[ok] data/script/b.s"), "stdout: {out}");
    assert!(
        out.contains("result: 2 files, 2 parsed, 0 failed"),
        "stdout: {out}"
    );
}

#[test]
fn explicit_relative_file_is_resolved_against_data_root() {
    let temp = TempDir::new("explicit-file");
    let script_dir = temp.path().join("data").join("script");
    fs::create_dir_all(&script_dir).expect("create script dir");
    fs::write(script_dir.join("only.s"), "SETUP\nEND\n").expect("write script");

    let root = temp.path().to_string_lossy().into_owned();
    let output = inspect(&[
        "--data-root",
        &root,
        "--format",
        "script",
        "--file",
        "data/script/only.s",
    ]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(out.contains("[ok] data/script/only.s"), "stdout: {out}");
    assert!(
        out.contains("result: 1 files, 1 parsed, 0 failed"),
        "stdout: {out}"
    );
}

#[test]
fn synthetic_b16_raw_file_is_summarized() {
    let temp = TempDir::new("b16-raw");
    let data_dir = temp.path().join("data");
    fs::create_dir_all(&data_dir).expect("create data dir");
    fs::write(data_dir.join("raw.b16"), vec![0u8; 131_072]).expect("write b16");

    let root = temp.path().to_string_lossy().into_owned();
    let output = inspect(&["--data-root", &root, "--format", "b16"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(
        out.contains("files: 1, parsed: 1, failed: 0"),
        "stdout: {out}"
    );
    assert!(out.contains("kind: raw"), "stdout: {out}");
    assert!(out.contains("width: 256"), "stdout: {out}");
    assert!(out.contains("height: 256"), "stdout: {out}");
    assert!(out.contains("pixel_format: A1R5G5B5"), "stdout: {out}");
    assert!(out.contains("entry_count: 1"), "stdout: {out}");
}

#[test]
fn synthetic_nwobj_text_file_is_summarized() {
    let temp = TempDir::new("nwobj-text");
    let data_dir = temp.path().join("data");
    fs::create_dir_all(&data_dir).expect("create data dir");
    fs::write(
        data_dir.join("nwobj.dat"),
        "1\r\nsword sw1 testmap 1 10 20 0 1 0 100\r\n",
    )
    .expect("write nwobj");

    let root = temp.path().to_string_lossy().into_owned();
    let output = inspect(&["--data-root", &root, "--format", "nwobj"]);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(
        out.contains("files: 1, parsed: 1, failed: 0"),
        "stdout: {out}"
    );
    assert!(out.contains("header: declared_count=1"), "stdout: {out}");
    assert!(out.contains("records: 1"), "stdout: {out}");
    assert!(
        out.contains("map testmap: objects=1, contained_items=0"),
        "stdout: {out}"
    );
}

#[test]
fn malformed_b16_fails_with_nonzero_exit() {
    let temp = TempDir::new("bad-b16");
    let data_dir = temp.path().join("data");
    fs::create_dir_all(&data_dir).expect("create data dir");
    fs::write(data_dir.join("bad.b16"), vec![0u8; 100]).expect("write bad b16");

    let root = temp.path().to_string_lossy().into_owned();
    let output = inspect(&["--data-root", &root, "--format", "b16"]);
    assert_eq!(output.status.code(), Some(1));
    let out = stdout(&output);
    assert!(
        out.contains("files: 1, parsed: 0, failed: 1"),
        "stdout: {out}"
    );
    assert!(out.contains("[fail] data/bad.b16"), "stdout: {out}");
    assert!(
        out.contains("result: 1 files, 0 parsed, 1 failed"),
        "stdout: {out}"
    );
}

#[test]
fn invalid_script_fails_without_hiding_other_files() {
    let temp = TempDir::new("bad-script");
    let script_dir = temp.path().join("data").join("script");
    fs::create_dir_all(&script_dir).expect("create script dir");
    fs::write(script_dir.join("good.s"), "SETUP\nEND\n").expect("write good script");
    fs::write(script_dir.join("bad.s"), [0xFF_u8, 0xFE]).expect("write bad script");

    let root = temp.path().to_string_lossy().into_owned();
    let output = inspect(&["--data-root", &root, "--format", "script"]);
    assert_eq!(output.status.code(), Some(1));
    let out = stdout(&output);
    assert!(
        out.contains("files: 2, parsed: 1, failed: 1"),
        "stdout: {out}"
    );
    assert!(out.contains("[ok] data/script/good.s"), "stdout: {out}");
    assert!(out.contains("[fail] data/script/bad.s"), "stdout: {out}");
    assert!(out.contains("not valid UTF-8"), "stdout: {out}");
    assert!(
        out.contains("result: 2 files, 1 parsed, 1 failed"),
        "stdout: {out}"
    );
}
