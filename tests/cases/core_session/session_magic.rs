//! Synthetic session tests for learned spells, attunement, Seculorum,
//! spell-panel requests, status consumers, scroll/wand world effects, and the
//! timed poison/bomb/spell damage pipeline (#76).

use std::collections::BTreeSet;

use crate::common::Fixture;
use opensoulbringer::app::terrain::hud_state_from_session;
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::{AfflictionKind, ItemEffectEvent};
use opensoulbringer::session::{
    GameOverRequest, GameSession, MAX_SECULORUM_BIAS, Seculorum, SessionConfig, SpellCastError,
    SpellSchool, SpellbookState,
};

fn obj_line(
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

#[allow(clippy::too_many_arguments)]
fn action_line(
    id: i32,
    object: &str,
    label: &str,
    weapon: &str,
    param5: i32,
    frame: u16,
    capture: &str,
    resource: i32,
    execution: u16,
    requirement: i32,
    spell: &str,
) -> String {
    format!(
        "START {id} {object} {label} ad0000 {param5} 0 0 0 0 0 0 0 0 {weapon} {frame} {capture} {resource} {execution} {requirement} {spell} 0 0 0 0 END"
    )
}

fn magic_fixture() -> Fixture {
    let fixture = Fixture::new();
    let obj = [
        obj_line("dreams_book", 0, 1, 0, 1, 0),
        obj_line("mscroll_fireball", 4, 80, 0, 4, 0),
        obj_line("mscroll_haste", 4, 80, 0, 4, 0),
        obj_line("mscroll_passage", 4, 80, 0, 4, 0),
        obj_line("mscroll_banish", 4, 80, 0, 4, 0),
        obj_line("wand_fireball", 1, 2000, 0, 1, 5),
        obj_line("ptn_poison", 4, 5, 0, 25, 0),
        obj_line("hurt_bomb", 4, 40, 0, 25, 0),
        obj_line("poison_bomb", 4, 40, 0, 25, 0),
    ]
    .join("\r\n");
    fixture.write_text("data/obj.dat", &obj);
    let actions = [
        action_line(0, "apple", "eat", "#", 0, 1, "#", 0, 0, 0, "#"),
        // Dreams: Fire Bolt (e_act044, 18 fire damage, cost 15, req 12).
        action_line(
            290, "#", "act044", "#", 15, 1, "MSP_1LB1", 364, 8, 12, "Dreams",
        ),
        // Dreams: Minor Heal (e_act077, heal 25, cost 20, req 11).
        action_line(
            320, "#", "act077", "#", 20, 1, "MSP_PER2", 715, 0, 11, "Dreams",
        ),
        // Dreams: Minor Shield (e_act078, status shield, cost 25, req 13).
        action_line(
            274, "#", "act078", "#", 25, 1, "MSP_PER2", 715, 0, 13, "Dreams",
        ),
        // Area Fire damage (e_act045, 45 fire, radius 2.5), cost 15.
        action_line(
            289, "#", "act045", "#", 15, 1, "MSP_PER2", 715, 0, 0, "Dreams",
        ),
        // Undead-only Spirit area damage (e_act066, 80 spirit, radius 3.0).
        action_line(
            299, "#", "act066", "#", 20, 1, "MSP_VOC3", 240, 0, 0, "Dreams",
        ),
        // Banish undead (e_act097).
        action_line(
            324, "#", "act097", "#", 15, 1, "MSP_2HB1", 400, 0, 0, "Dreams",
        ),
        // Cure (e_act024).
        action_line(
            326, "#", "act024", "#", 15, 1, "MSP_GLC2", 281, 0, 0, "Dreams",
        ),
    ]
    .join("\r\n");
    fixture.write_text("data/actions.dat", &actions);
    fixture
}

fn magic_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.stats[9] = 20;
        player.secondary[0] = 100;
        player.max_hp = 100;
        player.set_hp(50);
    }
    session
}

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16, hp: i16) {
    spawn_character_profile(session, name, &name.to_ascii_lowercase(), x, y, hp);
}

