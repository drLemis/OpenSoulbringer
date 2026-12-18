use std::fs;
use std::path::PathBuf;

use crate::common::Fixture;
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::dialogue::Profile;
use opensoulbringer::entity::{
    CharacterDefinition, CharacterId, CharacterSpawn, EP_LEVEL_THRESHOLDS, EntityStore,
    ObjectSpawn, WorldPosition, ep_level_threshold,
};
use opensoulbringer::session::{GameSession, SessionConfig};

fn demo_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session");
    session.load_map("demo").expect("load demo");
    session
}

#[allow(clippy::too_many_arguments)]
fn minimal_obj_line(
    id: &str,
    class: u16,
    value: i32,
    durability: i32,
    max_stack: u8,
    charges: u16,
) -> String {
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
    tokens[40] = charges.to_string();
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

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

#[test]
fn update_order_is_newest_first_for_entities_and_ai_actors() {
    // Direct entity store: newest spawned character/object visits first, while
    // snapshots/save records remain ascending stable ID.
    let mut store = EntityStore::new();
    let c1 = store
        .spawn_character(CharacterSpawn::new("C1", "c1"))
        .unwrap();
    let c2 = store
        .spawn_character(CharacterSpawn::new("C2", "c2"))
        .unwrap();
    let c3 = store
        .spawn_character(CharacterSpawn::new("C3", "c3"))
        .unwrap();
    let o1 = store.spawn_object(ObjectSpawn::new("o1", "o1")).unwrap();
    let o2 = store.spawn_object(ObjectSpawn::new("o2", "o2")).unwrap();
    let report = store.tick();
    assert_eq!(report.character_update_order, vec![c3, c2, c1]);
    assert_eq!(report.object_update_order, vec![o2, o1]);
    let snapshot = store.snapshot();
    assert_eq!(
        snapshot
            .characters
            .iter()
            .map(|character| character.id)
            .collect::<Vec<_>>(),
        vec![c1, c2, c3]
    );
    assert_eq!(
        snapshot
            .objects
            .iter()
            .map(|object| object.id)
            .collect::<Vec<_>>(),
        vec![o1, o2]
    );

    // AI actor list: prepend insertion order => newest actor updates first.
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 5);
    let p_actor = session
        .ai()
        .find_actor_by_name("P")
        .expect("P actor after sync");
    spawn_character(&mut session, "NEWER_A", 300, 300, 100, 100);
    spawn_character(&mut session, "NEWER_B", 320, 300, 100, 100);
    session.tick();
    let newer_b = session
        .ai()
        .find_actor_by_name("NEWER_B")
        .expect("NEWER_B actor");
    let newer_a = session
        .ai()
        .find_actor_by_name("NEWER_A")
        .expect("NEWER_A actor");
    assert!(newer_b.0 > newer_a.0 && newer_a.0 > p_actor.0);
    assert_eq!(
        session.ai().clock().last_update_order,
        vec![newer_b, newer_a, p_actor]
    );
}

