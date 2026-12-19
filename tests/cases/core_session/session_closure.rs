use crate::common::Fixture;
use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::audio::{AudioEventKind, SfxTarget};
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::session::{
    CameraMode, GameSession, GameSnapshot, PendingWaitSnapshot, SequenceMode, SessionConfig,
    SessionError, SessionEvent, TimerAtoms,
};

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

#[test]
fn wait_uses_clock_rule_and_timers_and_vig_poll_order_are_deterministic() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 4);
    session.load_map("demo").expect("load demo");

    session.execute_action("Wait", &["500"]).expect("Wait 500");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Clock { deadline_ms: 750 })
    );
    for tick in 1..=7u64 {
        session.tick();
        assert_eq!(session.tick_count(), tick);
        assert_eq!(
            session.game_snapshot().scripts.pending_wait,
            Some(PendingWaitSnapshot::Clock { deadline_ms: 750 }),
            "Wait 500 remains pending at tick {tick}"
        );
    }
    session.tick();
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        None,
        "Wait 500 deadline is 750 ms"
    );

    session
        .execute_action("Wait", &["1500"])
        .expect("Wait 1500");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Clock { deadline_ms: 3050 })
    );
    for _ in 0..22 {
        session.tick();
        assert!(session.game_snapshot().scripts.pending_wait.is_some());
    }
    session.tick();
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);

    session.execute_action("Wait", &["0"]).expect("Wait 0");
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    assert!(matches!(
        session.execute_action("Wait", &["abc"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("Wait", &[]),
        Err(SessionError::InvalidState(_))
    ));

    // Timer atoms are one-tick global flags at 100 ms per tick.
    let mut timers = make_session(&fixture, 1);
    timers.load_map("demo").expect("load demo");
    timers.advance_ticks(4);
    assert!(!timers.timer_atoms().onesec);
    timers.tick();
    assert!(timers.timer_atoms().halfsec);
    assert!(!timers.timer_atoms().fivesec);
    timers.advance_ticks(5);
    assert_eq!(timers.tick_count(), 10);
    assert!(timers.timer_atoms().tenthsec);
    assert!(timers.timer_atoms().halfsec);
    assert!(timers.timer_atoms().onesec);
    timers.tick();
    assert!(!timers.timer_atoms().onesec);
    timers.advance_ticks(39);
    assert_eq!(timers.tick_count(), 50);
    assert!(timers.timer_atoms().fivesec);
    assert!(timers.timer_atoms().onesec);
    timers.tick();
    assert!(!timers.timer_atoms().fivesec);

    // VIG poll order follows source/load order, not alphabetical name order.
    let fixture = Fixture::new();
    let mut ordered = make_session(&fixture, 2);
    ordered
        .load_script_source(
            "order.s",
            "VIG Zebra gg_go\n Message zebra\nEND\nVIG Alpha gg_go\n Message alpha\nEND\n",
        )
        .expect("load order script");
    ordered.set_flag("gg_go", 0);
    ordered.tick();
    let messages: Vec<&str> = ordered
        .events()
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Message { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(messages, vec!["zebra", "alpha"]);

    // Message-queue VIG dispatch and message consumption.
    let fixture = Fixture::new();
    let mut messaging = make_session(&fixture, 2);
    messaging
        .load_script_source("msg.s", "VIG OnPing MSG-iPING\n Add gg_got_ping\nEND\n")
        .expect("load msg script");
    messaging.post_message("iPING").expect("post message");
    messaging.tick();
    assert!(messaging.flag("gg_got_ping").is_some());
    assert!(messaging.dialogue().message_queue().is_empty());
}

#[test]
fn audio_commands_route_to_session_engine_and_isplaying_predicate() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 5);
    session.load_map("demo").expect("load demo");
    assert!(session.audio_wav_table().is_empty());

    session
        .execute_action("PlaySFX", &["x.wav"])
        .expect("PlaySFX");
    let snapshot = session.audio_snapshot();
    assert!(snapshot.sfx_slots.iter().any(|slot| slot.name == "x.wav"));
    assert!(snapshot.sfx_slots.iter().any(|slot| {
        slot.name == "x.wav" && slot.target == SfxTarget::Listener && slot.percent == 100
    }));

    session
        .load_script_source(
            "audio_probe.s",
            "VIG PlayingX ISPLAYING-x.wav\n Add gg_playing_x\nEND\n",
        )
        .expect("load audio probe");
    assert!(session.try_run_vig_now("PlayingX").expect("predicate"));
    assert!(session.flag("gg_playing_x").is_some());

    session
        .execute_action("PlayLoopSFXPosid", &["loop.wav", "pFIRE"])
        .expect("PlayLoopSFXPosid");
    session
        .execute_action("PlaySFXPerson", &["p.wav", "P"])
        .expect("PlaySFXPerson");
    session
        .execute_action("AttachLoopSFXArea", &["a.wav", "50", "area1"])
        .expect("AttachLoopSFXArea");
    let snapshot = session.audio_snapshot();
    assert!(snapshot.sfx_slots.iter().any(|slot| {
        slot.name == "loop.wav"
            && slot.looped
            && slot.target == SfxTarget::Posid("pFIRE".to_owned())
    }));
    assert!(
        snapshot.sfx_slots.iter().any(|slot| {
            slot.name == "p.wav" && slot.target == SfxTarget::Person("P".to_owned())
        })
    );
    assert!(snapshot.attached.iter().any(|entry| {
        entry.name == "a.wav"
            && entry.percent == 50
            && entry.looped
            && entry.target == SfxTarget::Area("area1".to_owned())
    }));

    session
        .execute_action("StopSFX", &["x.wav"])
        .expect("StopSFX");
    assert!(
        !session
            .try_run_vig_now("PlayingX")
            .expect("stopped predicate")
    );
    session
        .execute_action("StopSFX", &["a.wav"])
        .expect("Stop attached");
    assert!(session.audio_snapshot().attached.is_empty());

    session
        .execute_action("FadeSFX", &["loop.wav"])
        .expect("FadeSFX");
    session
        .execute_action("NextAreaSFXRandom", &[])
        .expect("NextAreaSFXRandom");
    assert!(session.audio_snapshot().next_area_sfx_random);

    session
        .execute_action("SamplesOff", &[])
        .expect("SamplesOff");
    assert!(session.audio_snapshot().samples_off);
    session
        .execute_action("PlaySFX", &["blocked.wav"])
        .expect("PlaySFX while samples off is accepted as no-op");
    assert!(
        !session
            .audio_snapshot()
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "blocked.wav")
    );
    session
        .execute_action("PlayMusic", &["theme.wav"])
        .expect("PlayMusic while samples off");
    assert_eq!(
        session
            .audio_snapshot()
            .music
            .as_ref()
            .map(|music| music.name.as_str()),
        Some("theme.wav")
    );
    session
        .execute_action("PlayLoopedMusic", &["loop_theme.wav"])
        .expect("PlayLoopedMusic");
    for _ in 0..8 {
        session.tick();
    }
    let music = session.audio_snapshot().music.expect("looped music");
    assert_eq!(music.name, "loop_theme.wav");
    assert!(music.looped);
    session
        .execute_action("PlayMusic", &["STOP!"])
        .expect("stop music");
    assert!(session.audio_snapshot().music.is_none());
    session.execute_action("SamplesOn", &[]).expect("SamplesOn");
    assert!(!session.audio_snapshot().samples_off);

    let snapshot = session.game_snapshot();
    assert!(snapshot.audio_events.iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStarted { name, .. } if name == "theme.wav"
    )));
    assert!(snapshot.audio_events.iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStopped {
            reason: opensoulbringer::audio::MusicStopReason::StopCommand,
            ..
        }
    )));

    assert!(matches!(
        session.execute_action("PlaySFX", &[]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("PlayMusic", &["a", "b"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("AttachSFX", &["a.wav", "999"]),
        Err(SessionError::InvalidState(_))
    ));
}

#[test]
fn presentation_commands_update_typed_state_and_blocking_waits() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 6);
    session.load_map("demo").expect("load demo");

    session
        .execute_action("CamCut", &["pos01"])
        .expect("CamCut");
    assert_eq!(
        session.presentation().camera.current_preset.as_deref(),
        Some("pos01")
    );
    session
        .execute_action("CamPan", &["pos02"])
        .expect("CamPan");
    assert!(session.presentation().camera.moving);
    session
        .execute_action("UUCameraComplete", &[])
        .expect("UUCameraComplete");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Camera)
    );
    session.tick();
    assert!(!session.presentation().camera.moving);
    assert_eq!(
        session.presentation().camera.current_preset.as_deref(),
        Some("pos02")
    );
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    session
        .execute_action("CamCentre", &["P"])
        .expect("CamCentre");
    assert_eq!(
        session.presentation().camera.centre_target.as_deref(),
        Some("P")
    );
    session
        .execute_action("SetCamMoveConstant", &["5"])
        .expect("SetCamMoveConstant");
    assert_eq!(session.presentation().camera.move_constant, Some(5));
    session
        .execute_action("SetCamMoveNormal", &[])
        .expect("SetCamMoveNormal");
    assert_eq!(session.presentation().camera.move_constant, None);
    session.execute_action("FreeCam", &[]).expect("FreeCam");
    assert_eq!(session.presentation().camera.mode, CameraMode::Free);
    session.execute_action("NormalCam", &[]).expect("NormalCam");
    assert_eq!(session.presentation().camera.mode, CameraMode::Normal);
    session
        .execute_action("CamNLock", &["90"])
        .expect("CamNLock");
    assert_eq!(session.presentation().camera.mode, CameraMode::Locked);
    assert_eq!(session.presentation().camera.lock_angle, Some(90));

    // UUDoorStill returns immediately when the door is not transitioning.
    session
        .execute_action("UUDoorStill", &["d1"])
        .expect("UUDoorStill");
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);

    // UUDoorStill blocks while the door is in an opening/closing/locking state.
    session
        .entities_mut()
        .door_by_map_name_mut("demo", "d1")
        .expect("door d1")
        .state = opensoulbringer::entity::DoorState::Opening;
    session
        .execute_action("UUDoorStill", &["d1"])
        .expect("UUDoorStill transition");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::DoorStill {
            door: "d1".to_owned()
        })
    );
    let mut guard = 0usize;
    while session.game_snapshot().scripts.pending_wait.is_some() && guard < 500 {
        session.tick();
        guard += 1;
    }
    assert!(guard < 500, "UUDoorStill did not resolve");
    assert!(!matches!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("door d1")
            .state,
        opensoulbringer::entity::DoorState::Closing
            | opensoulbringer::entity::DoorState::Opening
            | opensoulbringer::entity::DoorState::Locking
    ));
}

