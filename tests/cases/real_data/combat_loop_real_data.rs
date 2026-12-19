//! Real-data close-range combat loop tests for the Eriv brigand encounter
//! (#124). Run with `SOULBRINGER_GAME_DIR` and `--features real-data -- --ignored`.

use std::path::PathBuf;

use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::combat::{CombatEvent, UNARMED_ACTION_ID, UNARMED_ANIMATION_CLIP};
use opensoulbringer::entity::{CharacterId, WorldPosition};
use opensoulbringer::session::{
    GameSession, PlayerAttackOutcome, SessionConfig, TargetSelectionOutcome,
};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root")
}

fn eriv_session(seed: u64) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(game_root()).with_seed(seed)).expect("session");
    session.load_map("eriv").expect("load eriv");
    session.tick();
    session
}

fn move_player_next_to(session: &mut GameSession, target_name: &str, offset_x: i32) -> CharacterId {
    let target = session
        .entities()
        .find_character_by_name(target_name)
        .expect("target character")
        .clone();
    let x = (i32::from(target.position.x) + offset_x).clamp(0, i32::from(u16::MAX)) as u16;
    let y = target.position.y;
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(target.position.z);
    if let Ok(player) = session.entities_mut().character_by_name_mut("P") {
        player.position = WorldPosition::new(x, y, z);
        player.facing = 0.0;
    }
    target.id
}

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