fn spawn_character_profile(
    session: &mut GameSession,
    name: &str,
    profile: &str,
    x: u16,
    y: u16,
    hp: i16,
) {
    let mut spawn = CharacterSpawn::new(name, profile);
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.hp = hp;
    spawn.max_hp = hp.max(1);
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

fn award(session: &mut GameSession, object_id: &str) {
    session
        .execute_action("AwardOb", &["P", object_id, object_id, "1"])
        .expect("award item");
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
fn spell_cast_damage_heal_status_drains_mana_and_emits_events() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 761);
    spawn_character(&mut session, "TARGET", 220, 282, 500);
    let before_fire_res = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .profile_floats[20];
    let before_earth_res = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .profile_floats[23];
    assert!(session.attune_school("P", SpellSchool::Dreams));
    assert!(session.spellbook("P").learned_spells.contains(&290));

    // Fire Bolt auto-selects nearest living non-player target.
    let outcome = session.cast_spell("P", 290, None).expect("cast fire bolt");
    assert_eq!(outcome.action_id, 290);
    assert_eq!(outcome.spell, "act044");
    assert_eq!(outcome.name_key, "e_act044");
    assert_eq!(outcome.school, SpellSchool::Dreams);
    assert_eq!(outcome.mana_cost, 15);
    assert_eq!(outcome.mana_before, 100);
    assert_eq!(outcome.mana_after, 85);
    assert_eq!(outcome.target.as_deref(), Some("TARGET"));
    assert_eq!(mana(&session, "P"), 85);
    assert!(hp(&session, "TARGET") < 500);
    let target_id = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .id
        .0;
    assert!(session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied { target, .. } if *target == target_id
        )
    }));
    assert!(
        session
            .item_effect_snapshot()
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::SpellCast { spell, source, .. }
                    if spell == "act044" && source == "spell"
            ))
    );

    // Seculorum: zero-sum Fire +1 / Earth -1 and matching resistance shift.
    let book = session.spellbook("P");
    assert_eq!(book.seculorum.total(), 0);
    assert!(book.seculorum.is_balanced());
    assert_eq!(book.seculorum.fire, 1);
    assert_eq!(book.seculorum.earth, -1);
    let after_fire_res = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .profile_floats[20];
    let after_earth_res = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .profile_floats[23];
    assert!(after_fire_res > before_fire_res);
    assert!(after_earth_res < before_earth_res);
    assert!(
        ((after_fire_res - before_fire_res) + (after_earth_res - before_earth_res)).abs() < 1e-5
    );

    // Minor Heal targets self when no target is supplied, clamps HP, and
    // drains its exact cost.
    {
        let player = session.entities_mut().character_by_name_mut("P").unwrap();
        player.set_hp(90);
    }
    let heal = session.cast_spell("P", 320, None).expect("cast heal");
    assert_eq!(heal.mana_cost, 20);
    assert_eq!(heal.mana_before, 85);
    assert_eq!(heal.mana_after, 65);
    assert_eq!(hp(&session, "P"), 100);
    assert_eq!(mana(&session, "P"), 65);

    // Minor Shield applies its Status effect.
    let shield = session.cast_spell("P", 274, None).expect("cast shield");
    assert_eq!(shield.mana_after, 40);
    assert_eq!(session.status_strength("P", "shield"), Some(0.25));
    assert!(
        session
            .active_statuses("P")
            .iter()
            .any(|status| status.name == "shield")
    );

    // Sensing requires lore/attunement.
    let mut fresh = magic_session(&fixture, 762);
    assert_eq!(fresh.sense_seculorum("P"), None);
    fresh.set_flag("f_SECULORUM", 0);
    assert_eq!(fresh.sense_seculorum("P"), Some(Seculorum::balanced()));
    fresh.remove_flag("f_SECULORUM");
    assert_eq!(fresh.sense_seculorum("P"), None);
    fresh.attune_school("P", SpellSchool::Dreams);
    assert_eq!(fresh.sense_seculorum("P"), Some(Seculorum::balanced()));
}

