//! Ignored real-data tests for issue #76 magic catalog, session spell flow,
//! world item spell effects, lethal poison/bomb ticks, and Seculorum.

use std::path::{Path, PathBuf};

use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::{
    ItemEffectEvent, SpellEffect, SpellElement, SpellSchool, item_spell_effect, load_actions_file,
};
use opensoulbringer::session::{
    GameOverRequest, GameSession, Seculorum, SessionConfig, SpellCastError, TargetSelectionOutcome,
};
use opensoulbringer::text::Localizer;

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn game_data_dir(root: &Path) -> PathBuf {
    let data = root.join("data");
    if data.is_dir() {
        data
    } else {
        root.to_path_buf()
    }
}

fn find_lang_file(root: &Path, name: &str) -> PathBuf {
    let lang_dir = game_data_dir(root).join("lang").join("english");
    let direct = lang_dir.join(name);
    if direct.is_file() {
        return direct;
    }
    for entry in std::fs::read_dir(&lang_dir)
        .expect("read lang dir")
        .flatten()
    {
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
        {
            return entry.path();
        }
    }
    panic!("{name} not found under {}", lang_dir.display());
}

fn real_session(root: &Path, seed: u64) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root).with_seed(seed).without_scripts())
        .expect("session");
    session.load_map("eriv").expect("load eriv");
    assert!(session.character_inventory("P").is_some(), "P inventory");
    session
}

fn configure_player(session: &mut GameSession, hp: i16, max_hp: i16, magic: u16, mana: i16) {
    let player = session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P entity");
    player.stats[9] = magic;
    player.secondary[0] = mana;
    player.max_hp = max_hp;
    player.set_hp(hp);
}

fn spawn_target_at(session: &mut GameSession, name: &str, hp: i16, offset_x: u16) -> u32 {
    let player_position = session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .position;
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(
        player_position.x.saturating_add(offset_x),
        player_position.y,
        player_position.z,
    );
    spawn.hp = hp;
    spawn.max_hp = hp.max(1);
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn target")
        .0
}

fn spawn_target(session: &mut GameSession, name: &str, hp: i16) -> u32 {
    spawn_target_at(session, name, hp, 1)
}

fn award(session: &mut GameSession, object_id: &str) {
    session
        .execute_action("AwardOb", &["P", object_id, object_id, "1"])
        .expect("award real item");
}

