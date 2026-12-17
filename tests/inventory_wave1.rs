//! Synthetic tests for the `actions.dat` parser and item-use runtime effects.

use opensoulbringer::combat::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, ATTACK_WRAPPER_COOLDOWN_JITTER_MS, ATTACK_WRAPPER_COOLDOWN_MS,
    ATTACK_WRAPPER_ENGAGE_DISTANCE, ATTACK_WRAPPER_WINDOW_MS,
};
use opensoulbringer::inventory::{
    ACTION_FLAG_TOKEN6, ACTION_FLAG_TOKEN24, ActionError, ActionsFile, AfflictionKind,
    BOMB_FUSE_MS, BombKind, ITEM_USE_OBJECT_IDS, ItemEffectEvent, ItemEffectRuntime,
    ItemEffectTickAction, MAX_TIMED_EFFECTS, TIMED_EFFECT_TICK_MS, TimedEffectKind, WeaponClass,
    item_use_spec,
};

fn action_line(
    id: i32,
    object: &str,
    label: &str,
    sound: &str,
    param5: i32,
    flag6: u8,
    flag7: u8,
    weapon: &str,
    param15: u16,
    capture: &str,
    param17: i32,
    param18: u16,
    param19: i32,
    spell: &str,
    flag21: u8,
    flag24: u8,
) -> String {
    format!(
        "START {id} {object} {label} {sound} {param5} {flag6} {flag7} 0 0 0 0 0 0 {weapon} {param15} {capture} {param17} {param18} {param19} {spell} {flag21} 0 0 {flag24} END"
    )
}

#[test]
fn actions_parser_reads_verified_fields_flags_and_preserves_opaque_tokens() {
    let text = [
        action_line(
            42,
            "mscroll_fireball",
            "act100",
            "ad0000",
            25,
            1,
            0,
            "M2H",
            3,
            "MS2JA1",
            7,
            8,
            9,
            "Storms",
            1,
            1,
        ),
        action_line(
            600, "#", "act001", "#", 0, 0, 1, "MSL", 0, "#", 131, 2, 60, "#", 0, 0,
        ),
    ]
    .join("\n");
    let parsed = ActionsFile::parse_str(&text).expect("parse actions");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed.min_id(), Some(42));
    assert_eq!(parsed.max_id(), Some(600));
    assert!(parsed.contains_id(42));
    assert!(!parsed.contains_id(43));

    let first = parsed.get(42).expect("record 42");
    assert_eq!(first.id, 42);
    assert_eq!(first.object_id.as_deref(), Some("mscroll_fireball"));
    assert_eq!(first.label, "act100");
    assert_eq!(first.sound_key.as_deref(), Some("ad0000"));
    assert_eq!(first.param_5, 25);
    assert_eq!(
        first.flags,
        ACTION_FLAG_TOKEN6 | 0x100 | ACTION_FLAG_TOKEN24
    );
    assert!(first.has_flag(ACTION_FLAG_TOKEN6));
    assert!(first.has_flag(0x100));
    assert!(first.has_flag(ACTION_FLAG_TOKEN24));
    assert_eq!(first.weapon_class, WeaponClass::TwoHand.value());
    assert_eq!(first.weapon_class_enum(), WeaponClass::TwoHand);
    assert_eq!(first.param_15, 3);
    assert_eq!(first.capture.as_deref(), Some("MS2JA1"));
    assert_eq!(first.param_17, 7);
    assert_eq!(first.param_18, 8);
    assert_eq!(first.param_19, 9);
    assert_eq!(first.spell_label.as_deref(), Some("Storms"));
    assert_eq!(first.flag_tokens.len(), 12);
    assert_eq!(first.flag_token(6), Some(1));
    assert_eq!(first.flag_token(7), Some(0));
    assert_eq!(first.flag_token(21), Some(1));
    assert_eq!(first.raw_tokens.len(), 26);
    assert_eq!(first.raw_tokens[3], "act100");
    assert_eq!(first.raw_tokens[20], "Storms");
    assert_eq!(first.line, 1);

    let second = parsed.get(600).expect("record 600");
    assert_eq!(second.object_id, None);
    assert_eq!(second.sound_key, None);
    assert_eq!(second.capture, None);
    assert_eq!(second.spell_label, None);
    assert_eq!(second.flags, 0x01);
    assert_eq!(second.weapon_class_enum(), WeaponClass::Missile);
    assert_eq!(second.param_17, 131);
    assert!(!second.is_item_use());

    let timing = first.attack_timing();
    assert_eq!(timing.action_id, 42);
    assert_eq!(timing.approach_distance, ATTACK_WRAPPER_ENGAGE_DISTANCE);
    assert_eq!(timing.attack_distance, ATTACK_WRAPPER_ATTACK_DISTANCE);
    assert_eq!(timing.window_ms, ATTACK_WRAPPER_WINDOW_MS);
    assert_eq!(timing.cooldown_base_ms, ATTACK_WRAPPER_COOLDOWN_MS);
    assert_eq!(timing.cooldown_jitter_ms, ATTACK_WRAPPER_COOLDOWN_JITTER_MS);
    assert_eq!(timing.cooldown_range_ms(), (2500.0, 3600.0));
    assert_eq!(timing.capture.as_deref(), Some("MS2JA1"));
    assert_eq!(timing.param_19, 9);

    // All 82 item-use records resolve to the static object mapping.
    let item_lines: Vec<String> = (0..82)
        .map(|id| {
            action_line(
                id,
                ITEM_USE_OBJECT_IDS[id as usize],
                "act035",
                "ad0000",
                0,
                0,
                0,
                "#",
                1,
                "MOAL1",
                160,
                0,
                0,
                "#",
                1,
                0,
            )
        })
        .collect();
    let items = ActionsFile::parse_str(&item_lines.join("\n")).expect("parse item actions");
    assert_eq!(items.item_use_count(), 82);
    assert_eq!(items.item_use_records().len(), 82);
    for id in 0..82 {
        let record = items.get(id).expect("item record");
        assert_eq!(
            record.object_id.as_deref(),
            Some(ITEM_USE_OBJECT_IDS[id as usize])
        );
        assert_eq!(record.item_use_spec(), item_use_spec(id as u8));
    }
}

