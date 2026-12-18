//! Focused fixtures for decoded `actions.dat` / cinfo attack timing,
//! shared player/AI phases, animation frame selection, and active-window hits.

#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::combat::{
    AbilityTimingData, ActionAnimationSelection, AttackActionError, AttackActionKind,
    AttackActionProfile, AttackCommand, AttackGeometryMiss, AttackHitShape, AttackIssueOutcome,
    AttackPhase, CombatEvent, CombatState, CombatWorld, DefenseProfile, MsVcRand,
};
use opensoulbringer::dialogue::ProfileRegistry;
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::{ActionKind, ActionsFile, WeaponClass};
use opensoulbringer::session::{GameSession, PlayerAttackOutcome, SessionConfig};

fn action_line(
    id: i32,
    object: &str,
    weapon: &str,
    param5: i32,
    param15: u16,
    capture: &str,
    param17: i32,
    param18: u16,
    param19: i32,
    spell: &str,
) -> String {
    format!(
        "START {id} {object} act{id:03} ad0000 {param5} 0 0 0 0 0 0 0 0 {weapon} {param15} {capture} {param17} {param18} {param19} {spell} 0 0 0 0 END"
    )
}

fn fixture_actions() -> String {
    [
        // Knife: frame 15, one-hand, skill 10.
        action_line(512, "knife", "M1H", 0, 15, "#", 0, 0, 10, "#"),
        // Broadsword: frame 3, one-hand, skill 18.
        action_line(548, "longsword", "M1H", 0, 3, "#", 0, 0, 18, "#"),
        // War axe: frame 4, two-hand, skill 23.
        action_line(619, "waraxe", "M2H", 0, 4, "#", 0, 0, 23, "#"),
        // Bow action fixture: missile class and capture fields.
        action_line(900, "bow", "MSL", 0, 1, "MSP_BOW1", 400, 8, 15, "Arrows"),
        // Ability action used with cinfo range/cooldown.
        action_line(297, "#", "#", 80, 1, "MSP_LGT2", 234, 2, 24, "Knives"),
    ]
    .join("\n")
}

fn write_actions(fixture: &Fixture) {
    fixture.write_text("data/actions.dat", &fixture_actions());
}

fn demo_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn spawn_character(
    session: &mut GameSession,
    name: &str,
    profile: &str,
    x: u16,
    y: u16,
) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, profile);
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

