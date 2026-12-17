#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::PathBuf;

use common::Fixture;
use opensoulbringer::ai::ControllerLabel;
use opensoulbringer::combat::{AttackCommand, CombatEvent, RewardHook};
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, SessionConfig, SessionError, SessionEvent};

fn spawn_character(
    session: &mut GameSession,
    name: &str,
    x: u16,
    y: u16,
    hp: i16,
    max_hp: i16,
) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn scenario(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session");
    session.load_map("demo").expect("load demo");
    // P starts at the pP_START center (182, 282); TARGET is within melee range.
    spawn_character(&mut session, "TARGET", 220, 282, 100, 100);
    session
        .load_script_source(
            "probe.s",
            r#"
VIG ProbeDamaged DAMAGED-TARGET
    Add gg_probe_damaged
END
VIG ProbeDead ISDEAD-TARGET
    Add gg_probe_dead
END
VIG ProbeCombat INCOMBAT-TARGET
    Add gg_probe_incombat
END
VIG Strike FALSE
    NormalDamage TARGET 15
END
"#,
        )
        .expect("load probe script");
    session
}

fn actor_id(session: &GameSession, name: &str) -> opensoulbringer::ai::ActorId {
    session
        .ai()
        .find_actor_by_name(name)
        .expect("actor exists after sync")
}

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

#[test]
fn ai_attack_bridge_damages_target_notifies_ai_and_rewards() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 1234);

    session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect("issue AI attack command");
    let initial = session.game_snapshot();
    let p_actor = initial
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "P")
        .expect("P actor");
    assert_eq!(p_actor.active_controller, ControllerLabel::Attack);
    assert!(p_actor.target.is_some());
    assert_eq!(actor_id(&session, "TARGET").0, 2);

    // The first tick enters windup; a few more ticks emit the attack request.
    let mut ticks = 0u64;
    while character_hp(&session, "TARGET") == 100 && ticks < 20 {
        session.tick();
        ticks += 1;
    }
    assert!(
        ticks >= 1 && ticks <= 10,
        "attack landed after {ticks} ticks"
    );
    assert_eq!(character_hp(&session, "TARGET"), 70);

    let snapshot = session.game_snapshot();
    assert_eq!(snapshot.ai_combat.recent_attack_requests.len(), 1);
    let request = &snapshot.ai_combat.recent_attack_requests[0];
    assert_eq!(request.attacker, actor_id(&session, "P"));
    assert_eq!(request.style.script_name(), "attackdemo2");
    assert!(
        snapshot
            .ai_combat
            .actor_links
            .iter()
            .any(|link| { link.character_id == 1 && link.actor_id == actor_id(&session, "P").0 })
    );
    assert!(snapshot.combat.actors.iter().any(|slot| {
        slot.actor == 1 && slot.command == AttackCommand::AttackDemo2 && slot.busy
    }));
    assert!(snapshot.ai_combat.recent_combat_events.iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied {
                target: 2,
                hp_before: 100,
                hp_after: 70,
                ..
            }
        )
    }));
    let target_actor = snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert!(target_actor.damaged);
    assert!(target_actor.provoked);
    assert_eq!(target_actor.target, Some(actor_id(&session, "P")));

    // Script predicate visibility through the VM host.
    assert!(session.try_run_vig_now("ProbeDamaged").expect("predicate"));
    assert_eq!(session.flag("gg_probe_damaged"), Some(0));
    assert!(
        session
            .try_run_vig_now("ProbeCombat")
            .expect("in-combat predicate")
    );
    assert!(
        !session
            .try_run_vig_now("ProbeDead")
            .expect("alive predicate")
    );

    // Script-driven combat damage command through the session host.
    session
        .run_vig_now("Strike")
        .expect("script damage command");
    assert_eq!(character_hp(&session, "TARGET"), 55);
    assert_eq!(session.script_errors().len(), 0);

    // A second attack while the combat slot is busy is rejected without
    // replacing the active slot.
    session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect("second attack command installs AI controller");
    for _ in 0..6 {
        session.tick();
    }
    assert!(session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::AttackRejectedBusy {
                actor: 1,
                command: AttackCommand::AttackDemo2,
                active: Some(AttackCommand::AttackDemo2),
            }
        )
    }));
    assert_eq!(
        session
            .game_snapshot()
            .combat
            .actors
            .iter()
            .filter(|slot| slot.actor == 1)
            .count(),
        1
    );

    // Killing the target drives damage/death predicates, combat events, and
    // the AI death notification hook.
    session.take_pending_events();
    session
        .execute_action("NormalDamage", &["TARGET", "200"])
        .expect("lethal normal damage");
    assert_eq!(character_hp(&session, "TARGET"), 0);
    assert!(
        session
            .try_run_vig_now("ProbeDead")
            .expect("dead predicate")
    );
    assert!(
        session
            .try_run_vig_now("ProbeDamaged")
            .expect("damaged predicate")
    );
    let dead_snapshot = session.game_snapshot();
    let dead_actor = dead_snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert!(!dead_actor.alive);
    assert!(dead_actor.animation.hurt_requested);
    assert!(
        dead_snapshot
            .ai_combat
            .recent_combat_events
            .iter()
            .any(|event| matches!(
                event,
                CombatEvent::DamageApplied {
                    target: 2,
                    died: true,
                    ..
                }
            ))
    );
    assert!(
        dead_snapshot
            .ai_combat
            .recent_combat_events
            .iter()
            .any(|event| matches!(event, CombatEvent::DeathAnimation { target: 2, .. }))
    );
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::Combat(CombatEvent::DeathAnimation { target: 2, .. })
    )));

    // ClearDamaged clears the combat damaged bit and the AI damaged flag.
    session
        .execute_action("ClearDamaged", &["TARGET"])
        .expect("clear damaged");
    assert!(
        !session
            .try_run_vig_now("ProbeDamaged")
            .expect("cleared predicate")
    );
    let cleared_actor = session
        .game_snapshot()
        .ai
        .actors
        .into_iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert!(!cleared_actor.damaged);

    // Reward hooks stay pending and readable until drained.
    session.set_flag("xp_probe", 120);
    session
        .execute_action("AwardEP", &["xp_probe"])
        .expect("award ep");
    session
        .execute_action("ChangeXP", &["P", "xp_probe"])
        .expect("change xp");
    let rewards = session.pending_rewards().to_vec();
    assert_eq!(
        rewards,
        vec![
            RewardHook::AwardEp {
                key: "xp_probe".to_owned(),
                value: Some(120),
            },
            RewardHook::ChangeXp {
                target: "P".to_owned(),
                key: "xp_probe".to_owned(),
                value: Some(120),
            },
        ]
    );
    assert_eq!(session.take_pending_rewards().len(), 2);
    assert!(session.pending_rewards().is_empty());
}

