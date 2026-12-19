//! Focused regressions for the #81 all-map VIG polling audit fixes.

use crate::common::Fixture;
use opensoulbringer::ai::{ActorSnapshot, ControllerLabel};
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, PendingWaitSnapshot, SessionConfig, SessionEvent};

fn make_session(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session")
}

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16) {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

fn actor_snapshot<'a>(
    snapshot: &'a opensoulbringer::session::GameSnapshot,
    name: &str,
) -> &'a ActorSnapshot {
    snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case(name))
        .expect("actor snapshot")
}

#[test]
fn uucomplete_completes_with_only_look_at_controllers() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "118,118,0.0,64,64\r\npSTART\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
        ),
    );
    let mut session = make_session(&fixture, 81);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "TARGET", 220, 282);

    // Match the faith/monex pattern: a persistent LookAtTurnFollow controller
    // plus a scheduled LookAtTurn controller on P, followed by UUComplete P.
    session
        .execute_action("LookAtTurnFollow", &["P", "TARGET"])
        .expect("LookAtTurnFollow");
    session
        .execute_action("AddControl", &["P", "LookAtTurn", "TARGET"])
        .expect("AddControl LookAtTurn");
    session
        .execute_action("UUComplete", &["P"])
        .expect("UUComplete LookAt");
    let expected_wait = Some(PendingWaitSnapshot::Character {
        char_id: "P".to_owned(),
        timeout_ticks: None,
    });
    assert_eq!(session.game_snapshot().scripts.pending_wait, expected_wait);
    assert!(session.dialogue().has_pending_control("P"));
    {
        let snapshot = session.game_snapshot();
        let actor = actor_snapshot(&snapshot, "P");
        assert_eq!(actor.active_controller, ControllerLabel::LookAt);
        assert!(!actor.idle, "persistent LookAt controller stays installed");
    }

    let mut ticks = 0usize;
    while session.game_snapshot().scripts.pending_wait.is_some() && ticks < 5 {
        session.tick();
        ticks += 1;
    }
    assert!(
        ticks < 5,
        "UUComplete with only LookAt controllers must not stay pending"
    );
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    assert!(!session.dialogue().has_pending_control("P"));
    assert!(session.script_errors().is_empty());
    {
        let snapshot = session.game_snapshot();
        let actor = actor_snapshot(&snapshot, "P");
        assert_eq!(actor.active_controller, ControllerLabel::LookAt);
        assert!(!actor.idle);
    }

    // A non-LookAt movement controller must still keep UUComplete pending.
    session.execute_action("StopC", &["P"]).expect("StopC P");
    session
        .execute_action("MoveC", &["P", "pFAR"])
        .expect("MoveC P pFAR");
    session
        .execute_action("UUComplete", &["P"])
        .expect("UUComplete MoveC");
    assert_eq!(session.game_snapshot().scripts.pending_wait, expected_wait);
    session.tick();
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        expected_wait,
        "MoveC must keep UUComplete pending until arrival or StopC"
    );
    assert!(session.dialogue().has_pending_control("P"));
    assert!(session.script_errors().is_empty());
}

#[test]
fn uucomplete_completes_with_finite_look_at_and_look_at_turn_controllers() {
    let expected_wait = Some(PendingWaitSnapshot::Character {
        char_id: "P".to_owned(),
        timeout_ticks: None,
    });
    for (seed, command) in [(83u64, "LookAt"), (84u64, "LookAtTurn")] {
        let fixture = Fixture::new();
        let mut session = make_session(&fixture, seed);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "TARGET", 220, 282);

        session
            .execute_action(command, &["P", "TARGET"])
            .expect("finite LookAt command");
        {
            let snapshot = session.game_snapshot();
            let actor = actor_snapshot(&snapshot, "P");
            assert_eq!(actor.active_controller, ControllerLabel::LookAt);
            assert!(!actor.idle);
        }

        session
            .execute_action("UUComplete", &["P"])
            .expect("UUComplete finite LookAt");
        assert_eq!(session.game_snapshot().scripts.pending_wait, expected_wait);
        assert!(session.dialogue().has_pending_control("P"));

        let mut ticks = 0usize;
        while session.game_snapshot().scripts.pending_wait.is_some() && ticks < 3 {
            session.tick();
            ticks += 1;
        }
        assert!(
            ticks > 0 && ticks < 3,
            "{command} UUComplete must clear within a tick or two, took {ticks} ticks"
        );
        assert_eq!(session.game_snapshot().scripts.pending_wait, None);
        assert!(!session.dialogue().has_pending_control("P"));
        assert!(session.script_errors().is_empty());
        {
            let snapshot = session.game_snapshot();
            let actor = actor_snapshot(&snapshot, "P");
            assert!(
                actor.idle,
                "finite {command} completes on the next AI update"
            );
        }
    }
}