#[test]
fn combat_relation_from_cinfo_blocks_damage_before_rng_and_normalizes_minus_one() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 17);
    spawn_character(&mut session, "TARGET", 220, 282, 100, 100);

    // Normal attack on an unregistered profile: damage_relation returns -1,
    // which normalizes to 0 and allows the +0x198 contact hit (base 30).
    session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect("attack command");
    for _ in 0..10 {
        session.tick();
        if character_hp(&session, "TARGET") < 100 {
            break;
        }
    }
    assert_eq!(character_hp(&session, "TARGET"), 70);

    // Register a cinfo profile with relation 3 and map the target to it:
    // damage is blocked before HP change and before any RNG roll.
    let warded_id = spawn_character(&mut session, "WARDED", 240, 282, 100, 100);
    let mut warded_profile =
        Profile::new("Fidelity_Warded", "FW", Some("ward.bin"), Some("Warded"));
    warded_profile.relation = 3;
    session
        .dialogue_mut()
        .profiles_mut()
        .register_profile(warded_profile);
    session
        .dialogue_mut()
        .profiles_mut()
        .register_character("WARDED", "Fidelity_Warded")
        .expect("map warded character");
    // Let the first combat attack slot finish its window and cooldown.
    for _ in 0..45 {
        session.tick();
    }
    let rng_before = session.combat_rng_state();
    let requests_before = session
        .game_snapshot()
        .ai_combat
        .recent_attack_requests
        .len();
    session
        .execute_action("AttackDemo2", &["P", "WARDED"])
        .expect("warded attack command");
    for _ in 0..12 {
        session.tick();
    }
    assert_eq!(character_hp(&session, "WARDED"), 100);
    assert_eq!(session.combat_rng_state(), rng_before);
    assert!(
        session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .len()
            > requests_before,
        "attack request should have been emitted"
    );
    assert!(session.recent_combat_events().iter().all(|event| {
        !matches!(
            event,
            CombatEvent::DamageApplied { target, .. } if *target == warded_id.0
        )
    }));
    session
        .execute_action("NormalDamage", &["WARDED", "10"])
        .expect("script damage");
    assert_eq!(character_hp(&session, "WARDED"), 100);

    // SetGoodBad writes the character template field +0x18 and is not the
    // cinfo damage relation: good/bad does not unblock relation 3.
    session
        .entities_mut()
        .define_character(CharacterDefinition::new("WARDED", "Fidelity_Warded"))
        .expect("define template");
    session
        .execute_action("SetGoodBad", &["WARDED", "good"])
        .expect("set good");
    assert_eq!(session.entities().definition("WARDED").unwrap().good_bad, 1);
    assert_eq!(session.entities().character_good_bad("warded"), Some(1));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("WARDED")
            .unwrap()
            .ai
            .alignment,
        Some(opensoulbringer::entity::Alignment::Good)
    );
    session
        .execute_action("SetGoodBad", &["WARDED", "bad"])
        .expect("set bad");
    assert_eq!(session.entities().definition("WARDED").unwrap().good_bad, 0);
    session
        .execute_action("NormalDamage", &["WARDED", "10"])
        .expect("still blocked by relation");
    assert_eq!(character_hp(&session, "WARDED"), 100);
}

#[test]
fn award_ep_thresholds_level_byte_and_skill_points() {
    // Pure threshold table check.
    assert_eq!(EP_LEVEL_THRESHOLDS.len(), 41);
    assert_eq!(ep_level_threshold(1), 75);
    assert_eq!(ep_level_threshold(2), 150);
    assert_eq!(ep_level_threshold(3), 250);
    assert_eq!(ep_level_threshold(40), 250_000);
    assert_eq!(ep_level_threshold(41), 1_250_000);
    assert_eq!(ep_level_threshold(42), 2_250_000);

    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 23);
    let cases = [
        (1u8, 74u32, 1i16, 75u32, 2u8, 1u32),
        (2, 149, 1, 150, 3, 1),
        (3, 249, 1, 250, 4, 1),
        (40, 249_999, 1, 250_000, 41, 1),
        // Manual page 16: level 41 is the highest attainable level.
        (41, 1_249_999, 1, 1_250_000, 41, 0),
        (41, 1_249_999, 300, 1_250_299, 41, 0),
        (1, 0, 300, 300, 4, 3),
    ];
    for (start_level, start_ep, value, end_ep, end_level, gained) in cases {
        {
            let character = session
                .entities_mut()
                .character_by_name_mut("P")
                .expect("P");
            character.ep = start_ep;
            character.set_level(start_level);
            character.flags |= 0x100; // preserve upper template flag bits
        }
        session.set_flag("xp_fidelity", value);
        let points_before = session.skill_points();
        session
            .execute_action("AwardEP", &["xp_fidelity"])
            .expect("AwardEP");
        let character = session.entities().find_character_by_name("P").expect("P");
        assert_eq!(character.ep, end_ep, "ep after {start_level}/{start_ep}");
        assert_eq!(
            character.level(),
            end_level,
            "level after {start_level}/{start_ep}"
        );
        assert_eq!(character.flags & 0xFFFF_FF00, 0x100);
        assert_eq!(
            session.skill_points(),
            points_before + gained * 6,
            "DAT_006b84b4-equivalent points"
        );
        let snapshot = session.game_snapshot();
        let p = snapshot
            .entities
            .characters
            .iter()
            .find(|character| character.script_id == "P")
            .expect("P snapshot");
        assert_eq!(p.ep, end_ep);
        assert_eq!(p.level, end_level);
        assert_eq!(snapshot.skill_points, session.skill_points());
    }

    // Missing flag is ignored (FUN_0060bc14 flag-exists check).
    let points = session.skill_points();
    let ep = session.entities().find_character_by_name("P").unwrap().ep;
    session.remove_flag("xp_fidelity_missing");
    session
        .execute_action("AwardEP", &["xp_fidelity_missing"])
        .expect("missing flag is a no-op");
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().ep,
        ep
    );
    assert_eq!(session.skill_points(), points);
}