#[test]
fn spell_failures_leave_mana_hp_and_events_unchanged() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 763);
    spawn_character(&mut session, "DEAD", 220, 282, 0);
    let before_hp = hp(&session, "P");
    let before_mana = mana(&session, "P");
    let before_events = session.recent_combat_events().len();

    assert_eq!(
        session.cast_spell("P", 9999, None),
        Err(SpellCastError::UnknownSpell)
    );
    assert_eq!(
        session.cast_spell("P", 0, None),
        Err(SpellCastError::UnknownSpell)
    );
    assert_eq!(
        session.cast_spell("NOBODY", 290, None),
        Err(SpellCastError::NoCharacter)
    );
    // Not attuned yet.
    assert_eq!(
        session.cast_spell("P", 290, None),
        Err(SpellCastError::NotLearned)
    );
    assert!(session.attune_school("P", SpellSchool::Dreams));

    // Magic requirement (12) enforced before mana mutation.
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .stats[9] = 5;
    assert_eq!(
        session.cast_spell("P", 290, None),
        Err(SpellCastError::RequirementNotMet {
            required: 12,
            actual: 5
        })
    );
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .stats[9] = 20;

    // Mana cost (15) enforced before mutation.
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .secondary[0] = 10;
    assert_eq!(
        session.cast_spell("P", 290, None),
        Err(SpellCastError::InsufficientMana {
            cost: 15,
            available: 10
        })
    );
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .secondary[0] = 100;

    // Target validation failures.
    // Only the dead character + player exist; nearest non-player is dead, and
    // damage spells must reject dead explicit targets, missing names, and P.
    assert_eq!(
        session.cast_spell("P", 290, None),
        Err(SpellCastError::TargetRequired)
    );
    assert_eq!(
        session.cast_spell("P", 290, Some("DEAD")),
        Err(SpellCastError::TargetDead("DEAD".to_owned()))
    );
    assert_eq!(
        session.cast_spell("P", 290, Some("MISSING")),
        Err(SpellCastError::TargetNotFound("MISSING".to_owned()))
    );
    let self_error = session.cast_spell("P", 290, Some("P"));
    assert!(matches!(self_error, Err(SpellCastError::InvalidTarget(_))));
    // Dead explicit self-target/ally targets reject during planning too.
    assert_eq!(
        session.cast_spell("P", 320, Some("DEAD")),
        Err(SpellCastError::TargetDead("DEAD".to_owned()))
    );
    assert_eq!(
        session.cast_spell("P", 274, Some("DEAD")),
        Err(SpellCastError::TargetDead("DEAD".to_owned()))
    );

    assert_eq!(hp(&session, "P"), before_hp);
    assert_eq!(mana(&session, "P"), before_mana);
    assert_eq!(session.recent_combat_events().len(), before_events);
    assert_eq!(hp(&session, "DEAD"), 0);

    // A dead caster rejects self Heal/Status/Cure/damage before mana, event,
    // or learned-state mutation.
    let learned_before = session.spellbook("P").learned_spells.clone();
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .set_hp(0);
    for action_id in [320, 274, 326, 289] {
        assert_eq!(
            session.cast_spell("P", action_id, None),
            Err(SpellCastError::TargetDead("P".to_owned())),
            "dead caster action {action_id}"
        );
    }
    assert_eq!(hp(&session, "P"), 0);
    assert_eq!(mana(&session, "P"), before_mana);
    assert_eq!(session.recent_combat_events().len(), before_events);
    assert_eq!(session.spellbook("P").learned_spells, learned_before);
    assert!(
        !session
            .item_effect_snapshot()
            .recent_events
            .iter()
            .any(|event| matches!(event, ItemEffectEvent::SpellCast { .. })),
        "failed casts must not emit SpellCast"
    );
}