#[test]
fn decoded_action_fields_and_three_weapon_actions_have_distinct_data_timing() {
    let actions = ActionsFile::parse_str(&fixture_actions()).expect("parse actions");
    let knife_record = actions.get(512).expect("knife");
    assert_eq!(knife_record.kind(), ActionKind::Weapon);
    assert_eq!(knife_record.frame_index(), 15);
    assert_eq!(knife_record.resource_cost(), 0);
    assert_eq!(knife_record.skill_requirement(), Some(10));
    assert_eq!(knife_record.capture_resource_id(), 0);
    assert_eq!(knife_record.execution_mode(), 0);
    assert!(knife_record.usable_with(10, 0, 100));
    assert!(!knife_record.usable_with(9, 0, 100));
    assert!(knife_record.is_weapon_action());
    assert!(!knife_record.is_ranged_action());

    let ability_record = actions.get(297).expect("ability");
    assert_eq!(ability_record.kind(), ActionKind::AbilitySpell);
    assert_eq!(ability_record.resource_cost(), 80);
    assert_eq!(ability_record.skill_requirement(), Some(24));
    assert_eq!(ability_record.capture_resource_id(), 234);
    assert_eq!(ability_record.execution_mode(), 2);
    assert!(!ability_record.usable_with(100, 24, 79));
    assert!(ability_record.usable_with(100, 24, 80));

    // Original scan key: object + weapon class + frame index.
    assert_eq!(
        actions
            .weapon_action_for("longsword", WeaponClass::OneHand, 3)
            .map(|record| record.id),
        Some(548)
    );
    assert!(
        actions
            .weapon_action_for("longsword", WeaponClass::OneHand, 15)
            .is_none()
    );
    assert_eq!(
        actions
            .weapon_actions_for_object("knife")
            .into_iter()
            .map(|record| record.id)
            .collect::<Vec<_>>(),
        vec![512]
    );

    let knife = AttackActionProfile::resolve(&actions, 512, None, 0.0).expect("knife profile");
    let sword = AttackActionProfile::resolve(&actions, 548, None, 0.0).expect("sword profile");
    let axe = AttackActionProfile::resolve(&actions, 619, None, 0.0).expect("axe profile");
    let bow = AttackActionProfile::resolve(&actions, 900, None, 0.0).expect("bow profile");

    assert_eq!(knife.kind, AttackActionKind::WeaponMelee);
    assert_eq!(knife.frame_index, 15);
    assert_eq!(
        knife.hit_shape,
        AttackHitShape::MeleeArc {
            reach: opensoulbringer::combat::MELEE_ATTACK_REACH,
            half_arc: opensoulbringer::combat::MELEE_ATTACK_HALF_ARC,
        }
    );
    assert_eq!(knife.windup_ms, 400.0);
    assert_eq!(knife.active_ms, 200.0);
    assert_eq!(knife.recovery_ms, 200.0);
    assert_eq!(knife.animation.clip, "weapon_action_15");
    assert_eq!(knife.animation.total_frames, 8);
    assert_eq!(knife.animation.active_start_frame, 4);
    assert_eq!(knife.animation.active_end_frame, 6);

    assert_eq!(sword.windup_ms, 100.0);
    assert_eq!(sword.active_ms, 200.0);
    assert_eq!(sword.recovery_ms, 200.0);
    assert_eq!(sword.animation.clip, "weapon_action_3");
    assert_eq!(sword.animation.total_frames, 5);

    assert_eq!(axe.kind, AttackActionKind::WeaponMelee);
    assert_eq!(axe.windup_ms, 200.0);
    assert_eq!(axe.active_ms, 300.0);
    assert_eq!(axe.recovery_ms, 400.0);
    assert_eq!(axe.animation.clip, "weapon_action_4");
    assert_eq!(axe.animation.total_frames, 9);

    assert_eq!(bow.kind, AttackActionKind::WeaponRanged);
    assert_eq!(bow.frame_index, 1);
    assert_eq!(bow.windup_ms, 100.0);
    assert_eq!(bow.active_ms, 400.0);
    assert_eq!(bow.recovery_ms, 500.0);
    assert_eq!(bow.animation.clip, "MSP_BOW1");
    assert_eq!(bow.animation.capture_resource_id, 400);
    assert_eq!(bow.animation.total_frames, 10);
    // Ranged weapon action without a cinfo ability uses the documented
    // wrapper-distance fallback rather than an invented per-bow constant.
    assert_eq!(
        bow.hit_shape,
        AttackHitShape::RangedLine {
            range: opensoulbringer::combat::ACTION_FALLBACK_RANGED_REACH
        }
    );

    // All four data-backed actions produce distinct phase timelines/frame data.
    let signatures: Vec<(f64, f64, f64, u32, &str)> = [&knife, &sword, &axe, &bow]
        .iter()
        .map(|profile| {
            (
                profile.windup_ms,
                profile.active_ms,
                profile.recovery_ms,
                profile.animation.total_frames,
                profile.animation.clip.as_str(),
            )
        })
        .collect();
    for index in 0..signatures.len() {
        for other in (index + 1)..signatures.len() {
            assert_ne!(
                signatures[index], signatures[other],
                "actions must not collapse to the same timing/animation fixture"
            );
        }
    }
}

#[test]
fn cinfo_ability_floats_map_to_range_and_cooldown() {
    let cinfo = concat!(
        "START HERO na na 0 Hero HR hero.bin 0 0 300 3 4 0 0 0 1 0 1 2000 1 2000 2000 1 1 # 100 M_HERO 100 hero 1 # 1 # 1 # 1 # # 1 # 0 # 1 # 1 ",
        "297 Offensive 120 900 7 # ",
        "289 Defensive 50 400 12 # ",
        "-1 Offensive 0 0 0 # END"
    );
    let registry = ProfileRegistry::parse_cinfo(cinfo);
    let profile = registry.profile("HERO").expect("profile");
    assert_eq!(profile.abilities.len(), 2);
    let ability = profile.ability_for_action(297).expect("ability 297");
    assert!(ability.is_offensive());
    assert_eq!(ability.min_range, 120.0);
    assert_eq!(ability.max_range, 900.0);
    assert_eq!(ability.cooldown_seconds, 7.0);
    assert!(ability.range_contains(500.0));
    assert!(!ability.range_contains(100.0));
    assert_eq!(
        profile.offensive_ability().map(|ability| ability.action_id),
        Some(297)
    );

    let actions = ActionsFile::parse_str(&fixture_actions()).expect("parse actions");
    let timing = AbilityTimingData {
        action_id: ability.action_id,
        kind: ability.kind.clone(),
        min_range: ability.min_range,
        max_range: ability.max_range,
        cooldown_seconds: ability.cooldown_seconds,
        trailing: ability.trailing.clone(),
    };
    let resolved = AttackActionProfile::resolve(&actions, 297, Some(timing), 0.0)
        .expect("resolve ability profile");
    assert_eq!(resolved.kind, AttackActionKind::Ability);
    assert_eq!(resolved.min_range, 120.0);
    assert_eq!(resolved.max_range, 900.0);
    assert_eq!(resolved.cooldown_ms, 7000.0);
    assert_eq!(resolved.cooldown_jitter_ms, 0.0);
    assert_eq!(resolved.animation.clip, "MSP_LGT2");
    assert_eq!(resolved.animation.capture_resource_id, 234);
    assert_eq!(resolved.animation.windup_frames, 3);
    assert_eq!(resolved.animation.active_frames, 1);
    assert_eq!(resolved.animation.recovery_frames, 2);
}

