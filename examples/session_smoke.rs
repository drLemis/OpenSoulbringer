use std::fs;

use opensoulbringer::session::{GameSession, SessionConfig};

fn main() {
    let root = std::env::args()
        .nth(1)
        .unwrap_or_else(|| r"E:\SteamLibrary\steamapps\common\Soulbringer".to_owned());
    let mut session = GameSession::new(SessionConfig::new(&root)).expect("session");
    println!(
        "scripts={} parse_issues={}",
        session.script_count(),
        session.script_parse_issue_count()
    );
    match session.load_map("eriv") {
        Ok(world) => println!("loaded {} {:?}", world.entry().level, world.dimensions()),
        Err(e) => {
            println!("load_map eriv failed: {e}");
            return;
        }
    }
    println!(
        "after eriv: chars={} objects={} doors={} items={} flags={} errors={}",
        session.entities().character_count(),
        session.entities().object_count(),
        session.entities().door_count(),
        session.items().len(),
        session.flags().len(),
        session.script_errors().len()
    );
    println!(
        "char names: {:?}",
        session
            .entities()
            .characters()
            .map(|c| c.script_id.clone())
            .collect::<Vec<_>>()
    );
    for error in session.script_errors().iter().take(10) {
        println!(
            "  error {} {}:{} {:?} {}",
            error.script, error.block, error.line, error.command, error.message
        );
    }

    let mut saved = GameSession::new(SessionConfig::new(&root)).expect("session2");
    let save_dir = std::path::Path::new(&root)
        .join("data")
        .join("save")
        .join("save-1");
    match saved.load_from_path(&save_dir) {
        Ok(()) => {
            println!(
                "save-1 loaded: map={:?} chars={} doors={} items={} flags={} shops={}",
                saved.map().map(|w| w.entry().level.clone()),
                saved.entities().character_count(),
                saved.entities().door_count(),
                saved.items().len(),
                saved.flags().len(),
                saved.shops().len()
            );
            println!(
                "char names: {:?}",
                saved
                    .entities()
                    .characters()
                    .map(|c| c.script_id.clone())
                    .collect::<Vec<_>>()
            );
            println!("last_teleport={}", saved.game_snapshot().save.last_teleport);
            let out = std::env::temp_dir().join("opensoulbringer_session_resave_test");
            let _ = fs::remove_dir_all(&out);
            match saved.save_to_path(&out) {
                Ok(()) => {
                    for name in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
                        let orig = fs::read(save_dir.join(name)).expect("orig");
                        let new = fs::read(out.join(name)).expect("new");
                        println!(
                            "{name}: orig={} new={} equal={}",
                            orig.len(),
                            new.len(),
                            orig == new
                        );
                        if orig != new {
                            let diff = orig
                                .iter()
                                .zip(new.iter())
                                .position(|(a, b)| a != b)
                                .unwrap_or(orig.len().min(new.len()));
                            println!("  first diff at 0x{diff:X}");
                        }
                    }
                }
                Err(e) => println!("save_to_path failed: {e}"),
            }
        }
        Err(e) => println!("load_from_path save-1 failed: {e}"),
    }
}