#[test]
fn actions_parser_rejects_malformed_and_truncated_records() {
    let valid = action_line(
        1, "apple", "act035", "ad0000", 0, 0, 0, "#", 1, "MOAL1", 160, 0, 0, "#", 1, 0,
    );
    assert!(ActionsFile::parse_str(&valid).is_ok());
    assert!(ActionsFile::parse_str("").unwrap().is_empty());
    assert!(ActionsFile::parse_str("\n\n").unwrap().is_empty());

    assert!(matches!(
        ActionsFile::parse_str("NOPE 1 apple act035"),
        Err(ActionError::MissingStart { line: 1 })
    ));
    let mut truncated = valid.split_whitespace().collect::<Vec<_>>();
    truncated.remove(25);
    assert!(matches!(
        ActionsFile::parse_str(&truncated.join(" ")),
        Err(ActionError::TruncatedRecord {
            token_count: 25,
            ..
        })
    ));
    let mut missing_end = valid.split_whitespace().collect::<Vec<_>>();
    missing_end[25] = "STOP";
    assert!(matches!(
        ActionsFile::parse_str(&missing_end.join(" ")),
        Err(ActionError::MissingEnd { .. })
    ));
    let extra = format!("{valid} EXTRA");
    assert!(matches!(
        ActionsFile::parse_str(&extra),
        Err(ActionError::UnexpectedTokenCount { .. })
    ));
    let bad_id = valid.replacen("START 1 ", "START nope ", 1);
    assert!(matches!(
        ActionsFile::parse_str(&bad_id),
        Err(ActionError::InvalidInteger { field: "id", .. })
    ));
    let bad_param = valid.replacen(
        "START 1 apple act035 ad0000 0 ",
        "START 1 apple act035 ad0000 x ",
        1,
    );
    assert!(matches!(
        ActionsFile::parse_str(&bad_param),
        Err(ActionError::InvalidInteger {
            field: "param_5",
            ..
        })
    ));
    let bad_flag = valid.replacen(
        "START 1 apple act035 ad0000 0 0 ",
        "START 1 apple act035 ad0000 0 2 ",
        1,
    );
    assert!(matches!(
        ActionsFile::parse_str(&bad_flag),
        Err(ActionError::InvalidFlag { .. })
    ));
    let duplicate = format!("{valid}\n{valid}");
    assert!(matches!(
        ActionsFile::parse_str(&duplicate),
        Err(ActionError::DuplicateId { id: 1, .. })
    ));
    // Missing tokens on a later line reports the right line number.
    let later = format!("{valid}\nSTART 2 apple");
    match ActionsFile::parse_str(&later) {
        Err(ActionError::TruncatedRecord { line, .. }) => assert_eq!(line, 2),
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn item_effect_runtime_timed_heal_mana_status_and_expiration_are_deterministic() {
    let mut runtime = ItemEffectRuntime::new();
    // ptn_heal_f: 4 timed heal slots, strength 0.5, 100 s.
    let heal_f = item_use_spec(9).unwrap();
    let events = runtime.apply_item_use("P", &heal_f);
    assert_eq!(runtime.timed_effect_count(), 4);
    assert!(matches!(
        events[0],
        ItemEffectEvent::TimedEffectStarted {
            kind: TimedEffectKind::Heal,
            slot: 0,
            strength_milli: 500,
            duration_ms: 100_000,
            ..
        }
    ));
    assert_eq!(runtime.timed_effects().len(), 4);
    assert!(runtime.statuses().is_empty());

    // First simulated second: 4 slots * 0.5 = 2.0 fractional total across
    // slots; each slot yields 0.5 and stores its fraction. No integer heal.
    let tick = runtime.tick(TIMED_EFFECT_TICK_MS);
    assert!(tick.actions.is_empty());
    // Second second: each slot's stored 0.5 crosses 1.0 => four +1 heals.
    let tick = runtime.tick(TIMED_EFFECT_TICK_MS);
    let total: i32 = tick
        .actions
        .iter()
        .map(|action| match action {
            ItemEffectTickAction::Heal { amount, .. } => *amount,
            other => panic!("unexpected action {other:?}"),
        })
        .sum();
    assert_eq!(total, 4);

    // Mana tier: ptn_mana_g creates 3 slots; same 1-second cadence.
    let mana_g = item_use_spec(12).unwrap();
    runtime.apply_item_use("P", &mana_g);
    assert_eq!(runtime.timed_effect_count(), 7);
    let tick = runtime.tick(1_000);
    assert_eq!(
        tick.actions
            .iter()
            .filter(|action| matches!(action, ItemEffectTickAction::Mana { .. }))
            .count(),
        0
    );
    let tick = runtime.tick(1_000);
    assert_eq!(
        tick.actions
            .iter()
            .filter(|action| matches!(action, ItemEffectTickAction::Mana { .. }))
            .count(),
        3
    );
    // 98 more seconds expire all 100 s slots.
    let tick = runtime.tick(98_000);
    assert!(
        tick.events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::TimedEffectExpired { .. }))
    );
    assert_eq!(runtime.timed_effect_count(), 0);

    // Haste status: 32-slot array duration 1000 s, refresh keeps one entry.
    let haste = item_use_spec(14).unwrap();
    runtime.apply_item_use("P", &haste);
    assert_eq!(runtime.statuses().len(), 1);
    assert!(runtime.has_status("P", "haste"));
    assert_eq!(runtime.statuses()[0].remaining_ms, 1_000_000);
    assert_eq!(runtime.timed_effect_count(), 1);
    runtime.apply_item_use("P", &haste);
    assert_eq!(runtime.statuses().len(), 1);
    let _tick = runtime.tick(999_000);
    assert!(runtime.has_status("P", "haste"));
    assert_eq!(runtime.timed_effects().len(), 0);
    let tick = runtime.tick(1_000);
    assert!(!runtime.has_status("P", "haste"));
    assert!(tick.events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::StatusExpired { name, .. } if name == "haste"
    )));

    // Capacity: 100 timed slots, the 101st is rejected without growing.
    let mut full = ItemEffectRuntime::new();
    for _ in 0..25 {
        full.apply_item_use("P", &heal_f); // 4 slots each = 100
    }
    assert_eq!(full.timed_effect_count(), MAX_TIMED_EFFECTS);
    let events = full.apply_item_use("P", &heal_f);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::TimedEffectRejected { .. }))
    );
    assert_eq!(full.timed_effect_count(), MAX_TIMED_EFFECTS);
    assert_eq!(full.snapshot().timed_effect_rejections, 4);
    let _ = tick;
}