#[test]
fn engage_follow_wander_and_controller_mirroring() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 99);

    session
        .execute_action("Engage", &["P", "TARGET", "5"])
        .expect("engage");
    let snapshot = session.game_snapshot();
    let p_actor = snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "P")
        .expect("P actor");
    assert_eq!(p_actor.active_controller, ControllerLabel::Engage);
    let before_x = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .position
        .x;
    for _ in 0..4 {
        session.tick();
    }
    let after = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .clone();
    assert!(after.position.x >= before_x);
    assert_eq!(
        after.ai.behavior,
        opensoulbringer::entity::AiBehaviorMode::Idle
    );

    session
        .execute_action("Follow", &["TARGET", "P", "50"])
        .expect("follow");
    let follow_snapshot = session.game_snapshot();
    let target_actor = follow_snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert_eq!(target_actor.active_controller, ControllerLabel::Follow);

    session
        .execute_action("Wander", &["TARGET", "2", "2"])
        .expect("wander");
    let wander_snapshot = session.game_snapshot();
    let target_actor = wander_snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert_eq!(target_actor.active_controller, ControllerLabel::Wander);
    for _ in 0..5 {
        session.tick();
    }

    session
        .execute_action("MoveC", &["TARGET", "DM_start"])
        .expect("move command");
    assert_eq!(
        session
            .game_snapshot()
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "TARGET")
            .expect("TARGET actor")
            .active_controller,
        ControllerLabel::MoveTo
    );
    session
        .execute_action("LookAt", &["TARGET", "P"])
        .expect("look at");
    assert_eq!(
        session
            .game_snapshot()
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "TARGET")
            .expect("TARGET actor")
            .active_controller,
        ControllerLabel::LookAt
    );
    session
        .execute_action("StopC", &["TARGET"])
        .expect("stop controller");
    assert!(
        session
            .game_snapshot()
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "TARGET")
            .expect("TARGET actor")
            .idle
    );
    assert!(session.script_errors().is_empty());
}