#[test]
fn capture_notifications_filters_controls_and_sequences() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 7);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "TARGET", 220, 282);
    spawn_character(&mut session, "SEQ", 240, 282);
    session
        .load_script_source(
            "callbacks.s",
            "VIG Callback FALSE\n Add gg_callback\nEND\nVIG ErivBrigand2Attack gg_BrigSeesPlayer && !gg_attack_done\n AddTo gg_attack_count 1\n Add gg_attack_done\nEND\n",
        )
        .expect("load callbacks");

    session
        .execute_action("Capture", &["P", "cM_POINT", "notify", "250", "Callback"])
        .expect("Capture notify");
    let capture = session
        .presentation()
        .last_capture
        .clone()
        .expect("capture");
    assert_eq!(capture.character, "P");
    assert_eq!(capture.animation, "cM_POINT");
    assert_eq!(capture.notifications.len(), 1);
    assert_eq!(capture.notifications[0].delay_ms, 250);
    assert_eq!(capture.notifications[0].vig, "Callback");
    assert_eq!(
        session.presentation().captures.get("p").map(String::as_str),
        Some("cM_POINT")
    );
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .and_then(|character| character.ai.animation.as_deref()),
        Some("cM_POINT")
    );
    session.tick();
    session.tick();
    assert!(session.flag("gg_callback").is_none());
    session.tick();
    assert!(session.flag("gg_callback").is_some());
    assert_eq!(
        session.presentation().fired_notifications,
        vec!["Callback".to_owned()]
    );
    assert!(session.presentation().scheduled_notifications.is_empty());

    session
        .execute_action(
            "Capture",
            &["P", "cM_SECOND", "Notifies", "1", "100", "Callback"],
        )
        .expect("Capture Notifies");
    assert_eq!(
        session
            .presentation()
            .last_capture
            .as_ref()
            .unwrap()
            .notifications
            .len(),
        1
    );
    session.tick();
    assert_eq!(session.presentation().fired_notifications.len(), 2);

    session
        .execute_action(
            "TDCapture",
            &[
                "P",
                "cM_RING_BELL2",
                "pRING_BELL",
                "120",
                "9",
                "notifies",
                "2",
                "100",
                "Callback",
                "200",
                "Callback",
            ],
        )
        .expect("TDCapture notifies");
    let capture = session
        .presentation()
        .last_capture
        .clone()
        .expect("td capture");
    assert_eq!(capture.position_id.as_deref(), Some("pRING_BELL"));
    assert_eq!(capture.notifications.len(), 2);

    assert!(matches!(
        session.execute_action("Capture", &["P"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("Capture", &["P", "anim", "notify", "bad", "Vig"]),
        Err(SessionError::InvalidState(_))
    ));

    session
        .execute_action("WaitUntilDamaged", &["TARGET"])
        .expect("WaitUntilDamaged");
    assert!(session.presentation().wait_until_damaged.contains("target"));
    session
        .execute_action("NormalDamage", &["TARGET", "5"])
        .expect("damage target");
    session.tick();
    assert!(session.presentation().wait_until_damaged.is_empty());

    session
        .entities_mut()
        .character_by_name_mut("TARGET")
        .expect("target")
        .position = WorldPosition::new(10_000, 10_000, 0);
    session.clear_sight_of_player("TARGET");
    session
        .execute_action("AddFilter", &["TARGET", "CompletesOnSightOfPlayer"])
        .expect("AddFilter");
    session
        .execute_action(
            "AddControl",
            &[
                "TARGET",
                "FILTER",
                "timeout",
                "3",
                "SetScriptFlagControl",
                "gg_BrigSeesPlayer",
            ],
        )
        .expect("AddControl Filter");
    assert_eq!(session.presentation().filters.len(), 1);
    assert!(session.presentation().filters[0].active);
    assert_eq!(session.presentation().filter_controls.len(), 1);
    assert_eq!(
        session.presentation().filter_controls[0].remaining_ticks,
        Some(30)
    );
    assert!(session.presentation().filter_controls[0].requires_sight_of_player);
    // The queued timeout action stays dormant until the sight filter completes:
    // wall-clock time alone must not set the brigand sight flag or start the VIG.
    for _ in 0..40 {
        session.tick();
    }
    assert!(session.presentation().filters[0].active);
    assert!(session.presentation().filter_controls[0].active);
    assert_eq!(
        session.presentation().filter_controls[0].remaining_ticks,
        Some(30)
    );
    assert!(session.flag("gg_BrigSeesPlayer").is_none());
    assert!(session.flag("gg_attack_count").is_none());
    assert!(session.notify_sight_of_player("TARGET"));
    assert!(session.presentation().filters[0].completed);
    assert!(session.presentation().filter_controls[0].completed);
    assert!(!session.presentation().filter_controls[0].requires_sight_of_player);
    assert_eq!(session.flag("gg_BrigSeesPlayer"), Some(0));
    session.tick();
    assert_eq!(session.flag("gg_attack_count"), Some(1));
    session.tick();
    assert_eq!(session.flag("gg_attack_count"), Some(1));
    assert!(session.flag("gg_attack_done").is_some());

    session.clear_sight_of_player("TARGET");
    session
        .execute_action("AddFilter", &["TARGET", "Timeout", "2"])
        .expect("AddFilter Timeout");
    let timeout_filter = session
        .presentation()
        .filters
        .last()
        .cloned()
        .expect("filter");
    assert_eq!(timeout_filter.remaining_ticks, Some(20));
    session
        .execute_action(
            "AddControl",
            &[
                "TARGET",
                "FILTER",
                "timeout",
                "1",
                "SetScriptFlagControl",
                "gg_timeout_flag",
            ],
        )
        .expect("AddControl Filter timeout");
    assert_eq!(
        session
            .presentation()
            .filter_controls
            .last()
            .unwrap()
            .remaining_ticks,
        Some(10)
    );
    for _ in 0..20 {
        session.tick();
    }
    assert!(!session.presentation().filters.last().unwrap().active);
    assert!(session.presentation().filters.last().unwrap().completed);
    assert_eq!(session.flag("gg_timeout_flag"), Some(0));

    session
        .execute_action("AddControl", &["SEQ", "Capture", "cM_A"])
        .expect("capture control 1");
    session
        .execute_action("AddControl", &["SEQ", "Capture", "cM_B"])
        .expect("capture control 2");
    session
        .execute_action("SequenceRandomlySelects", &["SEQ"])
        .expect("SequenceRandomlySelects");
    let sequence = session
        .presentation()
        .sequences
        .get("seq")
        .expect("sequence");
    assert_eq!(sequence.mode, SequenceMode::Random);
    assert_eq!(sequence.entries.len(), 2);
    assert!(sequence.selected.is_some());
    assert_eq!(sequence.activation_count, 1);

    session
        .execute_action("AddControl", &["SEQ", "Capture", "cM_C"])
        .expect("capture control 3");
    session
        .execute_action("SequenceLoops", &["SEQ"])
        .expect("SequenceLoops");
    let sequence = session
        .presentation()
        .sequences
        .get("seq")
        .expect("sequence");
    assert_eq!(sequence.mode, SequenceMode::Loop);
    assert_eq!(sequence.entries.len(), 1);
    assert_eq!(sequence.selected, Some(0));
    assert_eq!(sequence.activation_count, 2);
    assert_eq!(
        session
            .presentation()
            .captures
            .get("seq")
            .map(String::as_str),
        Some("cM_C")
    );
}

#[test]
fn scripted_cutscene_moves_and_animates_during_waits_and_captures() {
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
    let mut session = make_session(&fixture, 31);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "ALLIS", 150, 150);
    session
        .load_script_source(
            "cutscene.s",
            concat!(
                "VIG CutsceneProbe FALSE\n",
                " Add gg_step_move\n",
                " MoveC ALLIS pFAR\n",
                " UUComplete ALLIS\n",
                " Add gg_step_capture\n",
                " Capture ALLIS cM_TALK_AGREE1\n",
                " UUComplete ALLIS\n",
                " Add gg_cutscene_done\n",
                "END\n",
                "VIG CutsceneSayProbe FALSE\n",
                " MoveC P pFAR\n",
                " Say Hx0001\n",
                " Add gg_say_done\n",
                "END\n",
                "VIG CutsceneWaitProbe FALSE\n",
                " MoveC P pFAR\n",
                " Wait 200\n",
                " Add gg_wait_done\n",
                "END\n",
            ),
        )
        .expect("load cutscene probe script");

    let character_position = |session: &GameSession, name: &str| {
        let character = session
            .entities()
            .find_character_by_name(name)
            .expect("character exists");
        (character.position.x, character.position.y)
    };

    // MoveC + UUComplete keeps the actor moving while the script job waits and
    // its walk clip advances frames.
    session
        .run_vig_now("CutsceneProbe")
        .expect("run cutscene probe");
    assert!(session.flag("gg_step_move").is_some());
    assert!(session.dialogue().has_pending_control("ALLIS"));
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Character {
            char_id: "ALLIS".to_owned(),
            timeout_ticks: None,
        })
    );
    assert!(session.game_snapshot().scripts.pending_job.is_some());
    let start_position = character_position(&session, "ALLIS");

    session.tick();
    let tick_one_position = character_position(&session, "ALLIS");
    assert_ne!(
        tick_one_position, start_position,
        "MoveC advances while UUComplete is pending"
    );
    assert!(session.dialogue().has_pending_control("ALLIS"));
    assert!(session.flag("gg_step_capture").is_none());
    let walk_one = session
        .character_animation("ALLIS")
        .expect("walk animation");
    assert!(matches!(
        walk_one.kind,
        AnimationClipKind::Walk | AnimationClipKind::Run
    ));
    assert!(walk_one.moving);

    session.tick();
    let tick_two_position = character_position(&session, "ALLIS");
    assert_ne!(
        tick_two_position, tick_one_position,
        "MoveC keeps advancing during the pending script wait"
    );
    assert!(session.dialogue().has_pending_control("ALLIS"));
    assert!(session.flag("gg_step_capture").is_none());
    let walk_two = session
        .character_animation("ALLIS")
        .expect("walk animation");
    assert!(matches!(
        walk_two.kind,
        AnimationClipKind::Walk | AnimationClipKind::Run
    ));
    assert_ne!(
        walk_two.frame_index, walk_one.frame_index,
        "walk animation frames advance across ticks"
    );

    // Arrival completes the controller and releases UUComplete, but the script
    // still resumes on the next tick. Source scripted MoveC walk speed is 2000
    // units/s = 200 units per 100 ms tick, so the ~432-unit trip after the
    // arrival radius spans three ticks rather than teleporting.
    assert!(
        session.player_input_locked(),
        "scripted MoveC locks player input while ALLIS moves"
    );
    let mut arrival_ticks = 2usize;
    let mut last_position = tick_two_position;
    while session.dialogue().has_pending_control("ALLIS") && arrival_ticks < 32 {
        session.tick();
        arrival_ticks += 1;
        let current = character_position(&session, "ALLIS");
        assert_ne!(
            current, last_position,
            "MoveC must keep advancing toward pFAR on tick {arrival_ticks}"
        );
        last_position = current;
    }
    assert!(
        arrival_ticks >= 3,
        "scripted walk speed must not teleport across the map in {arrival_ticks} ticks"
    );
    assert!(!session.dialogue().has_pending_control("ALLIS"));
    assert!(session.flag("gg_step_capture").is_none());
    assert!(session.game_snapshot().scripts.pending_job.is_some());
    let arrived = character_position(&session, "ALLIS");
    let arrived_dx = i32::from(arrived.0) - 650;
    let arrived_dy = i32::from(arrived.1) - 150;
    assert!(
        arrived_dx * arrived_dx + arrived_dy * arrived_dy <= 70 * 70,
        "MoveC stops within arrival radius of pFAR"
    );

    // Capture starts after UUComplete and holds a multi-frame pose across its
    // default 10-tick duration while UUComplete remains pending.
    session.tick();
    assert!(session.flag("gg_step_capture").is_some());
    assert!(session.flag("gg_cutscene_done").is_none());
    assert!(session.dialogue().has_pending_control("ALLIS"));
    let capture_start = session
        .character_animation("ALLIS")
        .expect("capture animation");
    assert_eq!(capture_start.kind, AnimationClipKind::Capture);
    assert_eq!(capture_start.pose.as_deref(), Some("cM_TALK_AGREE1"));
    assert_eq!(capture_start.frame_index, 0);
    assert_eq!(capture_start.capture_remaining_ms, Some(1000));
    for expected_frame in 1..=9u32 {
        session.tick();
        assert!(session.flag("gg_cutscene_done").is_none());
        assert!(session.dialogue().has_pending_control("ALLIS"));
        let frame = session.character_animation("ALLIS").expect("capture frame");
        assert_eq!(frame.kind, AnimationClipKind::Capture);
        assert_eq!(frame.frame_index, expected_frame);
        assert_eq!(frame.pose.as_deref(), Some("cM_TALK_AGREE1"));
        assert_eq!(
            session
                .entities()
                .find_character_by_name("ALLIS")
                .and_then(|character| character.ai.animation.as_deref()),
            Some("cM_TALK_AGREE1")
        );
    }

    // Capture expiry clears entity.ai.animation, completes UUComplete, and
    // leaves the last-capture map intact; the script finishes on the next tick.
    session.tick();
    assert!(session.flag("gg_cutscene_done").is_none());
    assert!(!session.dialogue().has_pending_control("ALLIS"));
    assert!(!session.presentation().active_captures.contains_key("allis"));
    assert_eq!(
        session
            .presentation()
            .captures
            .get("allis")
            .map(String::as_str),
        Some("cM_TALK_AGREE1")
    );
    assert_eq!(
        session
            .entities()
            .find_character_by_name("ALLIS")
            .and_then(|character| character.ai.animation.as_deref()),
        None
    );
    let expired = session
        .character_animation("ALLIS")
        .expect("expired animation");
    assert_eq!(expired.kind, AnimationClipKind::Idle);
    assert_eq!(expired.pose, None);
    assert_eq!(expired.capture_remaining_ms, None);
    session.tick();
    assert!(session.flag("gg_cutscene_done").is_some());
    assert!(session.game_snapshot().scripts.pending_job.is_none());

    // MoveC keeps moving through a blocking Say wait.
    session
        .execute_action("MoveC_1tel", &["P", "DM_hut_in", "pSTART", "run"])
        .expect("place P at pSTART");
    assert_eq!(character_position(&session, "P"), (150, 150));
    session
        .run_vig_now("CutsceneSayProbe")
        .expect("run say probe");
    assert!(session.dialogue().is_speaking());
    let mut moved_during_speech = 0usize;
    let mut last_position = character_position(&session, "P");
    for _ in 0..30 {
        if session.flag("gg_say_done").is_some() {
            break;
        }
        let speaking = session.dialogue().is_speaking();
        session.tick();
        let current = character_position(&session, "P");
        if speaking && current != last_position {
            moved_during_speech += 1;
        }
        last_position = current;
    }
    assert!(
        moved_during_speech >= 2,
        "MoveC must move during Say, moved {moved_during_speech} ticks"
    );
    assert!(session.flag("gg_say_done").is_some());
    assert!(session.game_snapshot().scripts.pending_job.is_none());

    // MoveC keeps moving during a clock Wait.
    session
        .execute_action("MoveC_1tel", &["P", "DM_hut_in", "pSTART", "run"])
        .expect("place P at pSTART again");
    session
        .run_vig_now("CutsceneWaitProbe")
        .expect("run wait probe");
    assert!(matches!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Clock { .. })
    ));
    let mut moved_during_wait = 0usize;
    let mut last_position = character_position(&session, "P");
    for _ in 0..30 {
        if session.flag("gg_wait_done").is_some() {
            break;
        }
        let waiting_on_clock = matches!(
            session.game_snapshot().scripts.pending_wait,
            Some(PendingWaitSnapshot::Clock { .. })
        );
        session.tick();
        let current = character_position(&session, "P");
        if waiting_on_clock && current != last_position {
            moved_during_wait += 1;
        }
        last_position = current;
    }
    assert!(
        moved_during_wait >= 2,
        "MoveC must move during Wait, moved {moved_during_wait} ticks"
    );
    assert!(session.flag("gg_wait_done").is_some());
    assert!(session.game_snapshot().scripts.pending_job.is_none());
    assert_eq!(session.script_errors(), &[]);
}