#[test]
fn attune_sync_learn_panel_and_spell_panel_request_one_shot() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 764);
    session.set_flag("f_ATTUNED_DREAMS", 0);
    session.sync_attuned_schools_from_flags("P");
    let book = session.spellbook("P");
    assert!(book.attuned_schools.contains(&SpellSchool::Dreams));
    assert!(book.learned_spells.contains(&290));
    assert!(book.learned_spells.contains(&320));
    assert!(book.learned_spells.contains(&274));

    let entries = session.spell_panel_entries("P", SpellSchool::Dreams);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.action_id)
            .collect::<Vec<_>>(),
        vec![274, 289, 290, 299, 320, 324, 326]
    );
    let entry = |id: i32| {
        entries
            .iter()
            .find(|entry| entry.action_id == id)
            .expect("spell entry")
    };
    assert_eq!(entry(274).name_key, "e_act078");
    assert_eq!(entry(274).description_key.as_deref(), Some("e_ad0000"));
    assert_eq!(entry(274).magic_requirement, 13);
    assert_eq!(entry(274).mana_cost, 25);
    assert_eq!(entry(274).target, "Self");
    assert!(entry(274).learned && entry(274).enabled);
    assert_eq!(entry(290).name_key, "e_act044");
    assert_eq!(entry(290).target, "Target");
    assert_eq!(entry(320).name_key, "e_act077");
    assert_eq!(entry(320).target, "Self");
    assert!(entries.iter().all(|entry| entry.learned && entry.enabled));

    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .secondary[0] = 5;
    let entries = session.spell_panel_entries("P", SpellSchool::Dreams);
    assert!(entries.iter().all(|entry| entry.learned && !entry.enabled));
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .secondary[0] = 100;

    // SpellPanel request is one-shot while request_count is preserved.
    session
        .execute_action("SpellPanel", &["DREAMS"])
        .expect("SpellPanel");
    let request = session.take_spell_panel_request().expect("first request");
    assert_eq!(request.school, "DREAMS");
    assert!(request.active);
    assert_eq!(request.request_count, 1);
    assert!(session.take_spell_panel_request().is_none());
    assert!(!session.presentation().spell_panel.as_ref().unwrap().active);
    session
        .execute_action("SpellPanel", &["DREAMS"])
        .expect("second SpellPanel");
    let request = session.take_spell_panel_request().expect("second request");
    assert_eq!(request.request_count, 2);

    // learn_spell checks attunement and Magic requirement; exact teacher
    // dialogue is approximated by the attunement flag/school state.
    session.remove_flag("f_ATTUNED_DREAMS");
    assert_eq!(
        session.learn_spell("MISSING", 290),
        Err(SpellCastError::NoCharacter)
    );
    assert_eq!(
        session.learn_spell("P", 9999),
        Err(SpellCastError::UnknownSpell)
    );
    let mut ally = CharacterSpawn::new("ALLY", "ally");
    ally.stats[9] = 5;
    session.entities_mut().spawn_character(ally).unwrap();
    assert_eq!(
        session.learn_spell("ALLY", 290),
        Err(SpellCastError::NotLearned)
    );
    assert!(session.attune_school("ALLY", SpellSchool::Dreams));
    assert_eq!(
        session.learn_spell("ALLY", 290),
        Err(SpellCastError::RequirementNotMet {
            required: 12,
            actual: 5
        })
    );
    session
        .entities_mut()
        .character_by_name_mut("ALLY")
        .unwrap()
        .stats[9] = 20;
    assert_eq!(session.learn_spell("ALLY", 290), Ok(()));
    let ally_book = session.spellbook("ALLY");
    assert_eq!(
        ally_book.attuned_schools,
        BTreeSet::from([SpellSchool::Dreams])
    );
    assert!(ally_book.learned_spells.contains(&290));
}

