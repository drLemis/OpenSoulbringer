#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::animation::{AnimationClipKind, AnimationPlayback};
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, SessionConfig};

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
fn idle_walk_attack_hurt_death_transitions_are_distinct() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 59);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "TARGET", 220, 282);

    // Idle baseline for both characters.
    let p = session.character_animation("P").expect("player animation");
    assert_eq!(p.kind, AnimationClipKind::Idle);
    assert_eq!(p.clip, "idle");
    assert_eq!(p.playback, AnimationPlayback::Loop);
    assert!(p.looping);
    assert!(!p.moving);
    let idle_frame = p.frame_index;

    // Moving the player selects the walk clip and advances frames on ticks.
    assert!(session.move_player(0, 96), "move player");
    let walk = session.character_animation("P").expect("walk animation");
    assert_eq!(walk.kind, AnimationClipKind::Walk);
    assert_eq!(walk.clip, "walk");
    assert!(walk.moving);
    let walk_frame = walk.frame_index;
    session.tick();
    let walk_tick = session.character_animation("P").expect("walk tick");
    assert_eq!(walk_tick.kind, AnimationClipKind::Walk);
    assert_ne!(
        walk_tick.frame_index, walk_frame,
        "walking advances the selected frame between ticks"
    );
    assert!(
        walk_tick.kind != AnimationClipKind::Idle || walk_tick.frame_index != idle_frame,
        "moving changes the visible animation state"
    );
    for _ in 0..6 {
        session.tick();
    }
    let settled = session.character_animation("P").expect("settled");
    assert_eq!(
        settled.kind,
        AnimationClipKind::Idle,
        "walk settles to idle"
    );

    // Attack command selects the attack clip on the attacker.
    session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect("AttackDemo2");
    let attack = session.character_animation("P").expect("attack animation");
    assert_eq!(attack.kind, AnimationClipKind::Attack);
    assert_eq!(attack.clip, "attack");
    assert_eq!(attack.playback, AnimationPlayback::OneShot);
    assert!(!attack.looping);

    // Non-lethal damage selects the hurt clip on the target.
    session
        .execute_action("NormalDamage", &["TARGET", "10"])
        .expect("non-lethal damage");
    let hurt = session
        .character_animation("TARGET")
        .expect("hurt animation");
    assert_eq!(hurt.kind, AnimationClipKind::Hurt);
    assert_eq!(hurt.clip, "hurt");
    assert_eq!(hurt.playback, AnimationPlayback::OneShot);
    assert_eq!(hurt.hurt_code, Some(0));

    // Lethal damage selects the death clip and holds its final frame.
    session
        .execute_action("NormalDamage", &["TARGET", "200"])
        .expect("lethal damage");
    let death = session
        .character_animation("TARGET")
        .expect("death animation");
    assert_eq!(death.kind, AnimationClipKind::Death);
    assert_eq!(death.clip, "death");
    assert!(death.dead);
    let mut last = death;
    for _ in 0..12 {
        session.tick();
        last = session.character_animation("TARGET").expect("death tick");
        assert_eq!(last.kind, AnimationClipKind::Death);
    }
    assert!(last.completed, "death one-shot completes");
    assert_eq!(last.frame_index, last.frame_count - 1);
    assert!(last.hurt_code.is_some());
}