fn backpack_count(session: &GameSession, object_id: &str) -> u32 {
    session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .count_item_recursive(session.items(), session.item_db(), object_id)
        .expect("count backpack item")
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
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn retail_actions_catalog_lists_named_spells_and_localized_keys() {
    let root = game_root();
    let actions_path = game_data_dir(&root).join("actions.dat");
    let file = load_actions_file(&actions_path).expect("parse real actions.dat");

    let named = file.named_spells();
    assert_eq!(named.len(), 63);
    assert!(named.windows(2).all(|pair| pair[0].id < pair[1].id));
    for school in SpellSchool::ALL {
        let spells = file.spells_for_school(school);
        let expected = if matches!(school, SpellSchool::Cloaks | SpellSchool::Corpses) {
            4
        } else {
            5
        };
        assert_eq!(spells.len(), expected, "{} named spells", school.label());
        assert!(spells.windows(2).all(|pair| pair[0].id < pair[1].id));
        assert!(
            spells
                .iter()
                .all(|record| record.spell_school() == Some(school))
        );
    }

    let poos: Vec<_> = file
        .records()
        .iter()
        .filter(|record| {
            record
                .spell_label
                .as_deref()
                .is_some_and(|label| label.eq_ignore_ascii_case("Poos"))
        })
        .collect();
    assert_eq!(poos.len(), 9);
    for record in poos {
        assert!(!record.is_named_spell(), "Poos id {} excluded", record.id);
        assert_eq!(file.spell_by_id(record.id), None);
    }
    assert_eq!(SpellSchool::from_label("Poos"), None);

    let fire_bolt = file.spell_by_id(290).expect("Fire Bolt id 290");
    assert_eq!(fire_bolt.label, "act044");
    assert_eq!(fire_bolt.spell_name_key(), "e_act044");
    assert_eq!(fire_bolt.description_key().as_deref(), Some("e_ad0042"));
    assert_eq!(fire_bolt.spell_school(), Some(SpellSchool::Dreams));
    assert_eq!(fire_bolt.resource_cost(), 15);
    assert_eq!(fire_bolt.skill_requirement(), Some(12));
    assert_eq!(fire_bolt.spell_element(), Some(SpellElement::Fire));
    assert_eq!(
        fire_bolt.spell_effect(),
        Some(SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 18,
            radius: 0.0,
            undead_only: false,
        })
    );

    let minor_heal = file.spell_by_id(320).expect("Minor Heal id 320");
    assert_eq!(minor_heal.label, "act077");
    assert_eq!(minor_heal.spell_name_key(), "e_act077");
    assert_eq!(minor_heal.description_key().as_deref(), Some("e_ad0029"));
    assert_eq!(minor_heal.spell_school(), Some(SpellSchool::Dreams));
    assert_eq!(minor_heal.resource_cost(), 20);
    assert_eq!(minor_heal.skill_requirement(), Some(11));
    assert_eq!(minor_heal.spell_element(), Some(SpellElement::Water));
    assert_eq!(
        minor_heal.spell_effect(),
        Some(SpellEffect::Heal { amount: 25 })
    );

    let minor_shield = file.spell_by_id(274).expect("Minor Shield id 274");
    assert_eq!(minor_shield.label, "act078");
    assert_eq!(minor_shield.spell_name_key(), "e_act078");
    assert_eq!(minor_shield.description_key().as_deref(), Some("e_ad0034"));
    assert_eq!(minor_shield.spell_school(), Some(SpellSchool::Dreams));
    assert_eq!(minor_shield.resource_cost(), 25);
    assert_eq!(minor_shield.skill_requirement(), Some(13));
    assert_eq!(minor_shield.spell_element(), Some(SpellElement::Earth));

    let boulder = file.spell_by_id(286).expect("Boulder id 286");
    assert_eq!(boulder.label, "act017");
    assert_eq!(boulder.spell_name_key(), "e_act017");
    assert_eq!(boulder.description_key().as_deref(), Some("e_ad0039"));
    assert_eq!(boulder.spell_school(), Some(SpellSchool::Knives));
    assert_eq!(boulder.resource_cost(), 100);
    assert_eq!(boulder.skill_requirement(), Some(26));
    assert_eq!(boulder.spell_element(), Some(SpellElement::Earth));
    assert!(matches!(
        boulder.spell_effect(),
        Some(SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 70,
            radius: 0.0,
            undead_only: false,
        })
    ));

    let greater_heal = file.spell_by_id(323).expect("Greater Heal id 323");
    assert_eq!(greater_heal.label, "act059");
    assert_eq!(greater_heal.spell_name_key(), "e_act059");
    assert_eq!(greater_heal.description_key().as_deref(), Some("e_ad0005"));
    assert_eq!(
        greater_heal.spell_school(),
        Some(SpellSchool::Manipulations)
    );
    assert_eq!(greater_heal.resource_cost(), 150);
    assert_eq!(greater_heal.skill_requirement(), Some(60));
    assert_eq!(greater_heal.spell_element(), None);
    assert_eq!(
        greater_heal.spell_effect(),
        Some(SpellEffect::Heal { amount: 150 })
    );

    let objact = find_lang_file(&root, "e_objact.uni");
    let mut localizer = Localizer::new();
    localizer.load_uni(&objact).expect("load e_objact.uni");
    let fire_name = localizer.resolve("e_act044");
    assert_ne!(fire_name, "e_act044");
    assert!(
        fire_name.to_ascii_lowercase().contains("fire bolt"),
        "{fire_name:?}"
    );
    let heal_name = localizer.resolve("e_act077");
    assert_ne!(heal_name, "e_act077");
    assert!(
        heal_name.to_ascii_lowercase().contains("minor heal"),
        "{heal_name:?}"
    );
    for key in ["e_ad0042", "e_ad0029"] {
        let description = localizer.resolve(key);
        assert_ne!(description, key, "missing localized description for {key}");
        assert!(
            !description.trim().is_empty(),
            "empty description for {key}"
        );
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn retail_session_spell_panel_and_cast_flow_on_real_map() {
    let root = game_root();
    let mut session = real_session(&root, 7601);
    configure_player(&mut session, 50, 100, 20, 100);
    let target_id = spawn_target(&mut session, "TARGET", 500);

    assert_eq!(
        session.cast_spell("P", 290, Some("TARGET")),
        Err(SpellCastError::NotLearned)
    );
    assert!(session.attune_school("P", SpellSchool::Dreams));
    let book = session.spellbook("P");
    assert!(book.attuned_schools.contains(&SpellSchool::Dreams));
    for id in [267, 274, 290, 301, 320] {
        assert!(book.learned_spells.contains(&id), "learned {id}");
    }

    session
        .execute_action("SpellPanel", &["DREAMS"])
        .expect("SpellPanel");
    let panel = session
        .presentation()
        .spell_panel
        .as_ref()
        .expect("spell panel state");
    assert_eq!(panel.school, "DREAMS");
    assert!(panel.active);
    assert_eq!(panel.request_count, 1);
    let request = session
        .take_spell_panel_request()
        .expect("first take returns request");
    assert_eq!(request.school, "DREAMS");
    assert!(request.active);
    assert_eq!(request.request_count, 1);
    assert!(session.take_spell_panel_request().is_none());
    assert_eq!(
        session
            .presentation()
            .spell_panel
            .as_ref()
            .map(|panel| panel.active),
        Some(false)
    );

    let entries = session.spell_panel_entries("P", SpellSchool::Dreams);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.action_id)
            .collect::<Vec<_>>(),
        vec![267, 274, 290, 301, 320]
    );
    let fire_entry = entries
        .iter()
        .find(|entry| entry.action_id == 290)
        .expect("Fire Bolt entry");
    assert_eq!(fire_entry.school, SpellSchool::Dreams);
    assert_eq!(fire_entry.name_key, "e_act044");
    assert_eq!(fire_entry.description_key.as_deref(), Some("e_ad0042"));
    assert_eq!(fire_entry.element, Some(SpellElement::Fire));
    assert_eq!(fire_entry.mana_cost, 15);
    assert_eq!(fire_entry.magic_requirement, 12);
    assert_eq!(fire_entry.target, "Target");
    assert!(fire_entry.learned && fire_entry.enabled);
    let heal_entry = entries
        .iter()
        .find(|entry| entry.action_id == 320)
        .expect("Minor Heal entry");
    assert_eq!(heal_entry.school, SpellSchool::Dreams);
    assert_eq!(heal_entry.name_key, "e_act077");
    assert_eq!(heal_entry.description_key.as_deref(), Some("e_ad0029"));
    assert_eq!(heal_entry.element, Some(SpellElement::Water));
    assert_eq!(heal_entry.mana_cost, 20);
    assert_eq!(heal_entry.magic_requirement, 11);
    assert_eq!(heal_entry.target, "Self");
    assert!(heal_entry.learned && heal_entry.enabled);

    let target_hp_before = hp(&session, "TARGET");
    let fire = session
        .cast_spell("P", 290, Some("TARGET"))
        .expect("cast Fire Bolt");
    assert_eq!(fire.action_id, 290);
    assert_eq!(fire.spell, "act044");
    assert_eq!(fire.name_key, "e_act044");
    assert_eq!(fire.school, SpellSchool::Dreams);
    assert_eq!(fire.mana_cost, 15);
    assert_eq!((fire.mana_before, fire.mana_after), (100, 85));
    assert_eq!(fire.target.as_deref(), Some("TARGET"));
    assert!(
        fire.effect.contains("Fire damage to TARGET"),
        "effect = {}",
        fire.effect
    );
    assert_eq!(mana(&session, "P"), 85);
    assert!(hp(&session, "TARGET") < target_hp_before);
    assert!(session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied { target, died: false, .. } if *target == target_id
        )
    }));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        opensoulbringer::session::SessionEvent::ItemEffect(ItemEffectEvent::SpellCast {
            spell,
            source,
            ..
        }) if spell == "act044" && source == "spell"
    )));

    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P entity");
        player.set_hp(90);
    }
    let heal = session.cast_spell("P", 320, None).expect("cast Minor Heal");
    assert_eq!(heal.action_id, 320);
    assert_eq!(heal.spell, "act077");
    assert_eq!(heal.name_key, "e_act077");
    assert_eq!(heal.school, SpellSchool::Dreams);
    assert_eq!(heal.mana_cost, 20);
    assert_eq!((heal.mana_before, heal.mana_after), (85, 65));
    assert_eq!(heal.target.as_deref(), Some("P"));
    assert!(
        heal.effect.contains("healed 10 HP on P"),
        "effect = {}",
        heal.effect
    );
    assert_eq!(hp(&session, "P"), 100);
    assert_eq!(mana(&session, "P"), 65);

    // Failure paths validate before any mana, HP, or event mutation.
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P entity")
        .secondary[0] = 5;
    let target_hp = hp(&session, "TARGET");
    let combat_events = session.recent_combat_events().len();
    let item_events = session.item_effect_snapshot().recent_events.len();
    assert_eq!(
        session.cast_spell("P", 290, Some("TARGET")),
        Err(SpellCastError::InsufficientMana {
            cost: 15,
            available: 5,
        })
    );
    assert_eq!(mana(&session, "P"), 5);
    assert_eq!(hp(&session, "P"), 100);
    assert_eq!(hp(&session, "TARGET"), target_hp);
    assert_eq!(session.recent_combat_events().len(), combat_events);
    assert_eq!(
        session.item_effect_snapshot().recent_events.len(),
        item_events
    );

    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P entity")
        .secondary[0] = 100;
    assert_eq!(
        session.cast_spell("P", 9999, Some("TARGET")),
        Err(SpellCastError::UnknownSpell)
    );
    assert_eq!(
        session.cast_spell("P", 46, Some("TARGET")),
        Err(SpellCastError::UnknownSpell)
    );
    assert_eq!(
        session.cast_spell("P", 286, Some("TARGET")),
        Err(SpellCastError::NotLearned)
    );
    assert_eq!(mana(&session, "P"), 100);
    assert_eq!(hp(&session, "P"), 100);
    assert_eq!(hp(&session, "TARGET"), target_hp);
    assert_eq!(session.recent_combat_events().len(), combat_events);
    assert_eq!(
        session.item_effect_snapshot().recent_events.len(),
        item_events
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn retail_world_scroll_and_wand_effects_damage_and_status() {
    let root = game_root();
    let mut session = real_session(&root, 7602);
    configure_player(&mut session, 100, 100, 20, 100);
    let target_id = spawn_target_at(&mut session, "TARGET", 500, 1);
    spawn_target_at(&mut session, "NEAR", 500, 128);
    spawn_target_at(&mut session, "FAR", 500, 1200);
    assert!(matches!(
        session.target_select("TARGET"),
        TargetSelectionOutcome::Selected { .. }
    ));
    for object_id in ["mscroll_fireball", "wand_fireball", "mscroll_haste"] {
        award(&mut session, object_id);
    }
    let seculorum_before = session.seculorum("P");
    let before_floats = session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .profile_floats;

    let scroll_events_start = session.recent_combat_events().len();
    let scroll = session
        .use_item("P", "mscroll_fireball")
        .expect("use fireball scroll")
        .expect("fireball scroll spec");
    assert_eq!(scroll.spec.action_id, 46);
    assert_eq!(scroll.spec.spell, Some("fireball"));
    assert!(scroll.applied);
    assert_eq!(scroll.consumed_units, 1);
    assert_eq!(backpack_count(&session, "mscroll_fireball"), 0);
    assert_eq!(mana(&session, "P"), 100);
    let target_after_scroll = hp(&session, "TARGET");
    let near_after_scroll = hp(&session, "NEAR");
    assert!(target_after_scroll < 500);
    assert!(
        near_after_scroll < 500,
        "fireball area damage must hit NEAR"
    );
    assert_eq!(hp(&session, "FAR"), 500, "fireball area must skip FAR");
    {
        let scroll_events = &session.recent_combat_events()[scroll_events_start..];
        assert!(scroll_events.iter().any(|event| matches!(
            event,
            CombatEvent::DamageApplied { target, .. } if *target == target_id
        )));
    }
    assert_eq!(session.seculorum("P"), seculorum_before);

    assert!(matches!(
        session.target_select("TARGET"),
        TargetSelectionOutcome::Selected { .. }
    ));
    let wand_events_start = session.recent_combat_events().len();
    let wand = session
        .use_item("P", "wand_fireball")
        .expect("use fireball wand")
        .expect("fireball wand spec");
    assert_eq!(wand.spec.action_id, 55);
    assert_eq!(wand.spec.spell, Some("fireball"));
    assert!(wand.applied);
    assert!(wand.charge_consumed);
    assert_eq!(mana(&session, "P"), 100);
    let target_after_wand = hp(&session, "TARGET");
    assert!(target_after_wand < target_after_scroll);
    assert!(hp(&session, "NEAR") < near_after_scroll);
    assert_eq!(hp(&session, "FAR"), 500);
    {
        let wand_events = &session.recent_combat_events()[wand_events_start..];
        assert!(wand_events.iter().any(|event| matches!(
            event,
            CombatEvent::DamageApplied { target, .. } if *target == target_id
        )));
    }
    assert_eq!(session.seculorum("P"), seculorum_before);
    let after_floats = session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .profile_floats;
    for index in 20..=24 {
        assert!(
            (after_floats[index] - before_floats[index]).abs() < 1e-6,
            "scroll/wand cast must not shift resistance index {index}"
        );
    }
    assert_eq!(backpack_count(&session, "wand_fireball"), 1);
    let wand_id = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id(session.items(), session.item_db(), "wand_fireball")
        .expect("wand lookup")
        .expect("wand item");
    assert_eq!(session.items().get_active(wand_id).unwrap().charges, 4);

    let snapshot = session.item_effect_snapshot();
    for source in ["scroll", "wand"] {
        assert!(
            snapshot.recent_events.iter().any(|event| matches!(
                event,
                ItemEffectEvent::SpellCast { spell, source: event_source, .. }
                    if spell == "fireball" && event_source == source
            )),
            "missing SpellCast event for source {source}"
        );
    }

    let haste = session
        .use_item("P", "mscroll_haste")
        .expect("use haste scroll")
        .expect("haste scroll spec");
    assert_eq!(haste.spec.action_id, 48);
    assert_eq!(haste.spec.spell, Some("haste"));
    assert!(haste.applied);
    assert_eq!(haste.consumed_units, 1);
    assert_eq!(backpack_count(&session, "mscroll_haste"), 0);
    assert_eq!(session.status_strength("P", "haste"), Some(0.5));
    assert!(
        session
            .active_statuses("P")
            .iter()
            .any(|status| status.name == "haste")
    );
    assert!((session.status_move_multiplier("P") - 1.5).abs() < 1e-6);
    assert!(matches!(
        item_spell_effect("fireball"),
        SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            ..
        }
    ));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn retail_bomb_and_poison_lethal_ticks_route_through_combat_events() {
    let root = game_root();
    let mut bomb_session = real_session(&root, 7603);
    configure_player(&mut bomb_session, 100, 100, 20, 100);
    let victim_id = spawn_target(&mut bomb_session, "VICTIM", 5);
    award(&mut bomb_session, "hurt_bomb");
    let armed = bomb_session
        .use_item("P", "hurt_bomb")
        .expect("use hurt_bomb")
        .expect("hurt bomb spec");
    assert_eq!(armed.spec.action_id, 22);
    assert_eq!(armed.spec.bomb, Some("hurt_bomb"));
    assert_eq!(armed.consumed_units, 1);
    bomb_session.advance_ticks(9);
    assert_eq!(hp(&bomb_session, "VICTIM"), 5);
    bomb_session.tick();
    assert_eq!(hp(&bomb_session, "VICTIM"), 0);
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
    assert!(
        bomb_session
            .item_effect_snapshot()
            .recent_events
            .iter()
            .any(|event| matches!(
                event,
                ItemEffectEvent::BombDamage { target, hp_after: 0, .. }
                    if target == "VICTIM"
            ))
    );
    let victim_actor = bomb_session
        .ai()
        .find_actor_by_name("VICTIM")
        .expect("victim actor");
    assert!(!bomb_session.ai().actor(victim_actor).unwrap().alive);

    let mut poison_session = real_session(&root, 7604);
    configure_player(&mut poison_session, 10, 100, 20, 100);
    let player_id = poison_session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .id
        .0;
    award(&mut poison_session, "ptn_poison");
    let poison = poison_session
        .use_item("P", "ptn_poison")
        .expect("use ptn_poison")
        .expect("ptn_poison spec");
    assert_eq!(poison.spec.action_id, 18);
    assert_eq!(poison.spec.poison_strength, Some(50.0));
    assert_eq!(hp(&poison_session, "P"), 10);
    assert!(
        poison_session
            .active_afflictions("P")
            .contains(&"poison".to_owned())
    );
    poison_session.advance_ticks(10);
    assert_eq!(hp(&poison_session, "P"), 0);
    assert!(poison_session.player_is_dead());
    assert!(poison_session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied {
                target,
                hp_before: 10,
                hp_after: 0,
                died: true,
                ..
            } if *target == player_id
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
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn retail_seculorum_balance_resistance_shift_and_sense_gating() {
    let root = game_root();
    let mut session = real_session(&root, 7605);
    configure_player(&mut session, 50, 100, 20, 100);
    spawn_target(&mut session, "TARGET", 500);

    assert_eq!(session.sense_seculorum("P"), None);
    session.set_flag("f_SECULORUM", 0);
    assert_eq!(session.sense_seculorum("P"), Some(Seculorum::balanced()));
    session.remove_flag("f_SECULORUM");
    assert_eq!(session.sense_seculorum("P"), None);

    session.set_flag("f_ATTUNED_DREAMS", 0);
    session.sync_attuned_schools_from_flags("P");
    let book = session.spellbook("P");
    assert!(book.attuned_schools.contains(&SpellSchool::Dreams));
    for id in [267, 274, 290, 301, 320] {
        assert!(book.learned_spells.contains(&id), "learned {id}");
    }
    assert_eq!(session.sense_seculorum("P"), Some(Seculorum::balanced()));
    assert_eq!(session.seculorum("P"), Seculorum::balanced());
    assert_eq!(session.seculorum("P").total(), 0);

    let before_floats = session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .profile_floats;
    let outcome = session
        .cast_spell("P", 290, Some("TARGET"))
        .expect("cast Fire Bolt");
    assert_eq!(outcome.mana_after, 85);
    let seculorum = session.seculorum("P");
    assert_eq!(seculorum.total(), 0);
    assert!(seculorum.is_balanced());
    assert_eq!(seculorum.fire, 1);
    assert_eq!(seculorum.earth, -1);
    assert_eq!(
        (seculorum.air, seculorum.water, seculorum.spirit),
        (0, 0, 0)
    );

    let after_floats = session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .profile_floats;
    assert!(
        after_floats[20] > before_floats[20],
        "fire resistance rises"
    );
    assert!(
        after_floats[23] < before_floats[23],
        "earth resistance falls"
    );
    assert!((after_floats[20] - before_floats[20] - 0.01).abs() < 1e-5);
    assert!((after_floats[23] - before_floats[23] + 0.01).abs() < 1e-5);
    for index in [21, 22, 24] {
        assert!(
            (after_floats[index] - before_floats[index]).abs() < 1e-6,
            "unshifted resistance index {index}"
        );
    }
}