fn actor_name(session: &GameSession, name: &str) -> opensoulbringer::ai::ActorSnapshot {
    session
        .game_snapshot()
        .ai
        .actors
        .into_iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case(name))
        .expect("AI actor")
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_eriv_close_range_combat_animates_damages_retaliates_and_kills() {
    let mut session = eriv_session(7);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .max_hp = 500;
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .hp = 500;
    let brigand_id = move_player_next_to(&mut session, "ER_BRIG_2", -80);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .facing = 0.0;

    assert!(matches!(
        session.target_select("ER_BRIG_2"),
        TargetSelectionOutcome::Selected { .. }
    ));
    let info = session.combat_target_info().expect("target info");
    assert!(
        info.in_range,
        "80-unit adjacent Eriv brigand must be in contact range"
    );

    let started = session.player_attack_current();
    let (action_id, windup_ms) = match started {
        PlayerAttackOutcome::Started {
            action_id,
            windup_ms,
            ..
        } => (action_id, windup_ms),
        other => panic!("expected started unarmed action attack, got {other:?}"),
    };
    assert_eq!(action_id, UNARMED_ACTION_ID);
    assert_eq!(windup_ms, 200.0);
    let animation = session.character_animation("P").expect("player animation");
    assert_eq!(animation.kind, AnimationClipKind::Attack);
    assert_eq!(animation.clip, UNARMED_ANIMATION_CLIP);
    assert_eq!(animation.frame_count, 4);
    assert_eq!(character_hp(&session, "ER_BRIG_2"), 100);

    session.tick();
    assert_eq!(character_hp(&session, "ER_BRIG_2"), 100);
    let windup_animation = session.character_animation("P").expect("windup animation");
    assert_eq!(windup_animation.kind, AnimationClipKind::Attack);
    assert_eq!(windup_animation.frame_index, 1);
    session.tick();
    let hp_after_hit = character_hp(&session, "ER_BRIG_2");
    assert!(hp_after_hit < 100, "active window applies real damage");
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::ActionAttackActive { action_id, .. } if *action_id == UNARMED_ACTION_ID
    )));
    let active_animation = session.character_animation("P").expect("active animation");
    assert_eq!(active_animation.kind, AnimationClipKind::Attack);
    assert_eq!(active_animation.frame_index, 2);
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::DamageApplied { target, died: false, .. } if *target == brigand_id.0
    )));

    // The brigand was a wandering attack-on-sight enemy; after being damaged
    // it must not stay idle: it acquires/keeps the player target and attacks.
    let mut retaliated = false;
    for _ in 0..40 {
        if character_hp(&session, "P") < 500 {
            retaliated = true;
            break;
        }
        session.tick();
    }
    assert!(
        retaliated,
        "Eriv brigand should retaliate and hurt the player"
    );
    let brigand_actor = actor_name(&session, "ER_BRIG_2");
    assert!(!brigand_actor.idle, "damaged enemy must not idle in combat");
    assert_eq!(
        brigand_actor.active_controller,
        opensoulbringer::ai::ControllerLabel::Attack
    );
    assert!(brigand_actor.target.is_some());
    assert!(
        session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .iter()
            .any(|request| request.style.script_name() == "attackdemo2")
    );

    // Continue the real encounter until the brigand dies.
    let player_id = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id;
    let mut killed = false;
    for _ in 0..300 {
        if session
            .entities()
            .find_character(brigand_id)
            .is_none_or(|character| !character.is_alive())
        {
            killed = true;
            break;
        }
        let busy = session
            .combat()
            .attack_snapshot(player_id.0)
            .is_some_and(|slot| slot.busy);
        if !busy {
            if let (Some(player), Some(brigand)) = (
                session.entities().find_character(player_id),
                session.entities().find_character(brigand_id),
            ) {
                let dx = f32::from(brigand.position.x) - f32::from(player.position.x);
                let dy = f32::from(brigand.position.y) - f32::from(player.position.y);
                if dx != 0.0 || dy != 0.0 {
                    if let Ok(player) = session.entities_mut().character_mut(player_id) {
                        player.facing = dy.atan2(dx);
                    }
                }
            }
            let _ = session.player_attack_current();
        }
        session.tick();
    }
    assert!(killed, "player should be able to kill the Eriv brigand");
    assert_eq!(character_hp(&session, "ER_BRIG_2"), 0);
    assert!(session.combat_target().is_none());
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::DamageApplied { target, died: true, .. } if *target == brigand_id.0
    )));
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::DeathAnimation { target, .. } if *target == brigand_id.0
    )));
    let death = session
        .character_animation("ER_BRIG_2")
        .expect("brigand animation");
    assert_eq!(death.kind, AnimationClipKind::Death);
    assert!(death.dead);
    let dead_actor = actor_name(&session, "ER_BRIG_2");
    assert!(!dead_actor.alive);
    assert!(dead_actor.controllers.is_empty());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_eriv_attack_on_sight_brigand_engages_without_damage() {
    let mut session = eriv_session(8);
    let _ = move_player_next_to(&mut session, "ER_BRIG_2", -120);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .facing = 0.0;
    assert_eq!(character_hp(&session, "P"), 100);
    assert_eq!(
        actor_name(&session, "ER_BRIG_2").active_controller,
        opensoulbringer::ai::ControllerLabel::Wander
    );

    let mut attacked = false;
    for _ in 0..40 {
        session.tick();
        if character_hp(&session, "P") < 100 {
            attacked = true;
            break;
        }
    }
    assert!(
        attacked,
        "Eriv brigand must engage and attack on sight without being hit first"
    );
    let actor = actor_name(&session, "ER_BRIG_2");
    assert!(!actor.idle, "attack-on-sight enemy must not idle");
    assert_eq!(
        actor.active_controller,
        opensoulbringer::ai::ControllerLabel::Attack
    );
    assert!(actor.target.is_some());
    assert!(session.presentation().sight_of_player.contains("er_brig_2"));
    assert!(session.presentation().filters.iter().any(|filter| {
        filter.character.eq_ignore_ascii_case("ER_BRIG_2")
            && filter.kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
            && filter.completed
    }));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_eriv_equipped_knife_uses_default_weapon_action_profile() {
    let mut session = eriv_session(9);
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
    let profile = session
        .resolve_default_attack_profile_for_character(player_id)
        .expect("default weapon profile");
    assert!((542..=546).contains(&profile.action_id));
    assert_eq!(
        profile.animation.clip,
        format!("weapon_action_{}", profile.frame_index)
    );
    assert!(profile.animation.total_frames >= 5);
    assert!(profile.windup_ms > 0.0 && profile.active_ms > 0.0 && profile.recovery_ms > 0.0);

    // The player starts at the Eriv pier; spawn a target on the same cell.
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .clone();
    let mut spawn = opensoulbringer::entity::CharacterSpawn::new("PIER_TARGET", "PIER_TARGET");
    spawn.position = WorldPosition::new(
        player.position.x.saturating_add(40),
        player.position.y,
        player.position.z,
    );
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn target");
    session
        .entities_mut()
        .character_mut(player_id)
        .expect("P")
        .facing = 0.0;
    assert!(matches!(
        session.target_select("PIER_TARGET"),
        TargetSelectionOutcome::Selected { .. }
    ));
    let started = session.player_attack_current();
    match started {
        PlayerAttackOutcome::Started {
            action_id,
            windup_ms,
            active_ms,
            recovery_ms,
            ..
        } => {
            assert_eq!(action_id, profile.action_id);
            assert_eq!(windup_ms, profile.windup_ms);
            assert_eq!(active_ms, profile.active_ms);
            assert_eq!(recovery_ms, profile.recovery_ms);
        }
        other => panic!("expected equipped weapon action start, got {other:?}"),
    }
    let animation = session.character_animation("P").expect("player animation");
    assert_eq!(animation.kind, AnimationClipKind::Attack);
    assert_eq!(animation.clip, profile.animation.clip);
    assert_eq!(animation.frame_count, profile.animation.total_frames);
}
