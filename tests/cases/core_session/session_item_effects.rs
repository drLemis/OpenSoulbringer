//! Synthetic session tests for full item-use effects, timed ticks, bombs,
//! spells/wands, statuses, poison/sickness, and message/key hooks.

use crate::common::Fixture;
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::{AfflictionKind, BombKind, ItemEffectEvent};
use opensoulbringer::session::{GameSession, SessionConfig, SessionEvent};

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

fn item_session(fixture: &Fixture, seed: u64) -> GameSession {
    let items = [
        minimal_obj_line("apple", 2, 3, 100, 50, 0),
        minimal_obj_line("ptn_heal_l", 4, 20, 0, 25, 0),
        minimal_obj_line("ptn_mana_l", 4, 20, 0, 25, 0),
        minimal_obj_line("ptn_haste", 4, 70, 0, 25, 0),
        minimal_obj_line("ptn_curing", 4, 80, 0, 25, 0),
        minimal_obj_line("ptn_poison", 4, 5, 0, 25, 0),
        minimal_obj_line("ptn_nomana", 4, 5, 0, 25, 0),
        minimal_obj_line("mshrm_sick", 2, 5, 0, 25, 0),
        minimal_obj_line("mshrm_acid", 2, 3, 0, 50, 0),
        minimal_obj_line("hurt_bomb", 4, 40, 0, 25, 0),
        minimal_obj_line("poison_bomb", 4, 40, 0, 25, 0),
        minimal_obj_line("mscroll_fireball", 4, 80, 0, 4, 0),
        minimal_obj_line("mscroll_haste", 4, 80, 0, 4, 0),
        minimal_obj_line("wand_fireball", 1, 2000, 0, 1, 5),
        minimal_obj_line("flute", 1, 3250, 0, 1, 0),
        minimal_obj_line("tower_key", 1, 1, 0, 1, 0),
        minimal_obj_line("alvaris_key", 1, 1, 0, 1, 0),
        minimal_obj_line("herb_bheal", 2, 4, 0, 50, 0),
    ]
    .join("\r\n");
    fixture.write_text("data/obj.dat", &items);
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn award(session: &mut GameSession, object_id: &str, count: &str) {
    session
        .execute_action("AwardOb", &["P", object_id, object_id, count])
        .expect("award item");
}

fn spawn_target(session: &mut GameSession, name: &str, x: u16, y: u16, hp: i16) {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.hp = hp;
    spawn.max_hp = hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

fn hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

fn mana(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .secondary[0]
}

#[test]
fn session_food_potion_timed_ticks_status_and_mana_drain() {
    let fixture = Fixture::new();
    let mut session = item_session(&fixture, 101);
    award(&mut session, "apple", "1");
    award(&mut session, "ptn_heal_l", "1");
    award(&mut session, "ptn_mana_l", "1");
    award(&mut session, "ptn_haste", "1");
    award(&mut session, "ptn_nomana", "1");
    {
        let p = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        p.set_hp(50);
        p.max_hp = 100;
        p.secondary[0] = 10;
    }
    // Food: immediate +20, no timed slots.
    let outcome = session
        .use_item("P", "apple")
        .expect("use apple")
        .expect("spec");
    assert_eq!(outcome.spec.action_id, 0);
    assert_eq!(hp(&session, "P"), 70);
    assert!(session.item_effect_snapshot().timed_effects.is_empty());

    // Heal potion: immediate +65 clamps to 100, one timed heal slot.
    let outcome = session
        .use_item("P", "ptn_heal_l")
        .expect("use heal")
        .expect("spec");
    assert_eq!(outcome.spec.timed_heal_effects, 1);
    assert_eq!(hp(&session, "P"), 100);
    assert_eq!(session.item_effect_snapshot().timed_effects.len(), 1);
    // Lower HP to observe deterministic timed tick (0.5/s -> +1 every 2 s).
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .set_hp(50);
    session.advance_ticks(20);
    assert_eq!(hp(&session, "P"), 51);

    // Mana potion: immediate +75 (10 -> 85), one timed mana slot; after 2 s
    // the timed slot adds +1 (0.5/s fractional accumulation).
    let outcome = session
        .use_item("P", "ptn_mana_l")
        .expect("use mana")
        .expect("spec");
    assert_eq!(outcome.spec.mana_restore, 75);
    assert_eq!(mana(&session, "P"), 85);
    session.advance_ticks(20);
    assert_eq!(mana(&session, "P"), 86);

    // Haste potion adds the 1000 s status and one 100 s timed slot.
    let outcome = session
        .use_item("P", "ptn_haste")
        .expect("use haste")
        .expect("spec");
    assert_eq!(outcome.spec.status_name, Some("haste"));
    let snapshot = session.game_snapshot();
    assert_eq!(snapshot.item_effects.statuses.len(), 1);
    assert_eq!(snapshot.item_effects.statuses[0].name, "haste");
    assert_eq!(snapshot.item_effects.statuses[0].remaining_ms, 1_000_000);
    assert!(session.item_effects().has_status("P", "haste"));
    assert!(snapshot.item_effects.recent_events.iter().any(
        |event| matches!(event, ItemEffectEvent::StatusApplied { name, .. } if name == "haste")
    ));

    // ptn_nomana drains 15 mana (86 -> 71) and adds a timed status slot.
    let outcome = session
        .use_item("P", "ptn_nomana")
        .expect("use nomana")
        .expect("spec");
    assert_eq!(outcome.spec.mana_drain, 15);
    assert_eq!(mana(&session, "P"), 71);
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::TimedEffectStarted { .. })
    )));
}