#[test]
fn item_effect_runtime_poison_sickness_cure_drunk_and_snapshot() {
    let mut runtime = ItemEffectRuntime::new();
    // ptn_poison: 2 timed status slots + poison affliction strength 50.
    let poison = item_use_spec(18).unwrap();
    let events = runtime.apply_item_use("P", &poison);
    assert_eq!(runtime.timed_effect_count(), 2);
    assert!(runtime.has_affliction("P", AfflictionKind::Poison));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::AfflictionApplied { .. }))
    );
    assert_eq!(runtime.afflictions()[0].tick_damage(), 50);

    // One second ticks both timed status slots and poison damage.
    let tick = runtime.tick(1_000);
    assert!(
        tick.actions
            .iter()
            .any(|action| matches!(action, ItemEffectTickAction::Damage { amount: 50, .. }))
    );
    assert!(tick.events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::AfflictionTick {
            kind: AfflictionKind::Poison,
            damage: 50,
            ..
        }
    )));

    // Sickness ticks without damage and is cured by ptn_curing (first
    // matching affliction is poison, then a second curing removes sickness).
    runtime.apply_item_use("P", &item_use_spec(26).unwrap());
    assert!(runtime.has_affliction("P", AfflictionKind::Sickness));
    let cure = item_use_spec(16).unwrap();
    let events = runtime.apply_item_use("P", &cure);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::CureAttempt { removed: true, .. }))
    );
    assert!(!runtime.has_affliction("P", AfflictionKind::Poison));
    assert!(runtime.has_affliction("P", AfflictionKind::Sickness));
    runtime.apply_item_use("P", &cure);
    assert!(!runtime.has_affliction("P", AfflictionKind::Sickness));
    let events = runtime.apply_item_use("P", &cure);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::CureAttempt { removed: false, .. }))
    );

    // Sickness tick event is emitted with zero damage.
    runtime.apply_item_use("P", &item_use_spec(26).unwrap());
    let tick = runtime.tick(1_000);
    assert!(tick.events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::AfflictionTick {
            kind: AfflictionKind::Sickness,
            damage: 0,
            ..
        }
    )));

    // Booze/drunk state.
    runtime.apply_item_use("P", &item_use_spec(5).unwrap());
    assert!(runtime.has_affliction("P", AfflictionKind::Drunk));

    // Afflictions expire after 100 s of ticks; drunk has the 1000 s status
    // duration.
    let expired = runtime.tick(100_000);
    assert!(expired.events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::AfflictionExpired {
            kind: AfflictionKind::Sickness,
            ..
        }
    )));
    assert!(!runtime.has_affliction("P", AfflictionKind::Sickness));
    assert!(runtime.has_affliction("P", AfflictionKind::Drunk));
    runtime.tick(1_000_000);
    assert!(runtime.afflictions().is_empty());

    let snapshot = runtime.snapshot();
    assert!(snapshot.tick_count >= 1);
    assert!(!snapshot.recent_events.is_empty());
}

