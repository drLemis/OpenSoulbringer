use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use opensoulbringer::script::commands;
use opensoulbringer::script::parser::parse_script_named;
use opensoulbringer::script::{MockHost, ScriptVM};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn validate_all_original_scripts() {
    let script_dir = game_root().join("data").join("script");
    let mut files: Vec<PathBuf> = fs::read_dir(&script_dir)
        .unwrap_or_else(|err| panic!("cannot read {}: {err}", script_dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("s"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 69, "expected 69 original scripts");

    let mut executed = BTreeSet::new();
    let mut host_calls = 0usize;
    let mut blocks_run = 0usize;

    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy();
        let source = fs::read_to_string(path).unwrap_or_else(|err| panic!("read {name}: {err}"));
        let script = parse_script_named(&name, &source)
            .unwrap_or_else(|errors| panic!("parse {name} failed: {errors:?}"));

        let mut vm = ScriptVM::validation();
        let mut host = MockHost::new();
        vm.register_script(&script);
        for block in &script.blocks {
            vm.execute_block(block, &mut host)
                .unwrap_or_else(|err| panic!("{name}: {err}"));
            blocks_run += 1;
        }
        executed.extend(vm.executed_commands().iter().cloned());
        host_calls += host.calls().len();
    }

    let missing: Vec<&str> = commands::CORPUS_ACTION_COMMANDS
        .iter()
        .copied()
        .filter(|name| !executed.contains(*name))
        .collect();
    let unknown: Vec<&String> = executed
        .iter()
        .filter(|name| !commands::is_known_command(name))
        .collect();

    eprintln!(
        "scripts={} blocks={} distinct_commands_executed={} host_calls={} missing_corpus={} unknown={}",
        files.len(),
        blocks_run,
        executed.len(),
        host_calls,
        missing.len(),
        unknown.len()
    );
    if !missing.is_empty() {
        eprintln!("commands not reached in the single-pass validation: {missing:?}");
    }

    assert!(unknown.is_empty(), "unknown commands executed: {unknown:?}");
    // Every missing command is covered by the direct handler test in
    // tests/script_commands.rs. Keep the execution coverage high enough that the
    // validator is still exercising most of the corpus.
    assert!(
        missing.len() < 30,
        "too many corpus commands were not executed: {missing:?}"
    );
}