#[test]
fn statuses_are_consumed_by_movement_hud_combat_and_expire() {
    let fixture = magic_fixture();

    // Movement baseline vs haste (extra step) vs slow (odd-tick skip).
    let mut normal = magic_session(&fixture, 771);
    let start_x = i32::from(
        normal
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position
            .x,
    );
    assert!(normal.move_player(-8, 0));
    let normal_dx = start_x
        - i32::from(
            normal
                .entities()
                .find_character_by_name("P")
                .unwrap()
                .position
                .x,
        );
    assert!(normal_dx > 0);

    let mut hasted = magic_session(&fixture, 772);
    hasted
        .item_effects_mut()
        .apply_status("P", "haste", 0.5, 100_000);
    assert_eq!(hasted.status_strength("P", "haste"), Some(0.5));
    assert!(hasted.status_move_multiplier("P") > 1.0);
    assert!(!hasted.movement_tick_delayed("P"));
    let hasted_start_x = i32::from(
        hasted
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position
            .x,
    );
    assert!(hasted.move_player(-8, 0));
    let hasted_dx = hasted_start_x
        - i32::from(
            hasted
                .entities()
                .find_character_by_name("P")
                .unwrap()
                .position
                .x,
        );
    assert_eq!(hasted_dx, normal_dx * 2);

    let hud = hud_state_from_session(&hasted, None);
    assert!(hud.statuses.contains(&"haste".to_owned()));

    let mut slowed = magic_session(&fixture, 773);
    slowed
        .item_effects_mut()
        .apply_status("P", "slow", 0.5, 100_000);
    slowed
        .item_effects_mut()
        .apply_affliction("P", AfflictionKind::Poison, 5.0, 100_000);
    assert!(slowed.status_move_multiplier("P") < 1.0);
    assert!(!slowed.movement_tick_delayed("P"));
    let hud = hud_state_from_session(&slowed, None);
    assert!(hud.statuses.contains(&"slow".to_owned()));
    assert!(hud.afflictions.contains(&"poison".to_owned()));
    // Tick 0 (even) moves; tick 1 (odd) skips; tick 2 (even) moves again.
    let before = slowed
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    assert!(slowed.move_player(-8, 0));
    let after_first = slowed
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    assert_ne!(after_first, before);
    slowed.tick();
    assert!(slowed.movement_tick_delayed("P"));
    assert!(!slowed.move_player(-8, 0));
    assert_eq!(
        slowed
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position,
        after_first
    );
    slowed.tick();
    assert!(!slowed.movement_tick_delayed("P"));
    assert!(slowed.move_player(-8, 0));
    assert_ne!(
        slowed
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position,
        after_first
    );

    // Status expiry clears active statuses, multiplier, and HUD exposure.
    let mut expiring = magic_session(&fixture, 774);
    expiring
        .item_effects_mut()
        .apply_status("P", "slow", 0.5, 250);
    assert_eq!(expiring.active_statuses("P").len(), 1);
    expiring.advance_ticks(3);
    assert!(expiring.active_statuses("P").is_empty());
    assert_eq!(expiring.status_strength("P", "slow"), None);
    assert_eq!(expiring.status_move_multiplier("P"), 1.0);
    let hud = hud_state_from_session(&expiring, None);
    assert!(hud.statuses.is_empty());

    // Combat consumption: a strength/rage attack bonus changes melee damage
    // for identical seeds; status-free sessions keep their baseline.
    fn melee_damage(seed: u64, with_rage: bool) -> i32 {
        let fixture = magic_fixture();
        let mut session = magic_session(&fixture, seed);
        spawn_character(&mut session, "TARGET", 220, 282, 500);
        if with_rage {
            session
                .item_effects_mut()
                .apply_status("P", "rage", 0.5, 100_000);
        }
        session
            .execute_action("AttackDemo2", &["P", "TARGET"])
            .expect("AttackDemo2");
        let mut ticks = 0;
        while hp(&session, "TARGET") == 500 && ticks < 40 {
            session.tick();
            ticks += 1;
        }
        let remaining = hp(&session, "TARGET");
        assert!(remaining < 500, "AI attack did not land");
        500 - i32::from(remaining)
    }
    let baseline = melee_damage(781, false);
    let raged = melee_damage(781, true);
    assert!(
        raged > baseline,
        "rage attack bonus should increase damage: {raged} vs {baseline}"
    );
}