#[test]
fn entity_ai_commands_mirror_flags_and_predicates() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 7);
    session
        .load_script_source(
            "flags.s",
            r#"
VIG ProbeFrozen ISFROZEN-TARGET
    Add gg_probe_frozen
END
VIG ProbeHittable CANBEHIT-TARGET
    Add gg_probe_hittable
END
VIG ProbeLocked LOCKED-TARGET
    Add gg_probe_locked
END
"#,
        )
        .expect("load flag script");

    session
        .execute_action("FreezeC", &["TARGET"])
        .expect("freeze");
    assert!(session.try_run_vig_now("ProbeFrozen").expect("frozen"));
    assert!(
        session
            .game_snapshot()
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "TARGET")
            .expect("actor")
            .frozen
    );
    session
        .execute_action("UnFreezeC", &["TARGET"])
        .expect("unfreeze");
    assert!(!session.try_run_vig_now("ProbeFrozen").expect("unfrozen"));

    session
        .execute_action("CannotBeHit", &["TARGET"])
        .expect("cannot be hit");
    assert!(!session.try_run_vig_now("ProbeHittable").expect("hittable"));
    session
        .execute_action("CanBeHit", &["TARGET"])
        .expect("can be hit");
    assert!(session.try_run_vig_now("ProbeHittable").expect("hittable"));

    session.execute_action("Lock", &["TARGET"]).expect("lock");
    assert!(session.try_run_vig_now("ProbeLocked").expect("locked"));
    session
        .execute_action("UnLock", &["TARGET"])
        .expect("unlock");
    assert!(!session.try_run_vig_now("ProbeLocked").expect("unlocked"));

    session
        .execute_action("SetWalkType", &["TARGET", "run"])
        .expect("walk type");
    session.execute_action("StopC", &["TARGET"]).expect("stop");
    let snapshot = session.game_snapshot();
    let actor = snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("actor");
    assert_eq!(actor.walk_mode, opensoulbringer::ai::WalkMode::Run);
    assert!(actor.idle);
    assert!(session.script_errors().is_empty());
}

#[test]
fn attack_flow_is_deterministic_for_same_seed_and_inputs() {
    let fixture = Fixture::new();
    let mut a = scenario(&fixture, 4242);
    let mut b = scenario(&fixture, 4242);
    for session in [&mut a, &mut b] {
        session
            .execute_action("AttackDemo2", &["P", "TARGET"])
            .expect("attack");
        session.advance_ticks(8);
        session
            .execute_action("NormalDamage", &["TARGET", "20"])
            .expect("damage");
        session.advance_ticks(4);
    }
    assert_eq!(a.game_snapshot(), b.game_snapshot());
}

#[test]
fn ai_and_combat_errors_are_explicit() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 11);
    let p_id = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id;

    let err = session
        .execute_action("NormalDamage", &["GHOST", "10"])
        .expect_err("missing combat target");
    assert!(matches!(err, SessionError::Combat(_)));
    assert!(err.to_string().contains("GHOST"));

    let err = session
        .execute_action("Engage", &["GHOST", "P", "100"])
        .expect_err("missing AI actor");
    assert!(matches!(err, SessionError::Ai(_)));
    assert!(err.to_string().contains("GHOST"));

    let err = session
        .execute_action("SpiderAttack", &["P"])
        .expect_err("unsupported AI command");
    assert!(matches!(err, SessionError::Ai(_)));
    assert!(err.to_string().to_lowercase().contains("unsupported"));

    session
        .load_script_source("badai.s", "VIG BadAi FALSE\n    Capture P cM_FOO\nEND\n")
        .expect("load bad script");
    let err = session.run_vig_now("BadAi").expect_err("recorded error");
    assert!(matches!(err, SessionError::Script(_)));
    assert_eq!(session.script_errors().len(), 1);
    let record = &session.script_errors()[0];
    assert_eq!(record.command.as_deref(), Some("capture"));
    assert!(record.message.to_lowercase().contains("unsupported"));

    // AI busy guard rejects a controller command.
    let p_actor = actor_id(&session, "P");
    assert_eq!(p_actor.0, p_id.0);
    session
        .ai_mut()
        .set_busy_guard(p_actor, true)
        .expect("set busy guard");
    let err = session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect_err("busy guard rejection");
    assert!(matches!(err, SessionError::Ai(_)));
    assert!(err.to_string().to_lowercase().contains("rejected"));
    session
        .ai_mut()
        .set_busy_guard(p_actor, false)
        .expect("clear busy guard");
}