#[test]
fn change_xp_writes_only_matching_cinfo_profile_field() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 29);
    session
        .dialogue_mut()
        .profiles_mut()
        .register_profile(Profile::new(
            "Fidelity_Target",
            "FT",
            Some("ft.bin"),
            Some("Target"),
        ));
    session
        .dialogue_mut()
        .profiles_mut()
        .register_profile(Profile::new(
            "Fidelity_Other",
            "FO",
            Some("fo.bin"),
            Some("Other"),
        ));
    session.set_flag("xp_change", 77);
    let ep_before = session.entities().find_character_by_name("P").unwrap().ep;

    session
        .execute_action("ChangeXP", &["Fidelity_Target", "xp_change"])
        .expect("ChangeXP");
    assert_eq!(
        session
            .dialogue()
            .profiles()
            .profile("Fidelity_Target")
            .unwrap()
            .change_xp_value,
        77
    );
    assert_eq!(
        session
            .dialogue()
            .profiles()
            .profile("Fidelity_Other")
            .unwrap()
            .change_xp_value,
        0
    );
    // ChangeXP must not mutate the player's EP field.
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().ep,
        ep_before
    );
    let view = session.game_snapshot().dialogue;
    assert_eq!(view.profile_change_xp.get("fidelity_target"), Some(&77));
    assert_eq!(
        session.pending_rewards()[0],
        opensoulbringer::combat::RewardHook::ChangeXp {
            target: "Fidelity_Target".to_owned(),
            key: "xp_change".to_owned(),
            value: Some(77),
        }
    );

    // Unknown flag key does not write the profile.
    session
        .execute_action("ChangeXP", &["Fidelity_Target", "xp_missing"])
        .expect("missing flag");
    assert_eq!(
        session
            .dialogue()
            .profiles()
            .profile("Fidelity_Target")
            .unwrap()
            .change_xp_value,
        77
    );
}

#[test]
fn session_use_item_applies_immediate_effect_and_consumption_smoke() {
    let fixture = Fixture::new();
    fixture.write_text(
        "data/obj.dat",
        &minimal_obj_line("apple", 2, 3, 100, 50, 0),
    );
    let mut session = demo_session(&fixture, 41);
    session
        .execute_action("AwardOb", &["P", "apple", "Apple", "2"])
        .expect("award apples");
    {
        let p = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        p.set_hp(50);
        p.max_hp = 100;
    }
    let outcome = session
        .use_item("P", "apple")
        .expect("use apple")
        .expect("apple spec");
    assert!(outcome.applied);
    assert_eq!(outcome.consumed_units, 1);
    assert_eq!(character_hp(&session, "P"), 70);
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item(&session.items(), session.item_db(), "apple")
            .unwrap(),
        1
    );
}