struct MinimalWorld {
    hp: i16,
}

impl CombatWorld for MinimalWorld {
    fn resolve_name(&self, _name: &str) -> Option<u32> {
        None
    }
    fn contains(&self, id: u32) -> bool {
        id == 0
    }
    fn defense_profile(&self, _id: u32) -> DefenseProfile {
        DefenseProfile::default()
    }
    fn elemental_resistance(&self, _id: u32, _element: opensoulbringer::combat::Element) -> f32 {
        0.0
    }
    fn hp(&self, _id: u32) -> i16 {
        self.hp
    }
    fn max_hp(&self, _id: u32) -> i16 {
        100
    }
    fn set_hp(&mut self, _id: u32, hp: i16) {
        self.hp = hp;
    }
    fn damage_flags(&self, _id: u32) -> u8 {
        0
    }
    fn set_damaged(&mut self, _id: u32, _damaged: bool) {}
    fn is_player(&self, _id: u32) -> bool {
        false
    }
}

#[test]
fn combat_state_drives_windup_active_recovery_and_cooldown_from_action_data() {
    let actions = ActionsFile::parse_str(&fixture_actions()).expect("parse actions");
    let knife = AttackActionProfile::resolve(&actions, 512, None, 0.0).expect("knife profile");
    let mut world = MinimalWorld { hp: 100 };
    let mut state = CombatState::new();
    let outcome = state
        .issue_action_attack_request(&mut world, 0, AttackCommand::MeleeAttack, &knife)
        .expect("issue");
    assert!(matches!(
        outcome,
        AttackIssueOutcome::Started {
            actor: 0,
            command: AttackCommand::MeleeAttack
        }
    ));
    let snapshot = state.attack_snapshot(0).unwrap();
    assert_eq!(snapshot.phase, AttackPhase::Windup);
    assert_eq!(snapshot.action_id, Some(512));
    assert_eq!(snapshot.frame_index, Some(15));
    assert_eq!(snapshot.windup_remaining_ms, 400.0);
    assert_eq!(snapshot.window_remaining_ms, 200.0);
    assert_eq!(snapshot.recovery_remaining_ms, 200.0);
    assert_eq!(snapshot.cooldown_ms, 2500.0);
    assert!(state.events().iter().any(|event| matches!(
        event,
        CombatEvent::ActionAttackStarted {
            actor: 0,
            action_id: 512,
            frame_index: 15,
            animation: ActionAnimationSelection {
                total_frames: 8,
                ..
            }
        }
    )));

    let report = state.tick(399.0).unwrap();
    assert!(report.events.is_empty());
    assert_eq!(state.attack_phase(0), AttackPhase::Windup);

    let report = state.tick(1.0).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::ActionAttackActive {
            actor: 0,
            action_id: 512,
            frame_index: 15
        }]
    );
    assert_eq!(state.attack_phase(0), AttackPhase::Active);
    assert_eq!(state.attack_snapshot(0).unwrap().window_remaining_ms, 200.0);

    let report = state.tick(199.0).unwrap();
    assert!(report.events.is_empty());
    let report = state.tick(1.0).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::AttackWindowClosed {
            actor: 0,
            command: AttackCommand::MeleeAttack
        }]
    );
    assert_eq!(state.attack_phase(0), AttackPhase::Recovery);
    assert_eq!(
        state.attack_snapshot(0).unwrap().recovery_remaining_ms,
        200.0
    );

    let report = state.tick(200.0).unwrap();
    assert!(report.events.is_empty());
    assert_eq!(state.attack_phase(0), AttackPhase::Cooldown);
    let report = state.tick(2500.0).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::AttackCooldownFinished {
            actor: 0,
            command: AttackCommand::MeleeAttack
        }]
    );
    assert_eq!(state.attack_phase(0), AttackPhase::Idle);
}