#[test]
fn map_hooks_auto_run_in_order_and_load_unload_modify_script_table() {
    let fixture = Fixture::new();
    fixture.write_text(
        "data/script/demo.s",
        "SETUP\n Add gg_order_setup\nEND\nVIG EnteringMap FALSE\n IF gg_order_setup\n  Add gg_order_enter\n ENDIF\n Add gg_enter_ran\nEND\nVIG TempSetup FALSE\n IF gg_order_enter\n  Add gg_order_temp\n ENDIF\n Add gg_temp_ran\nEND\n",
    );
    let mut session = make_session(&fixture, 8);
    session.load_map("demo").expect("load demo");
    assert_eq!(
        session.presentation().map_hook_runs,
        vec!["EnteringMap".to_owned(), "TempSetup".to_owned()]
    );
    assert!(session.flag("gg_order_setup").is_some());
    assert!(session.flag("gg_order_enter").is_some());
    assert!(session.flag("gg_order_temp").is_some());
    assert!(session.flag("gg_enter_ran").is_some());
    assert!(session.flag("gg_temp_ran").is_some());
    assert!(
        session
            .presentation()
            .hook_history
            .ends_with(&["EnteringMap".to_owned(), "TempSetup".to_owned()])
    );

    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 9);
    session
        .load_script_source("a.s", "VIG Shared FALSE\n Add gg_from_a\nEND\n")
        .expect("load a");
    session
        .load_script_source("b.s", "VIG Shared FALSE\n Add gg_from_b\nEND\n")
        .expect("load b");
    session.run_vig_now("Shared").expect("run shared b");
    assert!(session.flag("gg_from_b").is_some());
    assert!(session.flag("gg_from_a").is_none());
    session
        .execute_action("UnloadScript", &["b.s"])
        .expect("unload b");
    session.remove_flag("gg_from_b");
    session.run_vig_now("Shared").expect("run shared a");
    assert!(session.flag("gg_from_a").is_some());
    assert!(session.flag("gg_from_b").is_none());
    session
        .execute_action("LoadScript", &["b.s"])
        .expect("load b again");
    session.remove_flag("gg_from_a");
    session.run_vig_now("Shared").expect("run shared b again");
    assert!(session.flag("gg_from_b").is_some());
    assert!(session.flag("gg_from_a").is_none());
    assert!(matches!(
        session.execute_action("LoadScript", &["missing.s"]),
        Err(SessionError::MissingScript { .. })
    ));
    assert!(matches!(
        session.execute_action("UnloadScript", &["missing.s"]),
        Err(SessionError::MissingScript { .. })
    ));
    session.set_flag("gg_a", 1);
    session.set_flag("gg_b", 2);
    assert_eq!(session.flag("gg_a"), Some(1));
    assert_eq!(session.flag("gg_b"), Some(2));
}