#[test]
fn active_capture_with_look_at_blocks_uucomplete_until_expiry() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 85);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "TARGET", 220, 282);

    session
        .execute_action("LookAtTurnFollow", &["TARGET", "P"])
        .expect("LookAtTurnFollow");
    session
        .execute_action("Capture", &["TARGET", "cM_POINT"])
        .expect("Capture");
    session
        .execute_action("UUComplete", &["TARGET"])
        .expect("UUComplete capture and LookAt");
    let expected_wait = Some(PendingWaitSnapshot::Character {
        char_id: "TARGET".to_owned(),
        timeout_ticks: None,
    });
    assert_eq!(session.game_snapshot().scripts.pending_wait, expected_wait);
    assert!(session.dialogue().has_pending_control("TARGET"));
    assert!(
        session
            .presentation()
            .active_captures
            .contains_key("target")
    );
    {
        let snapshot = session.game_snapshot();
        let actor = actor_snapshot(&snapshot, "TARGET");
        assert_eq!(actor.active_controller, ControllerLabel::LookAt);
        assert!(!actor.idle);
    }

    for tick in 1..=9 {
        session.tick();
        assert_eq!(
            session.game_snapshot().scripts.pending_wait,
            expected_wait,
            "active capture must hold UUComplete at tick {tick}"
        );
        assert!(session.dialogue().has_pending_control("TARGET"));
        assert!(
            session
                .presentation()
                .active_captures
                .contains_key("target")
        );
        let snapshot = session.game_snapshot();
        let actor = actor_snapshot(&snapshot, "TARGET");
        assert_eq!(actor.active_controller, ControllerLabel::LookAt);
        assert!(!actor.idle, "persistent LookAt controller stays installed");
    }
    session.tick();
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    assert!(!session.dialogue().has_pending_control("TARGET"));
    assert!(
        !session
            .presentation()
            .active_captures
            .contains_key("target")
    );
    assert!(session.script_errors().is_empty());
}

#[test]
fn vig_trigger_counts_are_transient_and_clear_on_map_load() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 86);
    session.load_map("demo").expect("load demo");
    session
        .load_script_source(
            "vig_counts.s",
            concat!(
                "VIG TickProbe TENTHSEC\n",
                " Add gg_tick_probe\n",
                "END\n",
                "VIG ManualProbe FALSE\n",
                " Add gg_manual_probe\n",
                "END\n",
                "VIG ConditionalProbe gg_probe_ready\n",
                " Add gg_conditional_probe\n",
                "END\n",
            ),
        )
        .expect("load vig count script");
    assert!(session.vig_trigger_counts().is_empty());

    session.tick();
    assert_eq!(session.vig_trigger_counts().get("tickprobe"), Some(&1));
    session.run_vig_now("ManualProbe").expect("run manual VIG");
    assert_eq!(session.vig_trigger_counts().get("manualprobe"), Some(&1));
    session.set_flag("gg_probe_ready", 1);
    assert!(
        session
            .try_run_vig_now("ConditionalProbe")
            .expect("try run VIG")
    );
    assert_eq!(
        session.vig_trigger_counts().get("conditionalprobe"),
        Some(&1)
    );

    session.clear_vig_trigger_counts();
    assert!(session.vig_trigger_counts().is_empty());

    session
        .run_vig_now("ManualProbe")
        .expect("run manual VIG again");
    assert_eq!(session.vig_trigger_counts().get("manualprobe"), Some(&1));
    session.load_map("demo").expect("reload demo");
    assert!(session.vig_trigger_counts().is_empty());
    assert!(session.script_errors().is_empty());
}

#[test]
fn stopc_missing_character_is_recorded_noop_and_present_actor_clears_controllers() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 82);
    session.load_map("demo").expect("load demo");

    session
        .execute_action("StopC", &["MISSING_DIRECT"])
        .expect("missing direct StopC is a no-op");
    assert!(session.script_errors().is_empty());
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ScriptCommand { command, args }
            if command == "stopc" && args == &vec!["MISSING_DIRECT".to_owned()]
    )));

    // tpalace.s GuardsPeaceful issues StopC unconditionally through a VIG.
    session
        .load_script_source(
            "stopc_probe.s",
            concat!(
                "VIG StopMissingProbe FALSE\n",
                " StopC THARD_GUARD_11\n",
                " Add gg_stop_missing\n",
                "END\n",
            ),
        )
        .expect("load stopc probe");
    session
        .run_vig_now("StopMissingProbe")
        .expect("VIG StopC on missing character");
    assert!(session.flag("gg_stop_missing").is_some());
    assert!(session.script_errors().is_empty());
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ScriptCommand { command, args }
            if command == "stopc" && args == &vec!["THARD_GUARD_11".to_owned()]
    )));

    spawn_character(&mut session, "TARGET", 220, 282);
    session
        .execute_action("LookAtTurnFollow", &["TARGET", "P"])
        .expect("LookAtTurnFollow TARGET");
    let snapshot = session.game_snapshot();
    let actor = actor_snapshot(&snapshot, "TARGET");
    assert_eq!(actor.active_controller, ControllerLabel::LookAt);
    assert!(!actor.idle);

    session
        .execute_action("StopC", &["TARGET"])
        .expect("StopC present actor");
    let snapshot = session.game_snapshot();
    let actor = actor_snapshot(&snapshot, "TARGET");
    assert!(actor.idle);
    assert!(session.script_errors().is_empty());
}