#[test]
fn session_poison_sickness_cure_acid_and_stack_consumption() {
    let fixture = Fixture::new();
    let mut session = item_session(&fixture, 202);
    award(&mut session, "ptn_poison", "1");
    award(&mut session, "ptn_curing", "1");
    award(&mut session, "mshrm_sick", "1");
    award(&mut session, "mshrm_acid", "1");
    award(&mut session, "herb_bheal", "2");
    {
        let p = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        p.set_hp(100);
        p.max_hp = 200;
    }

    // Poison potion: two timed status slots + poison affliction (strength 50).
    session
        .use_item("P", "ptn_poison")
        .expect("poison")
        .expect("spec");
    assert!(
        session
            .item_effects()
            .has_affliction("P", AfflictionKind::Poison)
    );
    assert_eq!(session.item_effect_snapshot().timed_effects.len(), 2);
    session.advance_ticks(10);
    assert_eq!(hp(&session, "P"), 50);
    assert!(
        session
            .game_snapshot()
            .item_effects
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::AfflictionTick {
                    kind: AfflictionKind::Poison,
                    damage: 50,
                    ..
                }
            ))
    );
    let player_id = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id
        .0;
    assert!(
        session.recent_combat_events().iter().any(|event| matches!(
            event,
            CombatEvent::DamageApplied {
                target,
                delta: -50,
                hp_before: 100,
                hp_after: 50,
                died: false,
                ..
            } if *target == player_id
        )),
        "timed poison tick must route through CombatState::apply_normal_damage"
    );

    // Curing removes the poison affliction.
    session
        .use_item("P", "ptn_curing")
        .expect("cure")
        .expect("spec");
    assert!(
        !session
            .item_effects()
            .has_affliction("P", AfflictionKind::Poison)
    );
    session.advance_ticks(10);
    assert_eq!(hp(&session, "P"), 50);

    // Sickness ticks without damage.
    session
        .use_item("P", "mshrm_sick")
        .expect("sick")
        .expect("spec");
    assert!(
        session
            .item_effects()
            .has_affliction("P", AfflictionKind::Sickness)
    );
    session.advance_ticks(10);
    assert_eq!(hp(&session, "P"), 50);

    // Acid mushroom deals immediate 50 damage core (`0x459448`, edx=50).
    session
        .use_item("P", "mshrm_acid")
        .expect("acid")
        .expect("spec");
    assert_eq!(hp(&session, "P"), 0);
    assert!(
        session
            .item_effect_snapshot()
            .recent_events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::AcidDamage { amount: 50, .. }))
    );

    // herb_bheal heals +200 and consumes two stack units in one callback.
    {
        let p = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        p.set_hp(10);
        p.max_hp = 500;
    }
    let outcome = session
        .use_item("P", "herb_bheal")
        .expect("bheal")
        .expect("spec");
    assert_eq!(outcome.consumed_units, 2);
    assert_eq!(hp(&session, "P"), 210);
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item(session.items(), session.item_db(), "herb_bheal")
            .unwrap(),
        0
    );
}