#[test]
fn invalid_presentation_arguments_remain_explicit_errors() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 10);
    session.load_map("demo").expect("load demo");

    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("Fade", vec!["100"]),
        ("UUFade", vec!["extra"]),
        ("CueSnow", vec!["bad", "5"]),
        ("SetWeather", vec!["0", "0", "0"]),
        ("SetLiquid", vec!["ALL", "bad", "20", "5"]),
        ("AddBigFire", vec!["10"]),
        ("Capture", vec!["P"]),
        ("TDCapture", vec!["P"]),
        ("AddControl", vec!["P"]),
        ("AddFilter", vec!["P"]),
        ("QLAdd", vec![]),
        ("QLRemove", vec![]),
        ("QLDelete", vec![]),
        ("ShopPanel", vec!["SHOP", "100", "65", "KEEPER"]),
        ("SetPCModel", vec![]),
        ("MoveC_1tel", vec!["P", "MAP"]),
        ("SequenceLoops", vec![]),
        ("SequenceRandomlySelects", vec!["A", "B"]),
    ];
    for (command, args) in cases {
        let result = session.execute_action(command, &args);
        assert!(
            matches!(result, Err(SessionError::InvalidState(_))),
            "{command} {args:?} must return an explicit error, got {result:?}"
        );
    }
    assert_eq!(session.script_errors(), &[]);
    // Timer atoms type is still constructible for callers.
    let atoms = TimerAtoms::for_tick(600);
    assert!(atoms.onemin);
}

#[test]
fn scripted_cutscene_skip_fast_forwards_sequence_cleans_up_and_resumes_play() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
        ),
    );
    let script = concat!(
        "VIG CutsceneSkipProbe FALSE\n",
        " Add gg_skip_started\n",
        " MoveC ALLIS pFAR\n",
        " UUComplete ALLIS\n",
        " Capture ALLIS cM_TALK_AGREE1 notify 500 Callback\n",
        " UUComplete ALLIS\n",
        " Add gg_skip_done\n",
        "END\n",
        "VIG Callback FALSE\n",
        " Add gg_skip_callback_fired\n",
        "END\n",
        "VIG AfterSkip gg_after_skip\n",
        " Add gg_resumed_after_skip\n",
        "END\n",
    );

    let run = || -> (GameSnapshot, (u16, u16), bool) {
        let mut session = make_session(&fixture, 77);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "ALLIS", 150, 150);
        session
            .load_script_source("cutscene_skip.s", script)
            .expect("load skip script");
        session.set_flag("gg_after_skip", 0);
        session.run_vig_now("CutsceneSkipProbe").expect("run probe");
        session.tick();
        assert!(
            session.dialogue().has_pending_control("ALLIS"),
            "scripted move must be waiting before skip"
        );
        session
            .execute_action(
                "Capture",
                &["ALLIS", "cM_SKIP", "notify", "500", "Callback"],
            )
            .expect("capture with notification");
        assert!(!session.presentation().scheduled_notifications.is_empty());
        assert!(session.cutscene_active());
        assert!(
            session.skip_cutscene(),
            "skip must fast-forward the active sequence"
        );

        assert!(session.game_snapshot().scripts.pending_job.is_none());
        assert!(session.game_snapshot().scripts.pending_wait.is_none());
        assert!(!session.dialogue().has_pending_control("ALLIS"));
        assert!(session.presentation().active_captures.is_empty());
        assert!(session.presentation().scheduled_notifications.is_empty());
        assert_eq!(
            session
                .entities()
                .find_character_by_name("ALLIS")
                .and_then(|character| character.ai.animation.as_deref()),
            None
        );
        let stopped = session
            .entities()
            .find_character_by_name("ALLIS")
            .expect("ALLIS")
            .position;
        let stopped = (stopped.x, stopped.y);
        assert_eq!(
            stopped,
            (650, 150),
            "skip must snap MoveC to the named destination center"
        );
        for _ in 0..8 {
            session.tick();
        }
        let after = session
            .entities()
            .find_character_by_name("ALLIS")
            .expect("ALLIS")
            .position;
        assert_eq!(
            (after.x, after.y),
            stopped,
            "skip stops scripted movement at its destination"
        );
        assert!(
            session.flag("gg_skip_done").is_some(),
            "remaining script commands after skip must run"
        );
        assert!(
            session.flag("gg_skip_callback_fired").is_some(),
            "queued capture notifications must fire during skip"
        );
        assert!(
            session.flag("gg_resumed_after_skip").is_some(),
            "VIG polling must resume after skip"
        );
        assert_eq!(session.script_errors(), &[]);
        assert!(!session.cutscene_active());
        assert!(!session.skip_cutscene(), "nothing remains to skip");
        (session.game_snapshot(), stopped, true)
    };

    let first = run();
    let second = run();
    assert_eq!(first.0, second.0, "skip path replay must be deterministic");
    assert_eq!(first.1, second.1);
    assert!(first.2 && second.2);
}