#[test]
fn missing_action_data_fails_clearly_without_invented_timing() {
    let actions = ActionsFile::parse_str(&fixture_actions()).expect("parse actions");
    assert_eq!(
        AttackActionProfile::resolve(&actions, 9999, None, 0.0),
        Err(AttackActionError::MissingActionData { action_id: 9999 })
    );
    assert_eq!(
        AttackActionProfile::resolve_weapon_object(&actions, "missing_bow", None, None, 0.0),
        Err(AttackActionError::MissingWeaponAction {
            object_id: "missing_bow".to_owned(),
            frame_index: None
        })
    );

    let fixture = Fixture::new();
    write_actions(&fixture);
    let mut session = demo_session(&fixture, 5);
    spawn_character(&mut session, "TARGET", "", 220, 282);
    let outcome = session.player_action_attack(9999, Some("TARGET"));
    match outcome {
        PlayerAttackOutcome::Failed { message } => {
            assert!(message.contains("missing actions.dat record for action 9999"));
        }
        other => panic!("expected clear missing-action failure, got {other:?}"),
    }
    assert_eq!(character_hp(&session, "TARGET"), 100);
    assert!(session.combat().attack_snapshot(1).is_none());
}

#[test]
fn player_action_attack_applies_damage_in_active_window_and_selects_frames() {
    let fixture = Fixture::new();
    write_actions(&fixture);
    let mut session = demo_session(&fixture, 17);
    spawn_character(&mut session, "TARGET", "", 220, 282);

    let outcome = session.player_action_attack(512, Some("TARGET"));
    let started = match outcome {
        PlayerAttackOutcome::Started {
            action_id,
            frame_index,
            windup_ms,
            active_ms,
            recovery_ms,
            ..
        } => (action_id, frame_index, windup_ms, active_ms, recovery_ms),
        other => panic!("expected Started, got {other:?}"),
    };
    assert_eq!(started, (512, 15, 400.0, 200.0, 200.0));
    assert_eq!(character_hp(&session, "TARGET"), 100);
    let player_id = session.entities().find_character_by_name("P").unwrap().id;
    let slot = session.combat().attack_snapshot(player_id.0).unwrap();
    assert_eq!(slot.phase, AttackPhase::Windup);
    assert_eq!(slot.action_id, Some(512));
    assert_eq!(slot.frame_index, Some(15));

    // Three ticks (300 ms) remain in windup: no damage yet, and the pending
    // action animation clips to `weapon_action_15`.
    for _ in 0..3 {
        session.tick();
    }
    assert_eq!(character_hp(&session, "TARGET"), 100);
    let animation = session
        .character_animation("P")
        .expect("player animation state");
    assert_eq!(animation.clip, "weapon_action_15");
    assert_eq!(
        animation.kind,
        opensoulbringer::animation::AnimationClipKind::Attack
    );
    assert_eq!(animation.frame_count, 8);
    let frame_during_windup = animation.frame_index;
    assert_eq!(
        session.combat().attack_snapshot(player_id.0).unwrap().phase,
        AttackPhase::Windup
    );

    // Fourth tick (400 ms) opens the active window and applies the hit.
    session.tick();
    assert_eq!(character_hp(&session, "TARGET"), 70);
    assert_eq!(
        session.combat().attack_snapshot(player_id.0).unwrap().phase,
        AttackPhase::Active
    );
    let animation_after_hit = session.character_animation("P").unwrap();
    assert_eq!(animation_after_hit.clip, "weapon_action_15");
    assert!(animation_after_hit.frame_index >= frame_during_windup);
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::ActionAttackActive {
            action_id: 512,
            frame_index: 15,
            ..
        }
    )));
}

