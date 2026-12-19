//! End-to-end close-range player/AI combat loop tests (#124).
//!
//! These cover the full default-action pipeline: adjacent target selection
//! after a collision-blocked approach, decoded weapon/action timing and
//! animation, active-window damage, enemy aggro/retaliation, and death
//! cleanup.

use crate::common::Fixture;
use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::combat::{
    AttackPhase, CombatEvent, UNARMED_ACTION_ID, UNARMED_ANIMATION_CLIP,
};
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, PlayerAttackOutcome, SessionConfig};

fn obj_line(id: &str, class: u16, subtype: u16) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = "5".to_owned();
    tokens[2] = format!("na_{id}");
    tokens[3] = "ude999".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[17] = subtype.to_string();
    tokens[18] = "2800".to_owned();
    tokens[26] = "1".to_owned();
    tokens[27] = "10".to_owned();
    tokens[28] = "1".to_owned();
    tokens[31] = "25".to_owned();
    tokens[32] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn action_line(id: i32, object: &str, weapon: &str, frame: u16) -> String {
    format!(
        "START {id} {object} act{id:03} ad0000 0 0 0 0 0 0 0 0 0 {weapon} {frame} # 0 0 0 # 0 0 0 0 END"
    )
}

fn combat_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("data/obj.dat", &obj_line("knife", 3, 2));
    fixture.write_text(
        "data/actions.dat",
        &[
            action_line(512, "knife", "M1H", 15),
            action_line(543, "knife", "M1H", 17),
        ]
        .join("\n"),
    );
    fixture
}

fn session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16, hp: i16) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

fn mark_bad(session: &mut GameSession, name: &str) {
    session
        .execute_action("SetGoodBad", &[name, "bad"])
        .expect("SetGoodBad");
}

fn actor_controller_label(
    session: &GameSession,
    name: &str,
) -> opensoulbringer::ai::ControllerLabel {
    session
        .game_snapshot()
        .ai
        .actors
        .into_iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case(name))
        .expect("AI actor")
        .active_controller
}

#[test]
fn adjacent_attack_after_collision_blocked_approach_shows_phases_and_retaliates() {
    let fixture = combat_fixture();
    let mut session = session(&fixture, 124);
    spawn_character(&mut session, "TARGET", 182, 202, 100);
    mark_bad(&mut session, "TARGET");
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .facing = -std::f32::consts::FRAC_PI_2;

    // P starts at (182, 282). A 48-unit step north would end 32 units from
    // TARGET, exactly on the body collision radius, so the whole step is
    // rejected and P stays 80 units away.
    assert!(!session.move_player(0, -48));
    let player = session.entities().find_character_by_name("P").expect("P");
    assert_eq!((player.position.x, player.position.y), (182, 282));
    let info = session.target_select("TARGET");
    assert!(matches!(
        info,
        opensoulbringer::session::TargetSelectionOutcome::Selected { .. }
    ));
    let target_info = session.combat_target_info().expect("target info");
    assert!(
        target_info.in_range,
        "80-unit adjacent target must be in contact range"
    );

    let started = session.player_attack_current();
    let (action_id, windup_ms, active_ms, recovery_ms) = match started {
        PlayerAttackOutcome::Started {
            action_id,
            windup_ms,
            active_ms,
            recovery_ms,
            ..
        } => (action_id, windup_ms, active_ms, recovery_ms),
        other => panic!("expected Started adjacent attack, got {other:?}"),
    };
    assert_eq!(action_id, UNARMED_ACTION_ID);
    assert_eq!((windup_ms, active_ms, recovery_ms), (200.0, 100.0, 100.0));
    let animation = session.character_animation("P").expect("player animation");
    assert_eq!(animation.kind, AnimationClipKind::Attack);
    assert_eq!(animation.clip, UNARMED_ANIMATION_CLIP);
    assert_eq!(animation.frame_count, 4);
    assert_eq!(hp(&session, "TARGET"), 100);

    session.tick();
    assert_eq!(hp(&session, "TARGET"), 100, "windup frame 1 has no hit");
    let windup_animation = session.character_animation("P").expect("windup animation");
    assert_eq!(windup_animation.kind, AnimationClipKind::Attack);
    assert_eq!(windup_animation.frame_index, 1);

    session.tick();
    assert!(hp(&session, "TARGET") < 100, "active window applies damage");
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::ActionAttackActive { action_id, .. } if *action_id == UNARMED_ACTION_ID
    )));

    session.tick();
    let recovery_animation = session
        .character_animation("P")
        .expect("recovery animation");
    assert_eq!(recovery_animation.kind, AnimationClipKind::Attack);
    assert_eq!(recovery_animation.frame_index, 3);
    session.tick();
    assert_eq!(
        session.combat().attack_snapshot(1).unwrap().phase,
        AttackPhase::Cooldown
    );
    assert_eq!(
        session.character_animation("P").unwrap().kind,
        AnimationClipKind::Idle
    );

    // The damaged hostile target must not idle: it receives an Attack
    // controller, approaches if needed, and damages the player in return.
    let mut retaliated = false;
    for _ in 0..30 {
        if hp(&session, "P") < 100 {
            retaliated = true;
            break;
        }
        session.tick();
    }
    assert!(retaliated, "enemy should retaliate and damage the player");
    assert_eq!(
        actor_controller_label(&session, "TARGET"),
        opensoulbringer::ai::ControllerLabel::Attack
    );
    assert!(
        !session.recent_combat_events().is_empty(),
        "combat events remain observable"
    );
}