#[allow(clippy::too_many_arguments)]
fn skip_obj_line(id: &str, class: u16, value: i32, durability: i32, max_stack: u8) -> String {
    let mut tokens = vec!["0".to_owned(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = "1".to_owned();
    tokens[2] = "na0001".to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("icon_{id}");
    tokens[9] = format!("model_{id}");
    tokens[10] = "dei001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = "1".to_owned();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[30] = "1".to_owned();
    tokens[31] = "25".to_owned();
    tokens[121] = "10".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

#[test]
fn skip_cutscene_fast_forwards_all_effects_waits_callbacks_and_cleans_up() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "118,118,0.0,64,64\r\npNEAR\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
            "200,450,0.0,64,64\r\npPLACE\r\nNULL\r\n",
            "400,400,0.5,64,64\r\npTEL\r\nNULL\r\n",
        ),
    );
    fixture.write_text("data/obj.dat", &skip_obj_line("token", 0, 10, 100, 10));
    let script = concat!(
        "VIG CutsceneSkipFull FALSE\n",
        " Add gg_started\n",
        " Set gg_value 5\n",
        " AddTo gg_value 2\n",
        " Set gg_callbacks 0\n",
        " Set gg_bump_total 0\n",
        " Set gg_loop_count 0\n",
        " Widescreen TRUE\n",
        " PlayerControl off\n",
        " HideMouse\n",
        " PhotoOn\n",
        " SetInsideLightRadius 1536 0\n",
        " SetOutsideLightRadius 1024 0\n",
        " MoveC ALLIS pFAR\n",
        " UUComplete ALLIS\n",
        " Capture ALLIS cM_TALK_AGREE1 notifies 3 50 Callback 100 Callback 150 Callback\n",
        " UUComplete ALLIS\n",
        " WHILE gg_callbacks < 3\n",
        "   Wait 25\n",
        " ENDWHILE\n",
        " Add gg_callback_loop_done\n",
        " PlaceC BOB pPLACE\n",
        " MoveC_1tel P DM_hut_in pTEL run\n",
        " LookAtTurn ALLIS P\n",
        " UUComplete ALLIS\n",
        " AwardOb P token Token 1\n",
        " Gold+ P 5\n",
        " Gold- P 2\n",
        " Set xp_skip 10\n",
        " AwardEP xp_skip\n",
        " QLAdd ql_skip qlt_skip qlb_skip\n",
        " QLRemove ql_skip\n",
        " QLAdd ql_del qlt_del qlb_del\n",
        " QLDelete ql_del\n",
        " Fade 100 5\n",
        " UUFade\n",
        " Fade 0 5\n",
        " CamCut pos01\n",
        " CamPan pos02\n",
        " UUCameraComplete\n",
        " RdoorClosed d1\n",
        " UUDoorStill d1\n",
        " Say as0001\n",
        " UUSay\n",
        " ResetChoice\n",
        " WHILE !MenuExit\n",
        "   ClearChoices\n",
        "   AddChoice 1 tx0001\n",
        "   AddChoice 0 tx0003\n",
        "   GetChoice P\n",
        "   SWITCH CHOICE\n",
        "     CASE 1\n",
        "       Add gg_wrong_branch\n",
        "     CASE 0\n",
        "       Add gg_choice_exit\n",
        "   ENDSWITCH\n",
        " ENDWHILE\n",
        " WHILE gg_loop_count < 4\n",
        "   AddTo gg_loop_count 1\n",
        "   RunS BumpLoop\n",
        "   Wait 1\n",
        " ENDWHILE\n",
        " RunS SubEffect\n",
        " AddControl P SetScriptFlagControl gg_trigger\n",
        " Capture BOB cM_POINT notify 200 Callback\n",
        " WHILE !CC-BOB\n",
        "   Wait 25\n",
        " ENDWHILE\n",
        " NormalCam\n",
        " RestoreInsideLightRadius 0\n",
        " RestoreOutsideLightRadius 0\n",
        " Widescreen FALSE\n",
        " PlayerControl on\n",
        " ShowMouse\n",
        " PhotoOff\n",
        " Set gg_finished 1\n",
        "END\n",
        "VIG Callback FALSE\n",
        " AddTo gg_callbacks 1\n",
        "END\n",
        "VIG BumpLoop FALSE\n",
        " AddTo gg_bump_total 1\n",
        "END\n",
        "VIG SubEffect FALSE\n",
        " Add gg_sub_ran\n",
        "END\n",
    );

    let run = || -> (GameSnapshot, Vec<SessionEvent>) {
        let mut session = make_session(&fixture, 134);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "ALLIS", 150, 150);
        spawn_character(&mut session, "BOB", 150, 150);
        session
            .load_script_source("cutscene_skip_full.s", script)
            .expect("load skip script");
        session
            .run_vig_now("CutsceneSkipFull")
            .expect("run skip script");

        // Partial state while the cutscene is suspended at the first UUComplete.
        assert!(session.flag("gg_started").is_some());
        assert_eq!(session.flag("gg_value"), Some(7));
        assert_eq!(session.flag("gg_callbacks"), Some(0));
        assert!(session.dialogue().widescreen());
        assert!(!session.dialogue().player_control());
        assert!(session.presentation().ui_toggles.photo_mode);
        assert!(!session.presentation().ui_toggles.mouse_visible);
        assert_eq!(session.presentation().light_radii.inside_value, Some(1536));
        assert_eq!(session.presentation().light_radii.outside_value, Some(1024));
        assert!(session.game_snapshot().scripts.pending_job.is_some());
        assert_eq!(
            session.game_snapshot().scripts.pending_wait,
            Some(PendingWaitSnapshot::Character {
                char_id: "ALLIS".to_owned(),
                timeout_ticks: None,
            })
        );
        assert!(session.dialogue().has_pending_control("ALLIS"));
        assert!(session.presentation().active_captures.is_empty());
        assert_eq!(
            (
                session
                    .entities()
                    .find_character_by_name("ALLIS")
                    .unwrap()
                    .position
                    .x,
                session
                    .entities()
                    .find_character_by_name("ALLIS")
                    .unwrap()
                    .position
                    .y,
            ),
            (150, 150),
            "ALLIS has not moved before skip"
        );

        assert!(session.skip_cutscene(), "skip fast-forwards the cutscene");
        assert_eq!(session.script_errors(), &[]);

        // Remaining flag/control commands ran exactly once.
        assert_eq!(session.flag("gg_value"), Some(7));
        assert_eq!(session.flag("gg_finished"), Some(1));
        assert_eq!(session.flag("gg_callbacks"), Some(4));
        assert!(session.flag("gg_callback_loop_done").is_some());
        assert!(session.flag("gg_choice_exit").is_some());
        assert!(session.flag("gg_wrong_branch").is_none());
        assert_eq!(session.flag("gg_loop_count"), Some(4));
        assert_eq!(session.flag("gg_bump_total"), Some(4));
        assert!(session.flag("gg_sub_ran").is_some());
        assert_eq!(session.flag("gg_trigger"), Some(0));

        // Actor transforms: MoveC destination, MoveC_1tel, PlaceC, LookAt.
        let allis = session
            .entities()
            .find_character_by_name("ALLIS")
            .expect("ALLIS");
        assert_eq!((allis.position.x, allis.position.y), (650, 150));
        let expected_facing = opensoulbringer::ai::angle_to(
            opensoulbringer::ai::WorldPoint::new(650.0, 150.0),
            opensoulbringer::ai::WorldPoint::new(432.0, 432.0),
        );
        assert!(
            opensoulbringer::ai::normalize_angle(allis.facing - expected_facing).abs() < 1e-3,
            "LookAtTurn must face P's final position: {} vs {expected_facing}",
            allis.facing
        );
        let bob = session
            .entities()
            .find_character_by_name("BOB")
            .expect("BOB");
        assert_eq!((bob.position.x, bob.position.y), (232, 482));
        let player = session.entities().find_character_by_name("P").expect("P");
        assert_eq!((player.position.x, player.position.y), (432, 432));
        assert!(
            opensoulbringer::ai::normalize_angle(player.facing - 0.5).abs() < 1e-3,
            "MoveC_1tel must apply the named point facing"
        );
        let teleport_move = session
            .presentation()
            .teleports
            .moves
            .last()
            .expect("MoveC_1tel record");
        assert_eq!(teleport_move.character, "P");
        assert_eq!(teleport_move.teleport, "DM_hut_in");
        assert_eq!(teleport_move.posid, "pTEL");
        assert!(teleport_move.applied);

        // Items, gold, EP, quest log.
        let inventory = session.character_inventory("P").expect("P inventory");
        assert_eq!(inventory.gold, 3);
        assert_eq!(
            inventory
                .backpack
                .count_item_recursive(session.items(), session.item_db(), "token")
                .expect("count token"),
            1
        );
        assert_eq!(player.gold, 3);
        assert_eq!(player.ep, 10);
        assert!(
            session
                .quest_log()
                .get("ql_skip")
                .is_some_and(|entry| entry.is_completed())
        );
        assert!(session.quest_log().get("ql_del").is_none());
        assert_eq!(session.quest_log().len(), 1);

        // Fade/camera completed, door transition settled, callback VIGs ran.
        assert_eq!(
            session.game_snapshot().presentation.fade.target,
            0,
            "script fade ran before cleanup"
        );
        assert!(!session.presentation().camera.moving);
        assert_eq!(
            session
                .entities()
                .door_by_map_name("demo", "d1")
                .expect("door d1")
                .state,
            opensoulbringer::entity::DoorState::Closed
        );
        assert!(session.pending_events().iter().any(|event| matches!(
            event,
            SessionEvent::DoorTransition {
                name,
                state: opensoulbringer::entity::DoorState::Closed,
                ..
            } if name == "d1"
        )));
        assert!(session.presentation().active_captures.is_empty());
        assert!(session.presentation().scheduled_notifications.is_empty());
        assert_eq!(
            session
                .presentation()
                .fired_notifications
                .iter()
                .filter(|name| name.eq_ignore_ascii_case("Callback"))
                .count(),
            4
        );
        assert_eq!(
            session.vig_trigger_counts().get("callback").copied(),
            Some(4)
        );
        assert_eq!(
            session
                .presentation()
                .captures
                .get("bob")
                .map(String::as_str),
            Some("cM_POINT")
        );
        assert_eq!(
            session
                .presentation()
                .last_capture
                .as_ref()
                .map(|record| record.character.as_str()),
            Some("BOB")
        );

        // Cutscene presentation/control cleanup and resumed play state.
        assert_eq!(session.dialogue().last_choice(), 0);
        assert!(!session.dialogue().menu_active());
        assert!(!session.dialogue().is_speaking());
        assert_eq!(session.dialogue().choice_count(), 0);
        assert!(!session.dialogue().skip_flag());
        assert!(!session.dialogue().abort_flag());
        assert!(!session.cutscene_active());
        assert!(session.game_snapshot().scripts.pending_job.is_none());
        assert!(session.game_snapshot().scripts.pending_wait.is_none());
        assert!(session.dialogue().pending_control_names().is_empty());
        assert_eq!(session.presentation().light_radii.inside_value, None);
        assert_eq!(session.presentation().light_radii.outside_value, None);
        assert_eq!(
            session.presentation().light_radii.inside_restore_count,
            1,
            "script restore commands ran during fast-forward"
        );
        assert!(session.dialogue().player_control());
        assert!(!session.dialogue().widescreen());
        assert!(!session.player_input_locked());
        assert!(!session.presentation().ui_toggles.photo_mode);
        assert!(session.presentation().ui_toggles.mouse_visible);
        assert_eq!(session.presentation().camera.mode, CameraMode::Normal);
        assert!(!session.presentation().camera.moving);
        assert_eq!(session.presentation().fade.level, 0);
        assert!(!session.presentation().fade.active);
        for name in ["P", "ALLIS", "BOB"] {
            assert!(
                session
                    .ai()
                    .actor_by_name(name)
                    .is_none_or(|actor| actor.is_idle()),
                "{name} must have no lingering scripted controller"
            );
            assert_eq!(
                session
                    .entities()
                    .find_character_by_name(name)
                    .and_then(|character| character.ai.animation.as_deref()),
                None
            );
        }
        assert!(!session.skip_cutscene(), "nothing remains to skip");

        // One normal tick must leave the fast-forwarded result stable.
        session.tick();
        assert_eq!(session.script_errors(), &[]);
        assert!(!session.cutscene_active());
        (session.game_snapshot(), session.events().to_vec())
    };

    let first = run();
    let second = run();
    assert_eq!(first, second, "skip fast-forward must be deterministic");
}

