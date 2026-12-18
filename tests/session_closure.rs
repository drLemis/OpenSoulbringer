#[path = "world_common.rs"]
mod common;

use common::Fixture;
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

    session.execute_action("Fade", &["100", "3"]).expect("Fade");
    assert!(session.presentation().fade.active);
    assert_eq!(session.presentation().fade.target, 100);
    session.execute_action("UUFade", &[]).expect("UUFade");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Fade)
    );
    session.tick();
    session.tick();
    assert!(session.presentation().fade.active);
    session.tick();
    assert_eq!(session.presentation().fade.level, 100);
    assert!(!session.presentation().fade.active);
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);

    session
        .execute_action("Fade", &["0", "2"])
        .expect("Fade out");
    session.tick();
    assert_eq!(session.presentation().fade.level, 50);
    session.tick();
    assert_eq!(session.presentation().fade.level, 0);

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

    session.execute_action("PhotoOn", &[]).expect("PhotoOn");
    assert!(session.presentation().ui_toggles.photo_mode);
    session.execute_action("PhotoOff", &[]).expect("PhotoOff");
    assert!(!session.presentation().ui_toggles.photo_mode);
    session
        .execute_action("ShowTeleportNames", &[])
        .expect("ShowTeleportNames");
    assert!(session.presentation().ui_toggles.teleport_names_visible);
    session
        .execute_action("HideTeleportNames", &[])
        .expect("HideTeleportNames");
    session.execute_action("HideMouse", &[]).expect("HideMouse");
    assert!(!session.presentation().ui_toggles.mouse_visible);
    session.execute_action("ShowMouse", &[]).expect("ShowMouse");
    assert!(session.presentation().ui_toggles.mouse_visible);

    session
        .execute_action("CueRain", &["1", "2"])
        .expect("CueRain");
    session
        .execute_action("CueHail", &["3", "4"])
        .expect("CueHail");
    session
        .execute_action("CueSnow", &["4", "50"])
        .expect("CueSnow");
    session
        .execute_action("CueMist", &["5", "6"])
        .expect("CueMist");
    session
        .execute_action("CueSand", &["7", "8"])
        .expect("CueSand");
    session
        .execute_action("CueWind", &["1", "20", "5"])
        .expect("CueWind");
    session
        .execute_action("SetWeather", &["0", "1", "2", "3", "4", "5", "6", "7"])
        .expect("SetWeather");
    session
        .execute_action("UpdateWeather", &[])
        .expect("UpdateWeather");
    let weather = &session.presentation().weather;
    assert_eq!(weather.rain, Some((1, 2)));
    assert_eq!(weather.hail, Some((3, 4)));
    assert_eq!(weather.snow, Some((4, 50)));
    assert_eq!(weather.wind, Some((1, 20, 5)));
    assert_eq!(weather.update_count, 1);
    assert_eq!(weather.active_cues.len(), 7);

    session
        .execute_action("SetLiquid", &["ALL", "80", "20", "5"])
        .expect("SetLiquid");
    session
        .execute_action("SetWaterType", &["2"])
        .expect("SetWaterType");
    session
        .execute_action("SetWaterAnimSpeed", &["4"])
        .expect("SetWaterAnimSpeed");
    session
        .execute_action("AddBigFire", &["123", "456"])
        .expect("AddBigFire");
    session
        .execute_action("FX_Torch", &["1", "2", "3"])
        .expect("FX_Torch");
    let presentation = session.presentation();
    assert_eq!(presentation.liquids["all"].level, 80);
    assert_eq!(presentation.water_type, Some(2));
    assert_eq!(presentation.water_anim_speed, Some(4));
    assert_eq!(presentation.big_fires.len(), 1);
    assert_eq!(presentation.big_fires[0].x, 123);
    assert!(
        presentation
            .effects
            .iter()
            .any(|effect| effect.name == "fx_torch")
    );

    session
        .execute_action("DisableTeleport", &["ST_BOTTOM_OUT"])
        .expect("DisableTeleport");
    assert_eq!(
        session
            .presentation()
            .teleports
            .enabled
            .get("st_bottom_out"),
        Some(&false)
    );
    session
        .execute_action("EnableTeleport", &["ST_BOTTOM_OUT"])
        .expect("EnableTeleport");
    assert_eq!(
        session
            .presentation()
            .teleports
            .enabled
            .get("st_bottom_out"),
        Some(&true)
    );
    session
        .execute_action("EnableMover", &["m1"])
        .expect("EnableMover");
    assert_eq!(
        session.presentation().teleports.movers.get("m1"),
        Some(&true)
    );
    session
        .execute_action("MoveC_1tel", &["P", "DM_hut_in", "DM_start", "run"])
        .expect("MoveC_1tel");
    let move_record = session
        .presentation()
        .teleports
        .moves
        .last()
        .expect("teleport move")
        .clone();
    assert_eq!(move_record.character, "P");
    assert_eq!(move_record.posid, "DM_start");
    assert!(move_record.applied);
    let player = session.entities().find_character_by_name("P").expect("P");
    assert_eq!((player.position.x, player.position.y), (132, 232));

    session
        .execute_action(
            "ShopPanel",
            &["HAMM_SHOP", "100", "65", "HAMMER", "BUYSELL"],
        )
        .expect("ShopPanel");
    assert_eq!(
        session
            .presentation()
            .ui_panel
            .as_ref()
            .map(|panel| panel.kind.as_str()),
        Some("shoppanel")
    );
    session
        .execute_action("SwapObj", &["hades_easel", "easel"])
        .expect("SwapObj");
    session
        .execute_action("DestroyHexCompass", &["pBISH_UPPER"])
        .expect("DestroyHexCompass");
    session
        .execute_action("StartRecord", &[])
        .expect("StartRecord");
    assert!(session.presentation().recording);
    session
        .execute_action("StopRecord", &[])
        .expect("StopRecord");
    assert!(!session.presentation().recording);
    session
        .execute_action("DoAction", &["330", "ASHATAR", "LAEN"])
        .expect("DoAction");

    session
        .execute_action("MoveCart", &["1", "n"])
        .expect("MoveCart");
    assert_eq!(
        session
            .presentation()
            .carts
            .get(&1)
            .map(|cart| (cart.last_direction.as_str(), cart.move_count)),
        Some(("n", 1))
    );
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
fn capture_notifications_sword_quest_controls_and_sequences() {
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

    session.execute_action("DrawSword", &[]).expect("DrawSword");
    assert!(session.presentation().sword.drawn);
    session
        .execute_action("UndrawSwordRemember", &[])
        .expect("UndrawSwordRemember");
    assert!(!session.presentation().sword.drawn);
    assert_eq!(session.presentation().sword.remembered, Some(true));
    session
        .execute_action("DrawSwordRemember", &[])
        .expect("DrawSwordRemember");
    assert!(session.presentation().sword.drawn);
    assert_eq!(session.presentation().sword.remembered, Some(false));
    session
        .execute_action("UndrawSword", &[])
        .expect("UndrawSword");
    assert!(!session.presentation().sword.drawn);

    session
        .execute_action("QLAdd", &["ql001", "qlt001", "qlb001"])
        .expect("QLAdd");
    assert_eq!(session.quest_log().len(), 1);
    assert_eq!(session.quest_log().get("ql001").unwrap().title, "qlt001");
    session
        .execute_action("QLAdd", &["ql001", "qlt-new", "qlb-new"])
        .expect("QLAdd duplicate");
    assert_eq!(session.quest_log().len(), 1);
    assert_eq!(session.quest_log().get("ql001").unwrap().title, "qlt-new");
    session
        .execute_action("QLAdd", &["ql002", "qlt002", "qlb002"])
        .expect("QLAdd second");
    assert_eq!(session.game_snapshot().quest_log.len(), 2);
    session
        .execute_action("QLRemove", &["ql001"])
        .expect("QLRemove");
    assert!(session.quest_log().get("ql001").is_none());
    session
        .execute_action("QLDelete", &["ql002"])
        .expect("QLDelete");
    assert!(session.quest_log().is_empty());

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
    assert!(session.notify_sight_of_player("TARGET"));
    assert!(session.presentation().filters[0].completed);
    assert!(session.presentation().filter_controls[0].completed);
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
    // still resumes on the next tick.
    session.tick();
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
fn scripted_cutscene_skip_cancels_sequence_cleans_up_and_resumes_play() {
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
            "skip must cancel the active sequence"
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
        for _ in 0..8 {
            session.tick();
        }
        let after = session
            .entities()
            .find_character_by_name("ALLIS")
            .expect("ALLIS")
            .position;
        assert_eq!((after.x, after.y), stopped, "skip stops scripted movement");
        assert!(session.flag("gg_skip_done").is_none());
        assert!(session.flag("gg_skip_callback_fired").is_none());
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
