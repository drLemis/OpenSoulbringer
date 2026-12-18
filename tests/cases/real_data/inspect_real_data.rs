use std::path::PathBuf;
use std::process::Command;

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn inspect_original_game_root_parses_all_supported_files() {
    let root = game_root();
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .args(["inspect", "--data-root"])
        .arg(&root)
        .env_remove("SOULBRINGER_GAME_DIR")
        .output()
        .expect("run inspect");

    assert!(
        output.status.success(),
        "inspect failed with {:?}\nstderr: {}\nstdout tail: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .rev()
            .take(10)
            .collect::<Vec<_>>()
            .join("\n")
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "== script ==",
        "files: 69, parsed: 69, failed: 0",
        "summary: lines=42354, distinct_first_tokens=281, distinct_commands=267",
        "== b16 ==",
        "files: 580, parsed: 580, failed: 0",
        "== nwobj ==",
        "files: 1, parsed: 1, failed: 0",
        "== save ==",
        "files: 1, parsed: 1, failed: 0",
        "== lang ==",
        "files: 115, parsed: 115, failed: 0",
        "== bink ==",
        "files: 1, parsed: 1, failed: 0",
        "result: 767 files, 767 parsed, 0 failed",
    ] {
        assert!(
            stdout.contains(expected),
            "missing expected output: {expected}"
        );
    }
}