#[test]
fn skip_cutscene_finishes_preexisting_capture_and_movement_wait() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
        ),
    );
    let script = concat!(
        "VIG PreexistingSkip FALSE\n",
        " Add gg_pre_start\n",
        " Widescreen TRUE\n",
        " MoveC ALLIS pFAR\n",
        " Capture ALLIS cM_PRE notify 100 Callback\n",
        " UUComplete ALLIS\n",
        " WHILE !CC-ALLIS\n",
        "   Wait 25\n",
        " ENDWHILE\n",
        " Widescreen FALSE\n",
        " Add gg_pre_done\n",
        "END\n",
        "VIG Callback FALSE\n",
        " AddTo gg_pre_callbacks 1\n",
        "END\n",
    );
    let mut session = make_session(&fixture, 135);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "ALLIS", 150, 150);
    session
        .load_script_source("cutscene_pre.s", script)
        .expect("load pre script");
    session
        .run_vig_now("PreexistingSkip")
        .expect("run pre script");
    // Suspended on UUComplete ALLIS while the MoveC controller and capture
    // timer are active.
    assert!(session.dialogue().has_pending_control("ALLIS"));
    assert!(session.presentation().active_captures.contains_key("allis"));
    assert!(
        session
            .ai()
            .actor_by_name("ALLIS")
            .is_some_and(|actor| !actor.is_idle())
    );

    assert!(session.skip_cutscene());
    assert_eq!(session.script_errors(), &[]);
    assert_eq!(session.flag("gg_pre_callbacks"), Some(1));
    assert!(session.flag("gg_pre_done").is_some());
    assert!(session.presentation().active_captures.is_empty());
    assert!(session.presentation().scheduled_notifications.is_empty());
    assert!(!session.dialogue().has_pending_control("ALLIS"));
    let allis = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS");
    assert_eq!((allis.position.x, allis.position.y), (650, 150));
    assert!(
        session
            .ai()
            .actor_by_name("ALLIS")
            .is_some_and(|actor| actor.is_idle())
    );
    assert!(!session.skip_cutscene());
}

#[test]
fn skip_cutscene_bounds_waiting_loop_and_leaves_no_pending_state() {
    let fixture = Fixture::new();
    let mut config = SessionConfig::new(&fixture.root).with_seed(136);
    config.script.max_loop_iterations = 8;
    let mut session = GameSession::new(config).expect("session");
    session.load_map("demo").expect("load demo");
    let script = concat!(
        "VIG SpinSkip FALSE\n",
        " Widescreen TRUE\n",
        " Add gg_spin_started\n",
        " WHILE !gg_never_set\n",
        "   Wait 1\n",
        " ENDWHILE\n",
        " Add gg_spin_after\n",
        "END\n",
    );
    session
        .load_script_source("spin_skip.s", script)
        .expect("load spin script");
    session.run_vig_now("SpinSkip").expect("run spin script");
    assert!(session.flag("gg_spin_started").is_some());
    assert!(session.game_snapshot().scripts.pending_job.is_some());
    assert!(session.skip_cutscene(), "bounded skip still completes");
    assert!(session.flag("gg_spin_after").is_some());
    assert!(
        session.last_skip_cutscene_incomplete(),
        "truncated loop must not report clean completion"
    );
    assert!(session.script_errors().iter().any(|error| {
        error
            .message
            .contains("loop iteration limit truncated WHILE loop")
    }));
    assert!(
        !session.dialogue().widescreen(),
        "incomplete skip cleans lock"
    );
    assert!(session.game_snapshot().scripts.pending_job.is_none());
    assert!(session.game_snapshot().scripts.pending_wait.is_none());
    assert!(!session.cutscene_active());
    assert!(!session.skip_cutscene());
}

#[test]
fn skip_cutscene_preserves_intentional_final_state_and_persistent_controller() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
        ),
    );
    let script = concat!(
        "VIG FinalState FALSE\n",
        " Widescreen TRUE\n",
        " PhotoOn\n",
        " Fade 100 10\n",
        " CamCut pos01\n",
        " Follow ALLIS P 400\n",
        " Wait 5\n",
        "END\n",
    );
    let mut session = make_session(&fixture, 140);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "ALLIS", 150, 150);
    session
        .load_script_source("final_state.s", script)
        .expect("load final state script");
    session
        .run_vig_now("FinalState")
        .expect("run final state script");
    assert!(session.skip_cutscene());
    assert!(!session.last_skip_cutscene_incomplete());
    assert_eq!(session.script_errors(), &[]);
    assert!(
        session.dialogue().widescreen(),
        "intentional Widescreen TRUE stays"
    );
    assert!(session.presentation().ui_toggles.photo_mode);
    assert_eq!(session.presentation().fade.target, 100);
    assert_eq!(session.presentation().fade.level, 100);
    assert!(!session.presentation().fade.active);
    assert_eq!(
        session.presentation().camera.current_preset.as_deref(),
        Some("pos01")
    );
    let actor = session.ai().actor_by_name("ALLIS").expect("ALLIS actor");
    assert!(
        actor.controllers.iter().any(|controller| matches!(
            controller.kind,
            opensoulbringer::ai::ControllerKind::Follow(_)
        )),
        "persistent Follow controller set at script end must remain"
    );
}

#[test]
fn skip_cutscene_preserves_blocked_move_and_move_facing_rules() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
            "618,118,1.25,64,64\r\npDIR\r\nNULL\r\n",
            "352,352,0.0,64,64\r\npBLOCKED\r\nNULL\r\n",
        ),
    );
    let script = concat!(
        "VIG BlockedMove FALSE\n",
        " MoveC ALLIS pBLOCKED\n",
        " UUComplete ALLIS\n",
        " Wait 5\n",
        "END\n",
        "VIG MoveFacing FALSE\n",
        " MoveC ALLIS pFAR\n",
        " UUComplete ALLIS\n",
        " Wait 5\n",
        "END\n",
        "VIG MoveDirFacing FALSE\n",
        " MoveCDir ALLIS pDIR\n",
        " UUComplete ALLIS\n",
        " Wait 5\n",
        "END\n",
    );
    let run = |vig: &str| -> (u16, u16, f32) {
        let mut session = make_session(&fixture, 141);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "ALLIS", 150, 150);
        session
            .load_script_source("facing.s", script)
            .expect("load facing script");
        // Start each VIG suspended on its Wait by removing UUComplete wait via
        // immediate run: MoveC installs, UUComplete yields, then skip resumes.
        session.run_vig_now(vig).expect("run vig");
        assert!(session.skip_cutscene());
        assert_eq!(session.script_errors(), &[]);
        let character = session
            .entities()
            .find_character_by_name("ALLIS")
            .expect("ALLIS");
        (character.position.x, character.position.y, character.facing)
    };
    let blocked = run("BlockedMove");
    assert_eq!(
        (blocked.0, blocked.1),
        (150, 150),
        "blocked MoveC must complete at its reachable start position"
    );
    let moved = run("MoveFacing");
    assert_eq!((moved.0, moved.1), (650, 150));
    let expected = opensoulbringer::ai::angle_to(
        opensoulbringer::ai::WorldPoint::new(150.0, 150.0),
        opensoulbringer::ai::WorldPoint::new(650.0, 150.0),
    );
    assert!(
        opensoulbringer::ai::normalize_angle(moved.2 - expected).abs() < 1e-3,
        "MoveC snap keeps movement facing: {} vs {expected}",
        moved.2
    );
    let directed = run("MoveDirFacing");
    assert_eq!((directed.0, directed.1), (650, 150));
    assert!(
        opensoulbringer::ai::normalize_angle(directed.2 - 1.25).abs() < 1e-3,
        "MoveCDir snap keeps the named point angle"
    );
}