#[test]
fn capture_commands_complete_and_return_to_idle() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 60);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "SEQ", 240, 282);

    // Direct Capture with no duration uses the 10-tick (1 second) default,
    // advances a frame every tick, and clears animation state on expiry.
    session
        .execute_action("Capture", &["SEQ", "cM_DIRECT"])
        .expect("Capture");
    let direct = session
        .character_animation("SEQ")
        .expect("direct capture animation");
    assert_eq!(direct.kind, AnimationClipKind::Capture);
    assert_eq!(direct.clip, "cM_DIRECT");
    assert_eq!(direct.pose.as_deref(), Some("cM_DIRECT"));
    assert_eq!(direct.capture_remaining_ms, Some(1000));
    assert_eq!(direct.frame_count, 10);
    assert_eq!(direct.frame_index, 0);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("SEQ")
            .and_then(|character| character.ai.animation.as_deref()),
        Some("cM_DIRECT")
    );
    let mut last_frame = direct.frame_index;
    for expected_frame in 1..10u32 {
        session.tick();
        let frame = session.character_animation("SEQ").expect("capture tick");
        assert_eq!(frame.kind, AnimationClipKind::Capture);
        assert_eq!(frame.pose.as_deref(), Some("cM_DIRECT"));
        assert_eq!(frame.frame_index, expected_frame);
        assert_ne!(frame.frame_index, last_frame);
        last_frame = frame.frame_index;
    }
    assert_eq!(last_frame, 9);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("SEQ")
            .and_then(|character| character.ai.animation.as_deref()),
        Some("cM_DIRECT"),
        "capture animation remains active through its duration"
    );
    session.tick();
    let expired = session
        .character_animation("SEQ")
        .expect("expired capture animation");
    assert_eq!(expired.kind, AnimationClipKind::Idle);
    assert_eq!(expired.pose, None);
    assert_eq!(expired.capture_remaining_ms, None);
    assert!(session.presentation().active_captures.is_empty());
    assert_eq!(
        session
            .presentation()
            .captures
            .get("seq")
            .map(String::as_str),
        Some("cM_DIRECT"),
        "last capture map stays intact after expiry"
    );
    assert_eq!(
        session
            .entities()
            .find_character_by_name("SEQ")
            .and_then(|character| character.ai.animation.as_deref()),
        None,
        "expired capture clears entity AI animation"
    );

    // TDCapture with a duration advances capture frames and then completes.
    session
        .execute_action("TDCapture", &["SEQ", "cM_TEST", "pRING_BELL", "300"])
        .expect("TDCapture");
    let active = session
        .character_animation("SEQ")
        .expect("capture animation");
    assert_eq!(active.kind, AnimationClipKind::Capture);
    assert_eq!(active.clip, "cM_TEST");
    assert_eq!(active.pose.as_deref(), Some("cM_TEST"));
    assert_eq!(active.capture_remaining_ms, Some(300));
    assert_eq!(active.playback, AnimationPlayback::OneShot);

    session.tick();
    let frame_one = session.character_animation("SEQ").expect("capture tick 1");
    assert_eq!(frame_one.kind, AnimationClipKind::Capture);
    assert_eq!(frame_one.frame_index, 1);
    session.tick();
    let frame_two = session.character_animation("SEQ").expect("capture tick 2");
    assert_eq!(frame_two.kind, AnimationClipKind::Capture);
    assert_eq!(frame_two.frame_index, 2);
    session.tick();
    let completed = session.character_animation("SEQ").expect("capture tick 3");
    assert_eq!(completed.kind, AnimationClipKind::Idle);
    assert_eq!(completed.pose, None);
    assert_eq!(completed.capture_remaining_ms, None);
    assert!(session.presentation().active_captures.is_empty());
    assert_eq!(
        session
            .entities()
            .find_character_by_name("SEQ")
            .and_then(|character| character.ai.animation.as_deref()),
        None
    );

    // TDCapture and TCapture also select distinct capture clips.
    session
        .execute_action("TDCapture", &["SEQ", "cM_TD", "pRING_BELL", "200"])
        .expect("TDCapture");
    let td = session.character_animation("SEQ").expect("td capture");
    assert_eq!(td.kind, AnimationClipKind::Capture);
    assert_eq!(td.clip, "cM_TD");
    session.tick();
    session.tick();
    assert_eq!(
        session.character_animation("SEQ").unwrap().kind,
        AnimationClipKind::Idle
    );

    session
        .execute_action("TCapture", &["SEQ", "cM_TC", "pRING_BELL", "200"])
        .expect("TCapture");
    let tc = session.character_animation("SEQ").expect("tc capture");
    assert_eq!(tc.kind, AnimationClipKind::Capture);
    assert_eq!(tc.clip, "cM_TC");
    session.tick();
    session.tick();
    assert_eq!(
        session.character_animation("SEQ").unwrap().kind,
        AnimationClipKind::Idle
    );

    // AddControl sequence selection drives the animation layer too.
    session
        .execute_action("AddControl", &["SEQ", "Capture", "cM_SEQ", "200"])
        .expect("AddControl Capture");
    session
        .execute_action("SequenceLoops", &["SEQ"])
        .expect("SequenceLoops");
    let sequence_capture = session
        .character_animation("SEQ")
        .expect("sequence capture");
    assert_eq!(sequence_capture.kind, AnimationClipKind::Capture);
    assert_eq!(sequence_capture.clip, "cM_SEQ");
    session.tick();
    session.tick();
    assert_eq!(
        session.character_animation("SEQ").unwrap().kind,
        AnimationClipKind::Idle
    );

    // SetMCap and SetPCModel are reflected in the public snapshot API.
    session
        .execute_action("SetMCap", &["SEQ", "cM_RISE", "2", "run"])
        .expect("SetMCap");
    let mcap = session.character_animation("SEQ").expect("mcap animation");
    let binding = mcap.mcap_override.expect("mcap binding");
    assert_eq!(binding.animation, "cM_RISE");
    assert_eq!(binding.value, 2);
    assert_eq!(binding.mode, "run");

    session
        .execute_action("SetPCModel", &["BRIGAND2"])
        .expect("SetPCModel");
    let snapshot = session.animation_snapshot();
    assert_eq!(snapshot.player_model.as_deref(), Some("BRIGAND2"));
    assert_eq!(
        snapshot
            .actor_by_name("P")
            .and_then(|actor| actor.model.as_deref()),
        Some("BRIGAND2")
    );
}

#[test]
fn repeated_animation_runs_are_deterministic() {
    let fixture = Fixture::new();

    fn run(fixture: &Fixture) -> (String, String) {
        let mut session = make_session(fixture, 61);
        session.load_map("demo").expect("load demo");
        spawn_character(&mut session, "TARGET", 220, 282);
        session.move_player(0, 96);
        for _ in 0..4 {
            session.tick();
        }
        session
            .execute_action("AttackDemo2", &["P", "TARGET"])
            .expect("AttackDemo2");
        session.tick();
        session
            .execute_action("NormalDamage", &["TARGET", "10"])
            .expect("hurt");
        session.tick();
        session
            .execute_action("TDCapture", &["P", "cM_DET", "pRING_BELL", "300"])
            .expect("capture");
        session.tick();
        session.tick();
        session
            .execute_action("NormalDamage", &["TARGET", "200"])
            .expect("death");
        for _ in 0..3 {
            session.tick();
        }
        let animation = format!("{:?}", session.animation_snapshot());
        let persistent = format!("{:?}", session.game_snapshot().persistent_snapshot());
        (animation, persistent)
    }

    let (animation_a, persistent_a) = run(&fixture);
    let (animation_b, persistent_b) = run(&fixture);
    assert_eq!(animation_a, animation_b, "animation snapshots must match");
    assert_eq!(
        persistent_a, persistent_b,
        "persistent snapshots must stay deterministic"
    );
}