#[test]
fn item_effect_runtime_bombs_spells_messages_and_key_hooks() {
    let mut runtime = ItemEffectRuntime::new();
    // hurt_bomb arms a bomb with deterministic fuse and area constants.
    let bomb_events = runtime.apply_item_use("P", &item_use_spec(22).unwrap());
    assert!(bomb_events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::BombArmed {
            kind: BombKind::Hurt,
            fuse_ms: BOMB_FUSE_MS,
            damage: 30,
            ..
        }
    )));
    assert_eq!(runtime.bombs().len(), 1);
    let before = runtime.tick(BOMB_FUSE_MS - 100);
    assert!(
        before
            .actions
            .iter()
            .all(|action| !matches!(action, ItemEffectTickAction::BombDetonated { .. }))
    );
    let detonation = runtime.tick(100);
    assert!(detonation.events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::BombDetonated {
            kind: BombKind::Hurt,
            ..
        }
    )));
    assert!(detonation.actions.iter().any(|action| matches!(
        action,
        ItemEffectTickAction::BombDetonated {
            kind: BombKind::Hurt,
            damage: 30,
            ..
        }
    )));
    assert!(runtime.bombs().is_empty());

    // Scroll: fireball casts a spell and creates one timed status slot.
    let scroll_events = runtime.apply_item_use("P", &item_use_spec(46).unwrap());
    assert!(scroll_events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::SpellCast { spell, source, .. } if spell == "fireball" && source == "scroll"
    )));
    // Haste scroll adds both the spell event and a status.
    runtime.apply_item_use("P", &item_use_spec(48).unwrap());
    assert!(runtime.has_status("P", "haste"));
    // Wand spell event uses the wand source.
    let wand_events = runtime.apply_item_use("P", &item_use_spec(58).unwrap());
    assert!(wand_events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::SpellCast { spell, source, .. } if spell == "lightning" && source == "wand"
    )));

    // Flute messages queue and emit events; support/reusable items do not
    // create timed slots.
    let message_events = runtime.apply_item_use("P", &item_use_spec(60).unwrap());
    assert!(message_events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::Message { text, .. } if text == "BFLUTE1"
    )));
    assert_eq!(runtime.messages(), &["BFLUTE1".to_owned()]);
    runtime.apply_item_use("P", &item_use_spec(66).unwrap());
    assert!(
        runtime
            .messages()
            .contains(&"BMORTAN_TEL_SCROLL".to_owned())
    );

    // Key/door helper hook: IDs 36 and 43 are empty callbacks.
    let key_events = runtime.apply_item_use("P", &item_use_spec(32).unwrap());
    assert!(key_events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::KeyDoorHook { marker, .. } if marker == "nf_tdoor"
    )));
    let empty = runtime.apply_item_use("P", &item_use_spec(36).unwrap());
    assert!(empty.is_empty());

    // talendrah script hook.
    let hook_events = runtime.apply_item_use("P", &item_use_spec(65).unwrap());
    assert!(hook_events.iter().any(|event| matches!(
        event,
        ItemEffectEvent::ScriptHook { label, .. } if label == "talendrah"
    )));
}
