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

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_global_setup_typed_state_and_diamond_cart_predicates() {
    let root = game_root();
    let mut session = GameSession::new(audit_config(&root)).expect("session");
    session.load_map("eriv").expect("load eriv");
    drive_job(&mut session, 5000);
    assert_eq!(session.script_errors(), &[]);

    // InitialSetup runs through eriv SETUP and fills the typed G2 stores.
    assert_eq!(session.macros().len(), 47);
    let shortsword = session.macros().get("M_SHORTSWORD").expect("M_SHORTSWORD");
    assert_eq!(shortsword.animation_ids(), vec![586, 587, 588, 589, 590]);
    assert_eq!(session.hex_stones().len(), 15);
    let faith = session.hex_stones().get("FAITH").expect("FAITH stone");
    assert_eq!(faith.element, "earth");
    assert_eq!(faith.coord_x, 278);
    assert_eq!(faith.coord_y, 404);
    assert_eq!(faith.position, "FS_HEXSTONE");
    assert!(!faith.is_active());
    assert_eq!(session.hex_compass().len(), 131);
    assert!(session.hex_compass().contains("FS_HEXSTONE"));
    assert!(!session.charsets().is_empty());
    assert!(session.charsets().get("eriv").is_some());
    assert_eq!(session.script_meta().mcap_overrides.len(), 21);
    assert!(session.script_meta().profile_flags.is_empty());

    // lilith SETUP activates MIRES2 so HSACTIVE- observes the typed stone.
    session.load_map("lilith").expect("load lilith");
    drive_job(&mut session, 5000);
    assert_eq!(session.script_errors(), &[]);
    assert!(session.hex_stones().is_active("MIRES2"));
    session
        .load_script_source(
            "p1_probe.s",
            "VIG HsMires HSACTIVE-MIRES2\n Add gg_hs_mires\nEND\n\
             VIG HsFaith HSACTIVE-FAITH\n Add gg_hs_faith\nEND\n",
        )
        .expect("probe");
    assert!(session.try_run_vig_now("HsMires").expect("hsactive"));
    assert!(!session.try_run_vig_now("HsFaith").expect("hsactive false"));

    // diamond cart positions come from rtr.dat; CARTINAREA- uses them and
    // MoveCart advances by one map cell.
    session.load_map("diamond").expect("load diamond");
    drive_job(&mut session, 5000);
    assert_eq!(session.script_errors(), &[]);
    let cart6 = session
        .presentation()
        .carts
        .get(&6)
        .expect("cart6 from rtr.dat");
    assert_eq!(cart6.position, Some((30720, 28416)));
    assert_eq!(
        session
            .presentation()
            .carts
            .get(&0)
            .and_then(|c| c.position),
        Some((16336, 25821))
    );
    session
        .load_script_source(
            "cart_probe.s",
            "VIG Cart6Camera CARTINAREA-6-idol_camera\n Add gg_cart6_camera\nEND\n\
             VIG Cart6Door CARTINAREA-6-idol_door\n Add gg_cart6_door\nEND\n\
             VIG Cart0Stone CARTINAREA-0-slaver_stone\n Add gg_cart0_stone\nEND\n\
             VIG Cart0Smash CARTINAREA-0-stone_smash\n Add gg_cart0_smash\nEND\n",
        )
        .expect("cart probes");
    assert!(session.try_run_vig_now("Cart6Camera").expect("camera"));
    assert!(!session.try_run_vig_now("Cart6Door").expect("door false"));
    assert!(session.try_run_vig_now("Cart0Stone").expect("stone"));
    assert!(!session.try_run_vig_now("Cart0Smash").expect("smash false"));
    session
        .execute_action("MoveCart", &["6", "s"])
        .expect("move cart6");
    session
        .execute_action("MoveCart", &["0", "n"])
        .expect("move cart0");
    assert!(session.try_run_vig_now("Cart6Door").expect("door true"));
    assert!(session.try_run_vig_now("Cart0Smash").expect("smash true"));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_typed_script_sections_roundtrip_after_mutation() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    let mut session = GameSession::new(audit_config(&root)).expect("session");
    session.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(session.script_errors(), &[]);
    let baseline_macros = session.macros().len();
    let baseline_hex_stones = session.hex_stones().len();
    let baseline_compass = session.hex_compass().len();
    let baseline_charsets = session.charsets().len();
    assert!(baseline_macros > 0);
    assert!(baseline_hex_stones > 0);
    assert!(baseline_compass > 0);
    assert!(baseline_charsets > 0);
    assert!(session.quest_log().is_empty());

    session
        .execute_action("QLAdd", &["ql900", "qlt900", "qlb900"])
        .expect("QLAdd");
    session
        .execute_action("HexCompass", &["pSAVE_ROUNDTRIP"])
        .expect("HexCompass");
    session
        .execute_action("SetCharSet", &["eriv", "ER_ROUNDTRIP"])
        .expect("SetCharSet");
    session
        .execute_action("ActivateHexStone", &["FAITH"])
        .expect("ActivateHexStone");
    session
        .execute_action("AddMacroEntry", &["M_TEST_ROUNDTRIP", "777"])
        .expect("AddMacroEntry");

    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_p1_save_roundtrip_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("save mutated");
    let mut reloaded = GameSession::new(audit_config(&root)).expect("reload session");
    reloaded.load_from_path(&out_dir).expect("load mutated");
    assert_eq!(reloaded.script_errors(), &[]);
    assert_eq!(reloaded.quest_log().len(), 1);
    let entry = reloaded.quest_log().get("ql900").expect("quest");
    assert_eq!(entry.title, "qlt900");
    assert_eq!(entry.body, "qlb900");
    assert_eq!(reloaded.macros().len(), baseline_macros + 1);
    assert_eq!(
        reloaded
            .macros()
            .get("M_TEST_ROUNDTRIP")
            .expect("macro")
            .animation_ids(),
        vec![777]
    );
    assert_eq!(reloaded.hex_compass().len(), baseline_compass + 1);
    assert!(reloaded.hex_compass().contains("pSAVE_ROUNDTRIP"));
    assert_eq!(reloaded.charsets().get("eriv"), Some("ER_ROUNDTRIP"));
    assert!(reloaded.hex_stones().is_active("FAITH"));
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_ferryman_and_save1_still_behave_after_p1_closure() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    session.tick();
    assert_eq!(session.presentation().fade.level, 100);
    drive_job(&mut session, 900);
    assert_eq!(session.script_errors(), &[]);
    assert!(session.flag("gd_ALLIS_LOCKED_DOOR").is_some());
    assert_eq!(
        session
            .quest_log()
            .entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ql001", "ql002"]
    );

    let save_dir = root.join("data").join("save").join("save-1");
    let mut loaded = GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("session");
    loaded.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(loaded.script_errors(), &[]);
    let before = loaded.game_snapshot().persistent_snapshot();
    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_p1_save1_roundtrip_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&out_dir);
    loaded.save_to_path(&out_dir).expect("resave save-1");
    let mut reloaded = GameSession::new(SessionConfig::new(&root).with_seed(9)).expect("reload");
    reloaded.load_from_path(&out_dir).expect("load resave");
    let after = reloaded.game_snapshot().persistent_snapshot();
    assert_eq!(before, after);
    let _ = std::fs::remove_dir_all(&out_dir);
}