#[test]
fn scroll_wand_world_effects_and_poison_bomb_lethal_pipeline() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 791);
    spawn_character(&mut session, "TARGET", 220, 282, 500);
    award(&mut session, "mscroll_fireball");
    award(&mut session, "wand_fireball");
    award(&mut session, "mscroll_haste");
    award(&mut session, "mscroll_passage");
    award(&mut session, "hurt_bomb");
    award(&mut session, "ptn_poison");
    let floats_before_item_casts = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .profile_floats;

    // Scroll fireball: consumes the stack, applies world damage, no mana cost.
    let outcome = session
        .use_item("P", "mscroll_fireball")
        .expect("use scroll")
        .expect("spec");
    assert_eq!(outcome.consumed_units, 1);
    assert_eq!(mana(&session, "P"), 100);
    let target_hp_after_scroll = hp(&session, "TARGET");
    assert!(target_hp_after_scroll < 500);
    let target_id = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .id
        .0;
    assert!(session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied { target, .. } if *target == target_id
        )
    }));
    assert!(
        session
            .item_effect_snapshot()
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::SpellCast { spell, source, .. }
                    if spell == "fireball" && source == "scroll"
            ))
    );

    // Wand fireball: consumes one charge and applies its world damage too.
    let outcome = session
        .use_item("P", "wand_fireball")
        .expect("use wand")
        .expect("spec");
    assert!(outcome.applied);
    assert!(outcome.charge_consumed);
    assert_eq!(mana(&session, "P"), 100);
    assert!(hp(&session, "TARGET") < target_hp_after_scroll);
    let wand_id = session
        .character_inventory("P")
        .unwrap()
        .backpack
        .find_by_id(session.items(), session.item_db(), "wand_fireball")
        .unwrap()
        .expect("wand item");
    assert_eq!(session.items().get_active(wand_id).unwrap().charges, 4);

    // Scroll/wand item casts do not alter Seculorum or resistance floats.
    assert_eq!(session.seculorum("P"), Seculorum::balanced());
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .profile_floats,
        floats_before_item_casts
    );

    // Haste scroll applies the haste status.
    session
        .use_item("P", "mscroll_haste")
        .expect("haste scroll")
        .expect("spec");
    assert_eq!(session.status_strength("P", "haste"), Some(0.5));

    // Targetless passage teleport does not move the caster and records an
    // explicit no-destination marker.
    let position_before_passage = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .position;
    let outcome = session
        .use_item("P", "mscroll_passage")
        .expect("passage scroll")
        .expect("spec");
    assert_eq!(outcome.consumed_units, 1);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .position,
        position_before_passage
    );
    assert!(session.presentation().effects.iter().any(|effect| {
        effect.name == "spell_teleport" && effect.args.iter().any(|arg| arg == "no_destination")
    }));

    // Lethal bomb damage routes through CombatEvent::DamageApplied and marks
    // the actor dead.
    let mut bomb_session = magic_session(&fixture, 792);
    spawn_character(&mut bomb_session, "VICTIM", 220, 282, 5);
    award(&mut bomb_session, "hurt_bomb");
    bomb_session
        .use_item("P", "hurt_bomb")
        .expect("arm bomb")
        .expect("spec");
    bomb_session.advance_ticks(9);
    assert_eq!(hp(&bomb_session, "VICTIM"), 5);
    bomb_session.tick();
    assert_eq!(hp(&bomb_session, "VICTIM"), 0);
    let victim_id = bomb_session
        .entities()
        .find_character_by_name("VICTIM")
        .unwrap()
        .id
        .0;
    assert!(bomb_session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied {
                target,
                hp_before: 5,
                hp_after: 0,
                died: true,
                ..
            } if *target == victim_id
        )
    }));
    let victim_actor = bomb_session
        .ai()
        .find_actor_by_name("VICTIM")
        .expect("victim actor");
    assert!(!bomb_session.ai().actor(victim_actor).unwrap().alive);

    // A lethal poison bomb does not apply its poison affliction to the dead
    // victim.
    let mut poison_bomb_session = magic_session(&fixture, 795);
    spawn_character(&mut poison_bomb_session, "FRAIL", 220, 282, 5);
    award(&mut poison_bomb_session, "poison_bomb");
    poison_bomb_session
        .use_item("P", "poison_bomb")
        .expect("arm poison bomb")
        .expect("spec");
    poison_bomb_session.advance_ticks(9);
    poison_bomb_session.tick();
    assert_eq!(hp(&poison_bomb_session, "FRAIL"), 0);
    assert!(
        !poison_bomb_session
            .item_effects()
            .has_affliction("FRAIL", AfflictionKind::Poison),
        "dead poison-bomb victim must not gain a poison affliction"
    );
    assert!(
        !poison_bomb_session
            .item_effect_snapshot()
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::AfflictionApplied { owner, kind: AfflictionKind::Poison, .. }
                    if owner == "FRAIL"
            ))
    );

    // Lethal poison tick on the player sets player death pending/HUD log.
    let mut poison_session = magic_session(&fixture, 793);
    {
        let player = poison_session
            .entities_mut()
            .character_by_name_mut("P")
            .unwrap();
        player.set_hp(10);
    }
    award(&mut poison_session, "ptn_poison");
    poison_session
        .use_item("P", "ptn_poison")
        .expect("poison")
        .expect("spec");
    poison_session.advance_ticks(10);
    assert_eq!(hp(&poison_session, "P"), 0);
    assert!(poison_session.player_is_dead());
    assert!(poison_session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied { target, died: true, .. } if *target == 1
        )
    }));
    assert!(
        poison_session
            .presentation()
            .hud_messages
            .iter()
            .any(|message| message.text.to_ascii_lowercase().contains("defeat"))
    );
    assert_eq!(
        poison_session.take_game_over_request(),
        Some(GameOverRequest::PlayerDied)
    );
}