#[test]
fn combat_damage_command_matrix_routes_through_host() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 31);
    spawn_character(&mut session, "DUMMY", 400, 400, 1000, 1000);

    for command in [
        "NormalDamage",
        "NormalDamageNA",
        "FireDamage",
        "FireDamageNA",
        "EarthDamage",
        "EarthDamageNA",
        "WaterDamage",
        "WaterDamageNA",
        "AirDamage",
        "AirDamageNA",
        "SpiritDamage",
        "SpiritDamageNA",
    ] {
        let before = character_hp(&session, "DUMMY");
        session
            .execute_action(command, &["DUMMY", "10"])
            .unwrap_or_else(|error| panic!("{command} failed: {error}"));
        assert!(
            character_hp(&session, "DUMMY") < before,
            "{command} should reduce HP"
        );
    }
    let before = character_hp(&session, "DUMMY");
    session
        .execute_action("SubtractHP", &["DUMMY", "-10"])
        .expect("subtract hp");
    assert_eq!(character_hp(&session, "DUMMY"), before - 10);
    assert!(session.script_errors().is_empty());
}

#[test]
fn actor_kind_four_attack_uses_contact_c8_damage() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 17);
    session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect("sync actors");
    let p_actor = actor_id(&session, "P");
    session.ai_mut().actor_mut(p_actor).expect("P actor").kind =
        opensoulbringer::ai::ActorKind::COMBAT_CALLBACK;
    for _ in 0..8 {
        session.tick();
        if character_hp(&session, "TARGET") < 100 {
            break;
        }
    }
    assert_eq!(character_hp(&session, "TARGET"), 50);
}

#[test]
fn script_vm_action_commands_and_predicates_route_through_host() {
    let fixture = Fixture::new();
    let mut session = scenario(&fixture, 5);
    session
        .load_script_source(
            "scripted.s",
            r#"
VIG ScriptedStrike !gg_struck
    Add gg_struck
    NormalDamage TARGET 25
    SubtractHP TARGET -5
    FireDamageNA TARGET 10
END
VIG CheckAfter DAMAGED-TARGET
    Add gg_check_after
END
"#,
        )
        .expect("load scripted");

    // VIG polling runs after the entity tick; the body issues combat commands
    // through the VM host.
    session.tick();
    assert_eq!(session.flag("gg_struck"), Some(0));
    assert_eq!(character_hp(&session, "TARGET"), 60);
    assert!(session.try_run_vig_now("CheckAfter").expect("damaged"));
    assert_eq!(session.flag("gg_check_after"), Some(0));
    assert_eq!(session.script_errors().len(), 0);
}

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_ai_combat_tick_replay_is_deterministic() {
    let root = game_root();
    let mut a = GameSession::new(SessionConfig::new(&root).with_seed(777)).expect("session A");
    let mut b = GameSession::new(SessionConfig::new(&root).with_seed(777)).expect("session B");
    a.load_map("eriv").expect("load eriv A");
    b.load_map("eriv").expect("load eriv B");
    assert!(a.ai().actor_count() >= 4);
    assert_eq!(a.combat().snapshot().actors.len(), 0);
    a.advance_ticks(25);
    b.advance_ticks(25);
    assert_eq!(a.game_snapshot(), b.game_snapshot());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_ai_combat_state_and_byte_identical_resave() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(1)).expect("session");
    session.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(session.entities().character_count(), 4);
    assert_eq!(session.ai().actor_count(), 4);
    assert_eq!(session.combat().snapshot().actors.len(), 0);
    assert!(!session.ai().save_passthrough().is_empty());

    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_session_ai_combat_save_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("resave");
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        let original = fs::read(save_dir.join(file)).expect("read original");
        let resaved = fs::read(out_dir.join(file)).expect("read resaved");
        assert_eq!(resaved, original, "{file} must stay byte-identical");
    }
    let _ = fs::remove_dir_all(&out_dir);
}
