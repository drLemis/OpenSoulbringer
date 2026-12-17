use std::path::PathBuf;

use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, PendingWaitSnapshot, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn drive_job(session: &mut GameSession, menu_choice: Option<u8>, max_ticks: usize) -> usize {
    let mut ticks = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() && ticks < max_ticks {
        if session.dialogue().is_speaking() {
            session.skip_speech();
        }
        if session.dialogue().menu_active() {
            let _ = match menu_choice {
                Some(index) => session.choose_declared(index),
                None => session.choose_row(0),
            };
        }
        session.tick();
        ticks += 1;
    }
    assert!(
        session.game_snapshot().scripts.pending_job.is_none(),
        "script job did not finish within {max_ticks} ticks; errors={:?}",
        session.script_errors()
    );
    ticks
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_load_runs_setup_enteringmap_and_tempsetup_in_order() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7)).expect("session");
    session.set_flag("gt_RECENT_MUSIC_IN_SHADOWGUARD", 0);
    session.set_flag("gt_RECENT_MUSIC_IN_THARDOLIN", 0);
    session.load_map("eriv").expect("load eriv");

    assert_eq!(
        session.script_errors(),
        &[],
        "fresh eriv load must have zero script errors"
    );
    assert_eq!(
        session.presentation().map_hook_runs,
        vec!["EnteringMap".to_owned(), "TempSetup".to_owned()]
    );
    // EnteringMap removed the level music flags for THISLEVEL-eriv.
    assert!(session.flag("gt_RECENT_MUSIC_IN_SHADOWGUARD").is_none());
    assert!(session.flag("gt_RECENT_MUSIC_IN_THARDOLIN").is_none());
    // eriv SETUP and TempSetup effects.
    assert!(session.flag("gg_PLAY_INTRO").is_some());
    assert!(session.flag("gd_PLACED_ALLIS_AND_PLAYER").is_some());
    assert_eq!(session.presentation().big_fires.len(), 1);
    assert_eq!(session.presentation().big_fires[0].x, 1416);
    assert_eq!(session.presentation().big_fires[0].y, 2712);
    let liquid = session
        .presentation()
        .liquids
        .get("all")
        .expect("SetLiquid ALL");
    assert_eq!((liquid.level, liquid.depth, liquid.anim), (80, 20, 5));
    assert_eq!(session.presentation().water_type, Some(0));
    assert!(session.presentation().weather.update_count >= 1);
    assert!(session.presentation().weather.snow.is_some());
    assert_eq!(
        session.presentation().player_model.as_deref(),
        Some("PCstage1")
    );
    assert_eq!(
        session
            .entities()
            .find_character_by_name("ER_BRIG_2")
            .expect("brigand")
            .script_id,
        "ER_BRIG_2"
    );
    // SETUP filter/control hooks were recorded.
    assert!(
        session
            .presentation()
            .wait_until_damaged
            .contains("er_brig_2")
    );
    assert!(
        session
            .presentation()
            .filters
            .iter()
            .any(|filter| filter.character.eq_ignore_ascii_case("ER_BRIG_2")
                && filter.kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer"))
    );
    assert!(
        session
            .presentation()
            .filter_controls
            .iter()
            .any(
                |control| control.character.eq_ignore_ascii_case("ER_BRIG_2")
                    && control.flag.as_deref() == Some("gg_BrigSeesPlayer")
            )
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_ferry_vig_completes_with_presentation_audio_and_quest_state() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);

    session.tick();
    assert!(session.flag("gd_PLAYED_INTRO").is_some());
    assert_eq!(session.presentation().fade.level, 100);
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Clock { deadline_ms: 850 })
    );
    drive_job(&mut session, None, 900);
    assert_eq!(
        session.script_errors(),
        &[],
        "ErivFerryVig must complete without script errors"
    );

    assert!(session.dialogue().widescreen() == false);
    assert!(session.flag("gd_ALLIS_LOCKED_DOOR").is_some());
    assert_eq!(session.presentation().fade.level, 0);
    assert!(session.presentation().camera.cut_count >= 3);
    assert!(session.presentation().camera.pan_count >= 1);
    assert!(session.presentation().camera.centre_count >= 1);
    assert_eq!(session.presentation().camera.mode.as_str(), "normal");
    assert!(
        session
            .presentation()
            .captures
            .get("p")
            .is_some_and(|animation| animation.eq_ignore_ascii_case("cM_OBJ_ACCEPT_1H1"))
    );
    assert!(
        session
            .presentation()
            .captures
            .get("allis")
            .is_some_and(|animation| animation.eq_ignore_ascii_case("cM_TOSS_GENTLE"))
    );
    assert!(
        session
            .presentation()
            .teleports
            .moves
            .iter()
            .any(
                |move_record| move_record.character.eq_ignore_ascii_case("ALLIS")
                    && move_record.posid.eq_ignore_ascii_case("pALLIS_IN_HUT")
            )
    );
    assert!(session.presentation().fired_notifications.is_empty());

    let ids: Vec<&str> = session
        .quest_log()
        .entries()
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(ids, vec!["ql001", "ql002"]);
    let entry = session.quest_log().get("ql001").expect("ql001");
    assert_eq!(entry.title, "qlt001");
    assert_eq!(entry.body, "qlb001");

    let snapshot = session.game_snapshot();
    let music = snapshot
        .audio
        .music
        .as_ref()
        .expect("PlayMusic Rpg11.wav started music");
    assert_eq!(music.name, "Rpg11.wav");
    assert!(!snapshot.audio_events.is_empty());
    assert!(snapshot.audio_events.iter().any(|event| {
        matches!(
            &event.kind,
            opensoulbringer::audio::AudioEventKind::MusicStarted { name, .. }
                if name.eq_ignore_ascii_case("Rpg11.wav")
        )
    }));
    // SETUP filter timeout also eventually sets the brigand sight flag.
    for _ in 0..40 {
        session.tick();
    }
    assert!(session.flag("gg_BrigSeesPlayer").is_some());
    assert_eq!(session.script_errors(), &[]);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_talk_to_allis_gift_flow_and_choice_loop() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(11)).expect("session");
    session.load_map("eriv").expect("load eriv");
    session.tick();
    drive_job(&mut session, None, 900);
    assert_eq!(session.script_errors(), &[]);
    assert!(session.quest_log().get("ql001").is_some());

    // Gift flow: brigand is dead and the gift flag is not set.
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill brigand");
    session.post_message("iALLIS").expect("post interaction");
    session.tick();
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "TalkToAllis should start"
    );
    drive_job(&mut session, None, 300);
    assert_eq!(
        session.script_errors(),
        &[],
        "TalkToAllis gift flow must complete without errors"
    );
    assert_eq!(session.presentation().sword.drawn, false);
    assert_eq!(session.presentation().sword.remembered, Some(false));
    assert!(session.quest_log().get("ql001").is_none());
    assert!(session.quest_log().get("ql002").is_some());
    assert!(session.flag("gt_ALLIS_GIVEN_RUNE_OF_KNIVES").is_some());
    assert!(!session.dialogue().widescreen());

    // Choice loop path: set the slept/gift flags so TalkToAllis opens the
    // greeting menu and exits through choice 0 (leave).
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(12)).expect("session");
    session.load_map("eriv").expect("load eriv");
    session.set_flag("gd_PLAYED_INTRO", 0);
    session.set_flag("mj_SLEPT_AT_ANDRUS", 0);
    session.set_flag("gt_ALLIS_GIVEN_RUNE_OF_KNIVES", 0);
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill brigand");
    session.post_message("iALLIS").expect("post interaction");
    session.tick();
    let mut saw_menu = false;
    let mut ticks = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() && ticks < 300 {
        if session.dialogue().is_speaking() {
            session.skip_speech();
        }
        if session.dialogue().menu_active() {
            saw_menu = true;
            session.choose_declared(0).expect("choose leave option");
        }
        session.tick();
        ticks += 1;
    }
    assert!(ticks < 300, "choice flow did not complete");
    assert!(saw_menu, "TalkToAllis choice menu never appeared");
    assert_eq!(
        session.script_errors(),
        &[],
        "TalkToAllis choice flow must complete without errors"
    );
    assert!(!session.dialogue().menu_active());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_select_and_temple_maps_load_without_errors() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(3)).expect("session");
    session
        .load_map("eriv")
        .expect("load eriv for global setup definitions");
    assert_eq!(session.script_errors(), &[]);
    session.load_map("tpalace").expect("load tpalace");
    assert_eq!(session.script_errors(), &[]);
    assert_eq!(
        session.presentation().map_hook_runs,
        vec!["EnteringMap".to_owned(), "TempSetup".to_owned()]
    );
    assert!(session.presentation().big_fires.len() >= 2);
    assert_eq!(session.presentation().weather.set_weather, Some([0; 8]));
    let guard_sequence = session
        .presentation()
        .sequences
        .get("thard_guard_11")
        .expect("SequenceRandomlySelects THARD_GUARD_11");
    assert_eq!(
        guard_sequence.mode,
        opensoulbringer::session::SequenceMode::Random
    );
    assert_eq!(guard_sequence.entries.len(), 3);
    assert!(guard_sequence.selected.is_some());
    assert!(
        session
            .presentation()
            .effects
            .iter()
            .any(|effect| effect.name == "fx_waterfountain")
    );

    session.load_map("diamond").expect("load diamond");
    assert_eq!(
        session.script_errors(),
        &[],
        "diamond SETUP/TempSetup must have zero errors"
    );
    assert!(!session.presentation().sequences.is_empty());
    assert!(session.presentation().sequences.contains_key("di_brig_06"));
    assert_eq!(
        session.presentation().sequences["di_brig_06"].mode,
        opensoulbringer::session::SequenceMode::Loop
    );
    assert!(
        session
            .presentation()
            .sequences
            .values()
            .any(|state| state.mode == opensoulbringer::session::SequenceMode::Random)
    );
    assert_eq!(session.presentation().weather.set_weather, Some([0; 8]));

    session.load_map("stemple").expect("load stemple");
    assert_eq!(
        session.script_errors(),
        &[],
        "stemple SETUP/TempSetup must have zero errors"
    );
    assert_eq!(
        session.presentation().teleports.enabled.get("sb_bottom_in"),
        Some(&false)
    );
    assert_eq!(session.presentation().weather.set_weather, Some([0; 8]));
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        opensoulbringer::audio::AudioEventKind::MusicStarted { .. }
            | opensoulbringer::audio::AudioEventKind::MusicQueued { .. }
    )));

    session.load_map("stemptop").expect("load stemptop");
    assert_eq!(
        session.script_errors(),
        &[],
        "stemptop SETUP/TempSetup must have zero errors"
    );
    assert_eq!(session.presentation().big_fires.len(), 5);
    assert!(
        session
            .presentation()
            .effects
            .iter()
            .filter(|effect| effect.name == "fx_torch")
            .count()
            >= 2
    );
    assert_eq!(
        session
            .presentation()
            .teleports
            .enabled
            .get("st_bottom_out"),
        Some(&false)
    );
    assert_eq!(
        session.presentation().teleports.enabled.get("st_lower_out"),
        Some(&false)
    );
    assert_eq!(
        session.presentation().teleports.enabled.get("st_lower_in"),
        Some(&false)
    );
    assert!(session.presentation().sequences.contains_key("st_skel_4"));
    assert_eq!(
        session.presentation().sequences["st_skel_4"].mode,
        opensoulbringer::session::SequenceMode::Loop
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_save_roundtrip_still_works_with_closure_changes() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("session");
    session.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(session.script_errors(), &[]);
    let before = session.game_snapshot().persistent_snapshot();
    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_closure_real_save_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("resave");
    let mut reloaded = GameSession::new(SessionConfig::new(&root).with_seed(9)).expect("reload");
    reloaded.load_from_path(&out_dir).expect("load resave");
    let after = reloaded.game_snapshot().persistent_snapshot();
    assert_eq!(before, after);
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_load_rebuilds_script_index_and_ticks_without_script_errors() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("session");
    session.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(session.script_errors(), &[]);
    session.advance_ticks(5);
    assert_eq!(
        session.script_errors(),
        &[],
        "loaded save tick must not record script errors"
    );
    assert!(
        session
            .script_errors()
            .iter()
            .all(|error| !error.message.to_lowercase().contains("unsupported"))
    );
}

#[allow(dead_code)]
fn _keep_spawn(_: CharacterSpawn, _: WorldPosition) {}
