//! Ignored original-data tests for P6.4 wave 1 gameplay fidelity.

use std::path::PathBuf;

use opensoulbringer::inventory::{ActionsFile, AfflictionKind, ItemEffectEvent, load_actions_file};
use opensoulbringer::session::{GameSession, SessionConfig, SessionEvent};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn locate(root: &std::path::Path, name: &str) -> PathBuf {
    let nested = root.join("data").join(name);
    if nested.is_file() {
        return nested;
    }
    let direct = root.join(name);
    if direct.is_file() {
        return direct;
    }
    panic!("{name} not found under {}", root.display());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn actions_real_dat_parses_counts_flags_weapons_and_item_use_records() {
    let root = game_root();
    let path = locate(&root, "actions.dat");
    let file = load_actions_file(&path).expect("parse actions.dat");
    assert_eq!(file.len(), 368);
    assert_eq!(file.min_id(), Some(0));
    assert_eq!(file.max_id(), Some(693));
    assert_eq!(file.item_use_count(), 82);
    assert_eq!(file.item_use_records().len(), 82);
    assert_eq!(file.weapon_action_count(), 182);
    assert_eq!(
        file.records()
            .iter()
            .filter(|record| record.flags != 0)
            .count(),
        160
    );
    assert_eq!(
        file.records()
            .iter()
            .filter(|record| record.label.starts_with("act"))
            .count(),
        335
    );
    assert_eq!(
        file.records()
            .iter()
            .filter(|record| record.object_id.is_none())
            .count(),
        92
    );
    for id in 0..82 {
        let record = file.get(id).expect("item-use record");
        assert!(record.is_item_use());
        let spec = record.item_use_spec().expect("item-use spec");
        assert_eq!(spec.action_id, id as u8);
        assert_eq!(record.object_id.as_deref(), Some(spec.object_id));
        println!(
            "action {id}: {} ({:?})",
            spec.object_id,
            spec.spell.or(spec.message)
        );
    }
    let fireball = file.get(46).expect("mscroll_fireball action");
    assert_eq!(fireball.object_id.as_deref(), Some("mscroll_fireball"));
    assert_eq!(fireball.label, "act100");
    assert_eq!(fireball.spell_label, None);
    assert!(fireball.has_flag(0x800));
    assert_eq!(fireball.raw_tokens.len(), 26);

    // Round trip through bytes yields the same records.
    let bytes = std::fs::read(&path).expect("read actions.dat");
    let reparsed = ActionsFile::parse_bytes(&bytes).expect("parse bytes");
    assert_eq!(reparsed, file);
    println!(
        "actions.dat: {} records, {} item-use, {} weapon actions, ids {}..={}",
        file.len(),
        file.item_use_count(),
        file.weapon_action_count(),
        file.min_id().unwrap(),
        file.max_id().unwrap()
    );
}

fn real_session(root: &std::path::Path, seed: u64) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root).with_seed(seed).without_scripts())
        .expect("session");
    session.load_map("eriv").expect("load eriv");
    session
}

fn award(session: &mut GameSession, object_id: &str, count: &str) {
    session
        .execute_action("AwardOb", &["P", object_id, object_id, count])
        .expect("award real item");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_data_food_potion_scroll_wand_effects_and_deterministic_ticks() {
    let root = game_root();
    let mut session = real_session(&root, 7);
    award(&mut session, "apple", "1");
    award(&mut session, "ptn_heal_l", "1");
    award(&mut session, "ptn_mana_l", "1");
    award(&mut session, "mscroll_fireball", "1");
    award(&mut session, "wand_fireball", "1");
    award(&mut session, "ptn_haste", "1");
    {
        let p = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        p.set_hp(50);
        p.max_hp = 100;
        p.secondary[0] = 10;
    }

    // Real apple: +20 HP and consumed.
    let outcome = session
        .use_item("P", "apple")
        .expect("use apple")
        .expect("apple spec");
    assert_eq!(outcome.spec.action_id, 0);
    assert_eq!(outcome.consumed_units, 1);
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().hp,
        70
    );

    // Real ptn_heal_l: +65 immediate clamps to 100 and starts one timed slot.
    session
        .use_item("P", "ptn_heal_l")
        .expect("use heal")
        .expect("heal spec");
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().hp,
        100
    );
    assert_eq!(session.item_effect_snapshot().timed_effects.len(), 1);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .set_hp(50);

    // Real ptn_mana_l: +75 immediate then one timed mana slot.
    session
        .use_item("P", "ptn_mana_l")
        .expect("use mana")
        .expect("mana spec");
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .secondary[0],
        85
    );

    // Real scroll: consumed, spell cast event recorded.
    let outcome = session
        .use_item("P", "mscroll_fireball")
        .expect("use scroll")
        .expect("scroll spec");
    assert_eq!(outcome.consumed_units, 1);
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

    // Real wand: consumes one charge (5 -> 4) and casts through the wand.
    let outcome = session
        .use_item("P", "wand_fireball")
        .expect("use wand")
        .expect("wand spec");
    assert!(outcome.applied);
    assert!(outcome.charge_consumed);
    let wand_id = session
        .character_inventory("P")
        .unwrap()
        .backpack
        .find_by_id(&session.items(), session.item_db(), "wand_fireball")
        .unwrap()
        .expect("wand");
    assert_eq!(session.items().get_active(wand_id).unwrap().charges, 4);

    // Real ptn_haste: 1000 s status.
    session
        .use_item("P", "ptn_haste")
        .expect("use haste")
        .expect("haste spec");
    assert!(session.item_effects().has_status("P", "haste"));

    // Deterministic ticks: after 2 s the heal slot applies +1 and mana slot
    // applies +1; running the same seed/actions again yields equal runtime
    // and entity state.
    session.advance_ticks(20);
    let snapshot_a = session.item_effect_snapshot();
    let hp_a = session.entities().find_character_by_name("P").unwrap().hp;
    let mana_a = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .secondary[0];
    assert_eq!(hp_a, 51);
    assert_eq!(mana_a, 86);
    assert!(
        snapshot_a
            .recent_events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::TimedEffectTick { .. }))
    );
    assert!(session.events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::TimedEffectTick { .. })
    )));

    let mut replay = real_session(&root, 7);
    award(&mut replay, "apple", "1");
    award(&mut replay, "ptn_heal_l", "1");
    award(&mut replay, "ptn_mana_l", "1");
    award(&mut replay, "mscroll_fireball", "1");
    award(&mut replay, "wand_fireball", "1");
    award(&mut replay, "ptn_haste", "1");
    {
        let p = replay.entities_mut().character_by_name_mut("P").expect("P");
        p.set_hp(50);
        p.max_hp = 100;
        p.secondary[0] = 10;
    }
    for item in [
        "apple",
        "ptn_heal_l",
        "ptn_mana_l",
        "mscroll_fireball",
        "wand_fireball",
        "ptn_haste",
    ] {
        replay.use_item("P", item).expect("replay use");
    }
    replay
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .set_hp(50);
    replay.advance_ticks(20);
    assert_eq!(replay.item_effect_snapshot(), snapshot_a);
    assert_eq!(
        replay.entities().find_character_by_name("P").unwrap().hp,
        hp_a
    );
    assert_eq!(
        replay
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .secondary[0],
        mana_a
    );
    // Sanity: poison affliction constants compiled into the real-data path.
    let _ = AfflictionKind::Poison;
}
