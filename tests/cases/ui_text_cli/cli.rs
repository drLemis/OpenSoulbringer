use std::process::Command;

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
}

#[test]
fn help_prints_usage_and_succeeds() {
    let output = binary().arg("--help").output().expect("run binary");
    assert!(output.status.success(), "status: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Usage:"), "stdout: {stdout}");
    assert!(
        stdout.contains("opensoulbringer --version"),
        "stdout: {stdout}"
    );
}

#[test]
fn version_prints_package_version() {
    let output = binary().arg("--version").output().expect("run binary");
    assert!(output.status.success(), "status: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout.trim(),
        format!("opensoulbringer {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn no_arguments_prints_usage() {
    let output = binary().output().expect("run binary");
    assert!(output.status.success(), "status: {:?}", output.status);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Usage:"), "stdout: {stdout}");
}

#[test]
fn unknown_argument_returns_exit_code_two() {
    let output = binary()
        .arg("--not-a-real-option")
        .output()
        .expect("run binary");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown argument"), "stderr: {stderr}");
    assert!(stderr.contains("Usage:"), "stderr: {stderr}");
}