#[test]
fn set_spellbook_normalizes_and_sense_uses_lore_flag() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 794);
    let mut state = SpellbookState::default();
    state.learned_spells.insert(290);
    session.set_spellbook("P", state.clone());
    assert_eq!(session.spellbook("P"), state);
    assert_eq!(session.sense_seculorum("P"), Some(Seculorum::balanced()));

    // Extreme/out-of-range Seculorum input is clamped to ±MAX and balanced by
    // moving the other elements; Fire is preserved when possible.
    let mut extreme = SpellbookState::default();
    extreme.seculorum = Seculorum {
        fire: i16::MAX,
        earth: 0,
        air: 0,
        water: 0,
        spirit: 0,
    };
    session.set_spellbook("P", extreme);
    let normalized = session.seculorum("P");
    assert_eq!(normalized.fire, MAX_SECULORUM_BIAS);
    assert_eq!(normalized.total(), 0);
    assert!(normalized.is_balanced());
    for element in [
        opensoulbringer::session::SpellElement::Fire,
        opensoulbringer::session::SpellElement::Earth,
        opensoulbringer::session::SpellElement::Air,
        opensoulbringer::session::SpellElement::Water,
        opensoulbringer::session::SpellElement::Spirit,
    ] {
        assert!(normalized.element(element).abs() <= MAX_SECULORUM_BIAS);
    }

    // adjust preserves the requested element shift when another element is
    // already at its bound; the residual hits the next available element.
    let mut bounded = Seculorum {
        fire: 0,
        earth: -MAX_SECULORUM_BIAS,
        air: MAX_SECULORUM_BIAS,
        water: 0,
        spirit: 0,
    };
    assert_eq!(bounded.total(), 0);
    bounded.adjust(opensoulbringer::session::SpellElement::Fire, 1);
    assert_eq!(bounded.fire, 1);
    assert_eq!(bounded.earth, -MAX_SECULORUM_BIAS);
    assert_eq!(bounded.air, MAX_SECULORUM_BIAS - 1);
    assert_eq!(bounded.total(), 0);

    let mut at_bound = Seculorum::balanced();
    at_bound.adjust(
        opensoulbringer::session::SpellElement::Fire,
        MAX_SECULORUM_BIAS - 1,
    );
    at_bound.adjust(opensoulbringer::session::SpellElement::Fire, 100);
    assert_eq!(at_bound.fire, MAX_SECULORUM_BIAS);
    assert_eq!(at_bound.total(), 0);
    assert!(at_bound.is_balanced());
}