#[test]
fn skip_cutscene_orders_notifications_against_wait_deadlines() {
    let fixture = Fixture::new();
    let mut late = make_session(&fixture, 142);
    late.load_map("demo").expect("load demo");
    late.load_script_source(
        "late_order.s",
        concat!(
            "VIG LateOrder FALSE\n",
            " Add gg_late_start\n",
            " Capture P cM_POINT notify 5000 Callback\n",
            " Wait 10\n",
            " Set gg_after_wait 1\n",
            "END\n",
            "VIG Callback FALSE\n",
            " IF gg_after_wait\n",
            "   Set gg_late_order_ok 1\n",
            " ELSE\n",
            "   Set gg_late_order_bad 1\n",
            " ENDIF\n",
            " AddTo gg_late_callbacks 1\n",
            "END\n",
        ),
    )
    .expect("load late order script");
    late.run_vig_now("LateOrder").expect("run late order");
    let tick_before = late.tick_count();
    assert!(late.skip_cutscene());
    assert_eq!(late.tick_count(), tick_before, "virtual clock only");
    assert!(late.flag("gg_after_wait").is_some());
    assert!(
        late.flag("gg_late_order_ok").is_some(),
        "late callback must run after short Wait and Set flag"
    );
    assert!(late.flag("gg_late_order_bad").is_none());
    assert_eq!(late.flag("gg_late_callbacks"), Some(1));
    assert!(!late.last_skip_cutscene_incomplete());

    let mut early = make_session(&fixture, 143);
    early.load_map("demo").expect("load demo");
    early
        .load_script_source(
            "early_order.s",
            concat!(
                "VIG EarlyOrder FALSE\n",
                " Add gg_early_start\n",
                " Capture P cM_POINT notify 50 Callback\n",
                " Wait 1000\n",
                " Set gg_after_long 1\n",
                "END\n",
                "VIG Callback FALSE\n",
                " IF gg_after_long\n",
                "   Set gg_early_bad 1\n",
                " ELSE\n",
                "   Set gg_early_ok 1\n",
                " ENDIF\n",
                " AddTo gg_early_callbacks 1\n",
                "END\n",
            ),
        )
        .expect("load early order script");
    early.run_vig_now("EarlyOrder").expect("run early order");
    assert!(early.skip_cutscene());
    assert!(
        early.flag("gg_early_ok").is_some(),
        "callback due before long Wait deadline must fire before resume"
    );
    assert!(early.flag("gg_early_bad").is_none());
    assert!(early.flag("gg_after_long").is_some());
    assert_eq!(early.flag("gg_early_callbacks"), Some(1));
    assert!(!early.last_skip_cutscene_incomplete());
}

#[test]
fn skip_cutscene_normalizes_timers_before_speech_resume_and_choice_skip() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
        ),
    );
    let mut session = make_session(&fixture, 144);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "ALLIS", 150, 150);
    session
        .load_script_source(
            "say_capture.s",
            concat!(
                "VIG SayCapture FALSE\n",
                " Add gg_sc_start\n",
                " Capture ALLIS cM_PRE notify 100 Callback\n",
                " Say as0001\n",
                " WHILE !CC-ALLIS\n",
                "   AddTo gg_sc_iters 1\n",
                " ENDWHILE\n",
                " Add gg_sc_done\n",
                "END\n",
                "VIG Callback FALSE\n",
                " AddTo gg_sc_callbacks 1\n",
                "END\n",
            ),
        )
        .expect("load say capture script");
    session
        .run_vig_now("SayCapture")
        .expect("run say capture script");
    assert!(session.dialogue().is_speaking());
    assert!(session.presentation().active_captures.contains_key("allis"));
    assert!(session.skip_cutscene());
    assert!(session.flag("gg_sc_done").is_some());
    assert!(
        session.flag("gg_sc_iters").is_none(),
        "capture must finish before the waitless CC loop condition"
    );
    assert_eq!(session.flag("gg_sc_callbacks"), Some(1));
    assert_eq!(session.script_errors(), &[]);

    let mut choice = make_session(&fixture, 145);
    choice.load_map("demo").expect("load demo");
    choice
        .load_script_source(
            "choice_skip.s",
            concat!(
                "VIG ChoiceSkip FALSE\n",
                " Add gg_choice_start\n",
                " ResetChoice\n",
                " WHILE !MenuExit\n",
                "   ClearChoices\n",
                "   AddChoice 1 tx0001\n",
                "   AddChoice 0 tx0003\n",
                "   GetChoice P\n",
                "   SWITCH CHOICE\n",
                "     CASE 1\n",
                "       Add gg_choice_one\n",
                "       SetChoiceToExit\n",
                "     CASE 0\n",
                "       Add gg_choice_zero\n",
                "   ENDSWITCH\n",
                " ENDWHILE\n",
                " Add gg_choice_done\n",
                "END\n",
            ),
        )
        .expect("load choice skip script");
    choice
        .run_vig_now("ChoiceSkip")
        .expect("run choice skip script");
    assert!(choice.dialogue().menu_active());
    assert!(choice.skip_cutscene());
    assert!(choice.flag("gg_choice_zero").is_some());
    assert!(choice.flag("gg_choice_one").is_none());
    assert!(choice.flag("gg_choice_done").is_some());
    assert_eq!(choice.dialogue().last_choice(), 0);
    assert!(!choice.dialogue().menu_active());
    assert_eq!(choice.dialogue().choice_count(), 0);
    assert_eq!(choice.script_errors(), &[]);
}

#[test]
fn skip_cutscene_records_script_errors_and_abnormals_without_pending_state() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 146);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "ALLIS", 150, 150);
    session
        .load_script_source(
            "error_skip.s",
            concat!(
                "VIG ErrorSkip FALSE\n",
                " Add gg_err_start\n",
                " Widescreen TRUE\n",
                " Wait 5\n",
                " MoveC ALLIS pMISSING\n",
                " Add gg_err_after\n",
                "END\n",
            ),
        )
        .expect("load error skip script");
    session
        .run_vig_now("ErrorSkip")
        .expect("run error skip script");
    assert!(session.skip_cutscene());
    assert!(session.last_skip_cutscene_incomplete());
    assert!(!session.script_errors().is_empty());
    assert!(session.flag("gg_err_start").is_some());
    assert!(session.flag("gg_err_after").is_none());
    assert!(
        !session.dialogue().widescreen(),
        "incomplete skip must release cutscene lock"
    );
    assert!(session.game_snapshot().scripts.pending_job.is_none());
    assert!(session.game_snapshot().scripts.pending_wait.is_none());
    assert!(!session.skip_cutscene());
}

#[test]
fn skip_cutscene_matches_normal_completion_world_effects() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "200,450,0.0,64,64\r\npPLACE\r\nNULL\r\n",
            "400,400,0.5,64,64\r\npTEL\r\nNULL\r\n",
        ),
    );
    fixture.write_text("data/obj.dat", &skip_obj_line("token", 0, 10, 100, 10));
    let script = concat!(
        "VIG Parity FALSE\n",
        " Set xp_parity 10\n",
        " AwardOb P token Token 1\n",
        " Gold+ P 5\n",
        " Gold- P 2\n",
        " AwardEP xp_parity\n",
        " QLAdd ql_par 1\n",
        " QLRemove ql_par\n",
        " PlaceC ALLIS pPLACE\n",
        " MoveC_1tel P DM_hut_in pTEL run\n",
        " ResetChoice\n",
        " WHILE !MenuExit\n",
        "   ClearChoices\n",
        "   AddChoice 1 tx0001\n",
        "   AddChoice 0 tx0003\n",
        "   GetChoice P\n",
        "   SWITCH CHOICE\n",
        "     CASE 1\n",
        "       Add gg_wrong\n",
        "       SetChoiceToExit\n",
        "     CASE 0\n",
        "       Add gg_zero\n",
        "   ENDSWITCH\n",
        " ENDWHILE\n",
        " Say as0001\n",
        " UUSay\n",
        " RunS SubParity\n",
        " Add gg_done\n",
        "END\n",
        "VIG SubParity FALSE\n",
        " Add gg_sub\n",
        "END\n",
    );
    let make = |seed: u64| {
        let mut session = make_session(&fixture, seed);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "ALLIS", 150, 150);
        session
            .load_script_source("parity.s", script)
            .expect("load parity script");
        session
    };
    let mut skipped = make(148);
    skipped.run_vig_now("Parity").expect("run parity skip");
    assert!(skipped.skip_cutscene());
    let mut normal = make(149);
    normal.run_vig_now("Parity").expect("run parity normal");
    assert!(normal.dialogue().menu_active());
    normal.choose_declared(0).expect("choose leave");
    let mut guard = 0usize;
    while normal.game_snapshot().scripts.pending_job.is_some() && guard < 200 {
        if normal.dialogue().is_speaking() {
            normal.skip_speech();
        }
        normal.tick();
        guard += 1;
    }
    assert!(normal.game_snapshot().scripts.pending_job.is_none());
    assert_eq!(normal.script_errors(), &[]);
    assert_eq!(skipped.script_errors(), &[]);
    assert_eq!(skipped.flags(), normal.flags());
    assert_eq!(
        skipped.quest_log(),
        normal.quest_log(),
        "quest state matches normal completion"
    );
    for name in ["P", "ALLIS"] {
        let a = skipped
            .entities()
            .find_character_by_name(name)
            .expect("skip char");
        let b = normal
            .entities()
            .find_character_by_name(name)
            .expect("normal char");
        assert_eq!(a.position, b.position, "{name} position");
        assert_eq!(a.facing.to_bits(), b.facing.to_bits(), "{name} facing");
    }
    let skip_inv = skipped.character_inventory("P").expect("skip inv");
    let normal_inv = normal.character_inventory("P").expect("normal inv");
    assert_eq!(skip_inv.gold, normal_inv.gold);
    assert_eq!(
        skip_inv
            .backpack
            .count_item_recursive(skipped.items(), skipped.item_db(), "token")
            .expect("skip token"),
        normal_inv
            .backpack
            .count_item_recursive(normal.items(), normal.item_db(), "token")
            .expect("normal token")
    );
    assert_eq!(
        skipped.entities().find_character_by_name("P").unwrap().ep,
        normal.entities().find_character_by_name("P").unwrap().ep
    );
    assert_eq!(
        skipped.presentation().teleports.moves.last(),
        normal.presentation().teleports.moves.last()
    );
}