#[test]
fn session_bombs_spells_wands_messages_and_key_hooks() {
    let fixture = Fixture::new();
    let mut session = item_session(&fixture, 303);
    spawn_target(&mut session, "TARGET", 220, 282, 100);
    spawn_target(&mut session, "FAR", 1000, 1000, 100);
    award(&mut session, "hurt_bomb", "1");
    award(&mut session, "poison_bomb", "1");
    award(&mut session, "mscroll_fireball", "1");
    award(&mut session, "mscroll_haste", "1");
    award(&mut session, "wand_fireball", "1");
    award(&mut session, "flute", "1");
    award(&mut session, "tower_key", "1");
    award(&mut session, "alvaris_key", "1");

    // Hurt bomb arms at the player and detonates after 1 s, damaging nearby
    // TARGET by 30 but not FAR.
    session
        .use_item("P", "hurt_bomb")
        .expect("bomb")
        .expect("spec");
    assert_eq!(session.item_effect_snapshot().bombs.len(), 1);
    assert_eq!(camera_armed_kind(&session), Some(BombKind::Hurt));
    session.advance_ticks(9);
    assert_eq!(hp(&session, "TARGET"), 100);
    session.tick();
    assert_eq!(hp(&session, "TARGET"), 70);
    assert_eq!(hp(&session, "FAR"), 100);
    assert!(session.item_effect_snapshot().bombs.is_empty());
    let target_id = session
        .entities()
        .find_character_by_name("TARGET")
        .expect("TARGET")
        .id
        .0;
    assert!(
        session.recent_combat_events().iter().any(|event| matches!(
            event,
            CombatEvent::DamageApplied {
                target,
                delta: -30,
                hp_before: 100,
                hp_after: 70,
                died: false,
                ..
            } if *target == target_id
        )),
        "bomb detonation damage must route through CombatState::apply_normal_damage"
    );
    assert!(
        session
            .game_snapshot()
            .item_effects
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::BombDamage { target, amount: 30, hp_after: 70, .. }
                    if target == "TARGET"
            ))
    );

    // Poison bomb damages and poisons nearby TARGET.
    session
        .use_item("P", "poison_bomb")
        .expect("poison bomb")
        .expect("spec");
    session.advance_ticks(10);
    assert!(hp(&session, "TARGET") < 70);
    assert!(
        session
            .item_effects()
            .has_affliction("TARGET", AfflictionKind::Poison)
    );

    // Scroll: consumes one unit, casts fireball; haste scroll adds status.
    let outcome = session
        .use_item("P", "mscroll_fireball")
        .expect("scroll")
        .expect("spec");
    assert_eq!(outcome.consumed_units, 1);
    assert_eq!(outcome.spec.spell, Some("fireball"));
    assert!(
        session
            .game_snapshot()
            .item_effects
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::SpellCast { spell, source, .. }
                    if spell == "fireball" && source == "scroll"
            ))
    );
    session
        .use_item("P", "mscroll_haste")
        .expect("haste scroll")
        .expect("spec");
    assert!(session.item_effects().has_status("P", "haste"));

    // Wand: consumes one charge, casts fireball; empty wand does nothing.
    let outcome = session
        .use_item("P", "wand_fireball")
        .expect("wand")
        .expect("spec");
    assert!(outcome.applied);
    assert!(outcome.charge_consumed);
    assert!(
        session
            .game_snapshot()
            .item_effects
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::SpellCast { spell, source, .. }
                    if spell == "fireball" && source == "wand"
            ))
    );
    let wand_id = session
        .character_inventory("P")
        .unwrap()
        .backpack
        .find_by_id(session.items(), session.item_db(), "wand_fireball")
        .unwrap()
        .expect("wand");
    assert_eq!(session.items().get_active(wand_id).unwrap().charges, 4);
    session.items_mut().get_mut(wand_id).unwrap().charges = 0;
    let outcome = session
        .use_item("P", "wand_fireball")
        .expect("empty wand")
        .expect("spec");
    assert!(!outcome.applied);

    // Flute message and key/door hooks (alvaris_key has an empty callback).
    session
        .use_item("P", "flute")
        .expect("flute")
        .expect("spec");
    assert_eq!(session.item_effects().messages(), &["BFLUTE1".to_owned()]);
    let events_before = session.pending_events().len();
    session
        .use_item("P", "tower_key")
        .expect("key")
        .expect("spec");
    assert!(
        session.pending_events()[events_before..]
            .iter()
            .any(|event| matches!(
                event,
                SessionEvent::ItemEffect(ItemEffectEvent::KeyDoorHook { marker, .. })
                    if marker == "nf_tdoor"
            ))
    );
    let events_before = session.pending_events().len();
    session
        .use_item("P", "alvaris_key")
        .expect("empty key")
        .expect("spec");
    assert!(
        session.pending_events()[events_before..]
            .iter()
            .all(|event| !matches!(
                event,
                SessionEvent::ItemEffect(ItemEffectEvent::KeyDoorHook { .. })
            ))
    );
}

fn camera_armed_kind(session: &GameSession) -> Option<BombKind> {
    session
        .item_effect_snapshot()
        .bombs
        .first()
        .map(|bomb| bomb.kind)
}