#[test]
fn area_damage_undead_filter_banish_and_teleport_world_effects() {
    let fixture = magic_fixture();

    // Area damage: primary + in-radius living target take damage; out-of-range
    // target is untouched.
    let mut session = magic_session(&fixture, 796);
    assert!(session.attune_school("P", SpellSchool::Dreams));
    spawn_character(&mut session, "TARGET", 220, 282, 500);
    spawn_character(&mut session, "NEAR", 300, 282, 500);
    spawn_character(&mut session, "FAR", 1000, 1000, 500);
    let outcome = session
        .cast_spell("P", 289, Some("TARGET"))
        .expect("cast area fire");
    assert_eq!(outcome.target.as_deref(), Some("TARGET"));
    assert!(hp(&session, "TARGET") < 500);
    assert!(hp(&session, "NEAR") < 500);
    assert_eq!(hp(&session, "FAR"), 500);
    let near_id = session
        .entities()
        .find_character_by_name("NEAR")
        .unwrap()
        .id
        .0;
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::DamageApplied { target, .. } if *target == near_id
    )));
    assert!(outcome.effect.contains("TARGET"));
    assert!(outcome.effect.contains("NEAR"));

    // Undead-only damage skips living non-undead in auto-targeting and area
    // damage, while hitting classified undead (profile token `rundead_skel1`).
    let mut undead_session = magic_session(&fixture, 797);
    assert!(undead_session.attune_school("P", SpellSchool::Dreams));
    spawn_character(&mut undead_session, "NEAR", 190, 282, 500);
    spawn_character_profile(&mut undead_session, "GRIM", "rundead_skel1", 300, 282, 500);
    spawn_character_profile(
        &mut undead_session,
        "GRIM_2",
        "rundead_skel1",
        360,
        282,
        500,
    );
    let outcome = undead_session
        .cast_spell("P", 299, None)
        .expect("cast undead-only area damage");
    assert_eq!(outcome.target.as_deref(), Some("GRIM"));
    assert_eq!(hp(&undead_session, "NEAR"), 500);
    assert!(hp(&undead_session, "GRIM") < 500);
    assert!(hp(&undead_session, "GRIM_2") < 500);
    let mana_before = mana(&undead_session, "P");
    assert!(matches!(
        undead_session.cast_spell("P", 299, Some("NEAR")),
        Err(SpellCastError::InvalidTarget(_))
    ));
    assert_eq!(mana(&undead_session, "P"), mana_before);

    // Banish undead: eligible undead target dies through the combat pipeline;
    // non-undead explicit target fails before mana, and auto-target with no
    // eligible target returns TargetRequired with no mutation.
    let mut banish_session = magic_session(&fixture, 798);
    assert!(banish_session.attune_school("P", SpellSchool::Dreams));
    spawn_character_profile(&mut banish_session, "BONE", "rundead_skel1", 220, 282, 40);
    let bone_id = banish_session
        .entities()
        .find_character_by_name("BONE")
        .unwrap()
        .id
        .0;
    let outcome = banish_session
        .cast_spell("P", 324, None)
        .expect("cast banish undead");
    assert_eq!(outcome.target.as_deref(), Some("BONE"));
    assert_eq!(hp(&banish_session, "BONE"), 0);
    assert!(outcome.effect.contains("banished"));
    assert!(banish_session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied {
                target,
                died: true,
                ..
            } if *target == bone_id
        )
    }));

    let mut ineligible = magic_session(&fixture, 799);
    assert!(ineligible.attune_school("P", SpellSchool::Dreams));
    spawn_character(&mut ineligible, "BRIGAND", 220, 282, 100);
    let mana_before = mana(&ineligible, "P");
    let events_before = ineligible.recent_combat_events().len();
    assert!(matches!(
        ineligible.cast_spell("P", 324, Some("BRIGAND")),
        Err(SpellCastError::InvalidTarget(_))
    ));
    assert_eq!(mana(&ineligible, "P"), mana_before);
    assert_eq!(ineligible.recent_combat_events().len(), events_before);
    // Remove the only living target to check the no-eligible-target path.
    ineligible
        .entities_mut()
        .character_by_name_mut("BRIGAND")
        .unwrap()
        .set_hp(0);
    assert_eq!(
        ineligible.cast_spell("P", 324, None),
        Err(SpellCastError::TargetRequired)
    );
    assert_eq!(mana(&ineligible, "P"), mana_before);
    assert_eq!(ineligible.recent_combat_events().len(), events_before);
}

#[test]
fn non_player_caster_can_target_player_explicitly_and_automatically() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 800);
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.max_hp = 500;
        player.set_hp(500);
    }
    spawn_character(&mut session, "MAGE", 300, 282, 100);
    {
        let mage = session
            .entities_mut()
            .character_by_name_mut("MAGE")
            .expect("MAGE");
        mage.stats[9] = 20;
        mage.secondary[0] = 100;
    }
    assert!(session.attune_school("MAGE", SpellSchool::Dreams));

    let explicit = session
        .cast_spell("MAGE", 290, Some("P"))
        .expect("NPC explicit player target");
    assert_eq!(explicit.target.as_deref(), Some("P"));
    assert_eq!(mana(&session, "MAGE"), 85);
    let player_hp_after_explicit = hp(&session, "P");
    assert!(player_hp_after_explicit < 500);

    session
        .entities_mut()
        .character_by_name_mut("MAGE")
        .unwrap()
        .secondary[0] = 100;
    let auto = session
        .cast_spell("MAGE", 290, None)
        .expect("NPC auto player target");
    assert_eq!(auto.target.as_deref(), Some("P"));
    assert!(hp(&session, "P") < player_hp_after_explicit);

    // A player caster still rejects self-target damage before mutation.
    assert!(session.attune_school("P", SpellSchool::Dreams));
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .secondary[0] = 100;
    let hp_before = hp(&session, "P");
    assert!(matches!(
        session.cast_spell("P", 290, Some("P")),
        Err(SpellCastError::InvalidTarget(_))
    ));
    assert_eq!(mana(&session, "P"), 100);
    assert_eq!(hp(&session, "P"), hp_before);
}