#[test]
fn scripted_cutscene_locks_player_input_moves_actors_and_restores_control() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,118,0.0,64,64\r\npFAR\r\nNULL\r\n",
        ),
    );
    let script = concat!(
        "VIG PlayerLockProbe FALSE\n",
        " Add gg_lock_started\n",
        " Widescreen TRUE\n",
        " PlayerControl off\n",
        " MoveC ALLIS pFAR\n",
        " UUComplete ALLIS\n",
        " Add gg_lock_move_done\n",
        " Widescreen FALSE\n",
        " PlayerControl on\n",
        " Add gg_lock_done\n",
        "END\n",
    );

    // Skip mid-cutscene releases the lock and resets PlayerControl/Widescreen.
    let mut skipped = make_session(&fixture, 88);
    skipped.load_map("demo").expect("load demo");
    spawn_character(&mut skipped, "ALLIS", 150, 150);
    skipped
        .load_script_source("player_lock.s", script)
        .expect("load lock script");
    skipped
        .run_vig_now("PlayerLockProbe")
        .expect("run lock probe");
    assert!(skipped.player_input_locked());
    assert!(!skipped.dialogue().player_control());
    assert!(skipped.dialogue().widescreen());
    let start = skipped
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .position;
    for _ in 0..2 {
        skipped.tick();
    }
    let moved = skipped
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .position;
    assert_ne!(
        (moved.x, moved.y),
        (start.x, start.y),
        "scripted MoveC must keep moving ALLIS while player input is locked"
    );
    assert!(skipped.player_input_locked());
    assert!(skipped.player_script_controlled() || skipped.cutscene_active());
    assert!(
        skipped.skip_cutscene(),
        "skip fast-forwards active cutscene"
    );
    assert!(skipped.dialogue().player_control());
    assert!(!skipped.dialogue().widescreen());
    assert!(!skipped.player_input_locked());
    assert!(
        skipped.flag("gg_lock_move_done").is_some(),
        "remaining script commands after skip must run"
    );
    assert!(
        skipped.flag("gg_lock_done").is_some(),
        "cutscene completion commands must run during skip"
    );
    let stopped = skipped
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .position;
    assert_eq!(
        (stopped.x, stopped.y),
        (650, 150),
        "skip must snap MoveC to the named destination center"
    );
    skipped.tick();
    let after_skip = skipped
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .position;
    assert_eq!(
        (after_skip.x, after_skip.y),
        (stopped.x, stopped.y),
        "skip stops scripted movement at its destination"
    );
    assert_eq!(skipped.script_errors(), &[]);

    // Normal completion restores the flags at the end of the scripted scene.
    let mut completed = make_session(&fixture, 89);
    completed.load_map("demo").expect("load demo");
    spawn_character(&mut completed, "ALLIS", 150, 150);
    completed
        .load_script_source("player_lock.s", script)
        .expect("load lock script");
    completed
        .run_vig_now("PlayerLockProbe")
        .expect("run lock probe");
    let mut ticks = 0usize;
    while completed.flag("gg_lock_done").is_none() && ticks < 64 {
        assert!(completed.player_input_locked(), "locked at tick {ticks}");
        assert!(completed.player_is_alive());
        completed.tick();
        ticks += 1;
    }
    assert!(ticks >= 2, "source scripted MoveC must span several ticks");
    assert!(completed.flag("gg_lock_move_done").is_some());
    assert!(completed.flag("gg_lock_done").is_some());
    assert!(!completed.player_input_locked());
    assert!(completed.dialogue().player_control());
    assert!(!completed.dialogue().widescreen());
    let arrived = completed
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .position;
    let dx = i32::from(arrived.x) - 650;
    let dy = i32::from(arrived.y) - 150;
    assert!(
        dx * dx + dy * dy <= 70 * 70,
        "scripted MoveC must reach pFAR while player input is locked"
    );
    assert_eq!(completed.script_errors(), &[]);
}

#[test]
fn scripted_cutscene_completion_is_deterministic() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "118,118,0.0,64,64\r\npNEAR\r\nNULL\r\n",
        ),
    );
    let script = concat!(
        "VIG CompleteProbe FALSE\n",
        " Add gg_complete_started\n",
        " MoveC ALLIS pNEAR\n",
        " UUComplete ALLIS\n",
        " Capture ALLIS cM_TALK_AGREE1\n",
        " UUComplete ALLIS\n",
        " Add gg_complete_done\n",
        "END\n",
    );
    let run = || -> GameSnapshot {
        let mut session = make_session(&fixture, 78);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "ALLIS", 150, 150);
        session
            .load_script_source("cutscene_complete.s", script)
            .expect("load complete script");
        session.run_vig_now("CompleteProbe").expect("run probe");
        let mut guard = 0usize;
        while session.flag("gg_complete_done").is_none() && guard < 80 {
            session.tick();
            guard += 1;
        }
        assert!(session.flag("gg_complete_done").is_some());
        assert_eq!(session.script_errors(), &[]);
        assert!(session.game_snapshot().scripts.pending_job.is_none());
        session.game_snapshot()
    };
    assert_eq!(run(), run());
}

#[test]
fn scripted_move_crosses_shape_nine_pier_cell_and_blocked_move_releases_uucomplete() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "608,608,1.25,64,64\r\npPIER\r\nNULL\r\n",
            "352,352,0.0,64,64\r\npBLOCKED\r\nNULL\r\n",
        ),
    );
    let mut session = make_session(&fixture, 41);
    session.load_map("demo").expect("load demo");
    // ALLIS starts at the center of cell (2,3); pPIER centers cell (2,2),
    // which has hcoll=1 plus a shape-9 `.spt` record (the original pier ramp).
    spawn_character(&mut session, "ALLIS", 640, 896);
    assert!(!session.map().unwrap().walkable_at(640, 640));
    assert!(session.map().unwrap().walkable_for_actor_at(640, 640));
    session
        .load_script_source(
            "pier_probe.s",
            concat!(
                "VIG PierProbe FALSE\n",
                " MoveCDir ALLIS pPIER\n",
                " UUComplete ALLIS\n",
                " Add gg_pier_done\n",
                "END\n",
                "VIG BlockedProbe FALSE\n",
                " MoveC ALLIS pBLOCKED\n",
                " UUComplete ALLIS\n",
                " Add gg_blocked_done\n",
                "END\n",
            ),
        )
        .expect("load probe script");

    session.run_vig_now("PierProbe").expect("run pier probe");
    assert!(session.dialogue().has_pending_control("ALLIS"));
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Character {
            char_id: "ALLIS".to_owned(),
            timeout_ticks: None,
        })
    );
    for _ in 0..8 {
        session.tick();
        if session.flag("gg_pier_done").is_some() {
            break;
        }
    }
    assert!(session.flag("gg_pier_done").is_some());
    assert!(session.game_snapshot().scripts.pending_job.is_none());
    let arrived = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .clone();
    let dx = i32::from(arrived.position.x) - 640;
    let dy = i32::from(arrived.position.y) - 640;
    assert!(
        dx * dx + dy * dy <= 71 * 71,
        "MoveCDir across the shape-9 cell must reach pPIER, got {:?}",
        (arrived.position.x, arrived.position.y)
    );
    assert!(
        opensoulbringer::ai::normalize_angle(arrived.facing - 1.25).abs() < 1e-3,
        "MoveCDir must apply the named point angle, got {}",
        arrived.facing
    );
    let before_blocked = (arrived.position.x, arrived.position.y);

    session
        .run_vig_now("BlockedProbe")
        .expect("run blocked probe");
    assert!(session.dialogue().has_pending_control("ALLIS"));
    for _ in 0..8 {
        session.tick();
        if session.flag("gg_blocked_done").is_some() {
            break;
        }
    }
    assert!(
        session.flag("gg_blocked_done").is_some(),
        "a blocked scripted move must complete UUComplete"
    );
    assert!(session.game_snapshot().scripts.pending_job.is_none());
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    let after_blocked = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS")
        .position;
    assert_eq!((after_blocked.x, after_blocked.y), before_blocked);
    assert_eq!(session.script_errors(), &[]);
}