#[test]
fn far_target_still_reports_out_of_range() {
    let fixture = combat_fixture();
    let mut session = session(&fixture, 125);
    let far = spawn_character(&mut session, "FAR", 400, 282, 100);
    assert!(matches!(
        session.target_select("FAR"),
        opensoulbringer::session::TargetSelectionOutcome::Selected { .. }
    ));
    assert_eq!(
        session.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfRange {
            target: far,
            target_name: "FAR".to_owned(),
            range: opensoulbringer::session::PLAYER_ATTACK_RANGE,
        }
    );
    assert_eq!(hp(&session, "FAR"), 100);
}

#[test]
fn equipped_weapon_default_action_drives_animation_damage_and_death() {
    let fixture = combat_fixture();
    let mut session = session(&fixture, 126);
    spawn_character(&mut session, "TARGET", 222, 282, 20);
    session
        .execute_action("AwardOb", &["P", "knife", "knife", "1"])
        .expect("award knife");
    let knife = session
        .character_inventory("P")
        .expect("P inventory")
        .find_backpack_item(session.items(), session.item_db(), "knife")
        .expect("find knife")
        .expect("knife in backpack");
    session.equip_item("P", knife).expect("equip knife");
    let player_id = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id;
    let default = session
        .resolve_default_attack_profile_for_character(player_id)
        .expect("equipped weapon default profile");
    assert_eq!(default.action_id, 512);

    let started = session.player_attack_current();
    match started {
        PlayerAttackOutcome::Started {
            action_id,
            frame_index,
            windup_ms,
            active_ms,
            recovery_ms,
            ..
        } => {
            assert_eq!(action_id, 512);
            assert_eq!(frame_index, 15);
            assert_eq!((windup_ms, active_ms, recovery_ms), (400.0, 200.0, 200.0));
        }
        other => panic!("expected decoded weapon action start, got {other:?}"),
    }
    let animation = session.character_animation("P").expect("player animation");
    assert_eq!(animation.kind, AnimationClipKind::Attack);
    assert_eq!(animation.clip, "weapon_action_15");
    assert_eq!(animation.frame_count, 8);
    assert_eq!(hp(&session, "TARGET"), 20);

    for _ in 0..3 {
        session.tick();
    }
    assert_eq!(hp(&session, "TARGET"), 20);
    assert_eq!(
        session.character_animation("P").unwrap().clip,
        "weapon_action_15"
    );
    session.tick();
    assert_eq!(hp(&session, "TARGET"), 0);
    assert!(session.combat_target().is_none(), "dead target is cleared");
    assert!(
        session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::DamageApplied { died: true, .. }))
    );
    assert!(
        session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::DeathAnimation { .. }))
    );
    let death = session
        .character_animation("TARGET")
        .expect("target animation");
    assert_eq!(death.kind, AnimationClipKind::Death);
    assert!(death.dead);
    let target_actor = session
        .game_snapshot()
        .ai
        .actors
        .into_iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert!(!target_actor.alive);
    assert!(target_actor.controllers.is_empty());
}

#[test]
fn wander_attack_on_sight_enemy_engages_and_attacks_without_being_damaged() {
    let fixture = combat_fixture();
    let mut session = session(&fixture, 127);
    spawn_character(&mut session, "TARGET", 182, 80, 100);
    session
        .execute_action("WanderButAttackOnSight", &["TARGET"])
        .expect("issue attack-on-sight wander");
    assert_eq!(
        actor_controller_label(&session, "TARGET"),
        opensoulbringer::ai::ControllerLabel::Wander
    );
    assert_eq!(hp(&session, "P"), 100);

    let mut attacked = false;
    for _ in 0..40 {
        session.tick();
        if hp(&session, "P") < 100 {
            attacked = true;
            break;
        }
    }
    assert!(
        attacked,
        "attack-on-sight enemy must engage and damage the player without being hit first"
    );
    assert_eq!(
        actor_controller_label(&session, "TARGET"),
        opensoulbringer::ai::ControllerLabel::Attack
    );
    let target_actor = session
        .game_snapshot()
        .ai
        .actors
        .into_iter()
        .find(|actor| actor.script_name == "TARGET")
        .expect("TARGET actor");
    assert!(!target_actor.idle, "enemy must not idle in combat");
    assert!(target_actor.target.is_some());
    assert!(
        session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .iter()
            .any(|request| request.style.script_name() == "attackdemo2")
    );
}