#[test]
fn active_window_revalidates_spatial_target_and_skips_moved_target() {
    let fixture = Fixture::new();
    write_actions(&fixture);
    let mut session = demo_session(&fixture, 18);
    let target = spawn_character(&mut session, "TARGET", "", 220, 282);
    let outcome = session.player_action_attack(512, Some("TARGET"));
    assert!(matches!(outcome, PlayerAttackOutcome::Started { .. }));
    // Move the target out of reach before the active window opens.
    session
        .entities_mut()
        .character_mut(target)
        .expect("target")
        .position = WorldPosition::new(700, 282, 0);
    for _ in 0..4 {
        session.tick();
    }
    assert_eq!(character_hp(&session, "TARGET"), 100);
    let slot = session
        .combat()
        .attack_snapshot(CharacterId(target.0).0)
        .or_else(|| {
            session
                .entities()
                .find_character_by_name("P")
                .and_then(|player| session.combat().attack_snapshot(player.id.0))
        })
        .unwrap();
    assert_ne!(slot.phase, AttackPhase::Windup);
}

#[test]
fn ai_and_player_resolve_the_same_action_profile_timing() {
    let fixture = Fixture::new();
    write_actions(&fixture);
    let cinfo = concat!(
        "START P na na 0 Hero HR hero.bin 0 0 300 3 4 0 0 0 1 0 1 2000 1 2000 2000 1 1 # 100 M_HERO 100 hero 1 # 1 # 1 # 1 # # 1 # 0 # 1 # 1 ",
        "297 Offensive 100 600 5 # ",
        "-1 Offensive 0 0 0 # END"
    );
    fixture.write_text("data/cinfo.dat", cinfo);
    let mut session = demo_session(&fixture, 19);
    let attacker = spawn_character(&mut session, "ATTACKER", "P", 150, 150);
    spawn_character(&mut session, "TARGET", "", 300, 150);

    let player_profile = session
        .resolve_action_attack_profile(297)
        .expect("player profile");
    assert_eq!(player_profile.action_id, 297);
    assert_eq!(player_profile.windup_ms, 300.0);
    assert_eq!(player_profile.active_ms, 100.0);
    assert_eq!(player_profile.recovery_ms, 200.0);
    assert_eq!(player_profile.cooldown_ms, 5000.0);
    assert_eq!(player_profile.min_range, 100.0);
    assert_eq!(player_profile.max_range, 600.0);
    assert_eq!(player_profile.kind, AttackActionKind::Ability);
    assert_eq!(
        player_profile.hit_shape,
        AttackHitShape::RangedLine { range: 600.0 }
    );
    let _ = attacker;

    session
        .execute_action("AttackDemo2", &["ATTACKER", "TARGET"])
        .expect("issue AI attack");
    // Tick until the AI controller emits its attack request.
    let mut request = None;
    for _ in 0..10 {
        session.tick();
        if let Some(found) = session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .first()
            .cloned()
        {
            request = Some(found);
            break;
        }
    }
    let request = request.expect("AI request emitted");
    let timing = request.timing.expect("AI request carries decoded timing");
    assert_eq!(timing.action_id, Some(297));
    assert_eq!(timing.frame_index, player_profile.frame_index);
    assert_eq!(timing.windup_seconds, 0.3);
    assert_eq!(timing.active_seconds, 0.1);
    assert_eq!(timing.recovery_seconds, 0.2);
    assert_eq!(timing.cooldown_seconds, 5.0);
    assert_eq!(timing.range, player_profile.max_range);
    // The request tick opens the shared slot in windup; damage is applied once
    // the active window opens, not at request emission.
    let attacker_character = CharacterId(request.character.0);
    let slot = session
        .combat()
        .attack_snapshot(attacker_character.0)
        .expect("action attack slot");
    assert!(matches!(
        slot.phase,
        AttackPhase::Windup | AttackPhase::Active | AttackPhase::Recovery
    ));
    let hp_before_active = character_hp(&session, "TARGET");
    let mut active_ticks = 0;
    while character_hp(&session, "TARGET") == hp_before_active && active_ticks < 8 {
        session.tick();
        active_ticks += 1;
    }
    assert!(
        active_ticks <= 4,
        "active hit should apply inside the short 300ms windup/100ms active window"
    );
    assert!(
        character_hp(&session, "TARGET") < hp_before_active || hp_before_active < 100,
        "target should take damage in the active window"
    );
}

#[allow(dead_code)]
fn _geometry_miss_is_public(_miss: AttackGeometryMiss) {}
#[allow(dead_code)]
fn _rng_trait<T: opensoulbringer::combat::CombatRng>(_rng: &mut T) {
    let _ = MsVcRand::new(1);
}
