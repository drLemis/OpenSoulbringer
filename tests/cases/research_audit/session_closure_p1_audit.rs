//! Slow all-map original-data audit. Run manually with --features real-data -- --ignored.

use std::collections::BTreeMap;
use std::path::PathBuf;

use opensoulbringer::session::{GameSession, ScriptToggles, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn drive_job(session: &mut GameSession, max_ticks: usize) -> usize {
    let mut ticks = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() && ticks < max_ticks {
        if session.dialogue().is_speaking() {
            session.skip_speech();
        }
        if session.dialogue().menu_active() {
            let _ = session.choose_row(0);
        }
        session.tick();
        ticks += 1;
    }
    ticks
}

fn audit_config(root: &PathBuf) -> SessionConfig {
    let mut toggles = ScriptToggles::default();
    toggles.poll_vigs = false;
    SessionConfig::new(root)
        .with_seed(17)
        .with_script_toggles(toggles)
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_all_maps_load_audit_p1_histogram() {
    let root = game_root();
    let mut session = GameSession::new(audit_config(&root)).expect("session");
    let mut global_errors: BTreeMap<String, usize> = BTreeMap::new();
    for error in session.script_errors() {
        *global_errors
            .entry(error.command.clone().unwrap_or_else(|| "<none>".to_owned()))
            .or_default() += 1;
    }
    eprintln!("global setup errors: {global_errors:?}");
    session.clear_script_errors();

    let maps: Vec<String> = session
        .maps()
        .entries()
        .iter()
        .map(|entry| entry.level.clone())
        .collect();
    let mut histogram: BTreeMap<String, usize> = BTreeMap::new();
    let mut map_errors = Vec::new();
    for map in &maps {
        session.clear_script_errors();
        if let Err(error) = session.load_map(map) {
            map_errors.push(format!("{map}: load failed: {error}"));
            continue;
        }
        drive_job(&mut session, 5000);
        let errors = session.script_errors().to_vec();
        if !errors.is_empty() {
            let mut keys = Vec::new();
            for error in &errors {
                let key = error
                    .command
                    .clone()
                    .unwrap_or_else(|| error.message.clone());
                *histogram.entry(key.clone()).or_default() += 1;
                keys.push(format!(
                    "{key} ({}:{} {}): {}",
                    error.script, error.line, error.block, error.message
                ));
            }
            keys.sort();
            keys.dedup();
            map_errors.push(format!("{map}: {}", keys.join(" | ")));
        }
    }
    eprintln!("maps audited: {}", maps.len());
    eprintln!("unsupported/error histogram: {histogram:?}");
    for line in &map_errors {
        eprintln!("MAP ERROR {line}");
    }
    assert_eq!(global_errors, BTreeMap::new());
    assert_eq!(histogram, BTreeMap::new());
}
