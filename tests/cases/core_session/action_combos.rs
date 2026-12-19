//! Focused sidebar, action-slot, combo editor, and combo executor tests (#70).

use crate::common::Fixture;
use opensoulbringer::app::input::{InputAction, action_slot_takes_priority};
use opensoulbringer::app::parity::{
    ActionMarker, DamageMarker, MagicElement, SidebarCategory, action_sidebar_view,
    combo_editor_view,
};
use opensoulbringer::app::terrain::hud_state_from_session;
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::session::{
    ComboButtonOutcome, ComboStopReason, GameSession, PlayerAttackOutcome, SessionConfig,
    SidebarSlotOutcome, SpellSchool,
};

fn obj_line(bucket: u8, id: &str, class: u16, subtype: u16, max_stack: u8) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = format!("na_{id}");
    tokens[3] = "ude999".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[17] = subtype.to_string();
    tokens[18] = "100".to_owned();
    tokens[26] = "1".to_owned();
    tokens[27] = "10".to_owned();
    tokens[28] = max_stack.to_string();
    tokens[31] = "25".to_owned();
    tokens[32] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "0".to_owned();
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

fn fixture() -> Fixture {
    let fixture = Fixture::new();
    let obj = [
        obj_line(1, "apple", 2, 0, 1),
        obj_line(1, "bread", 2, 0, 1),
        obj_line(1, "ptn_heal_l", 4, 0, 1),
        obj_line(1, "mscroll_fireball", 4, 0, 1),
        obj_line(1, "allis_key", 1, 0, 1),
        obj_line(1, "trinkets_book", 0, 0, 1),
        obj_line(5, "knife", 3, 2, 1),
        obj_line(5, "bow", 5, 5, 1),
        obj_line(1, "dreams_book", 0, 0, 1),
        obj_line(1, "advicebook", 0, 0, 1),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &obj);
    let mut actions = vec![
        action_line(0, "apple", "eat", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(1, "bread", "eat", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(6, "ptn_heal_l", "drink", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(41, "allis_key", "unlock", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(46, "mscroll_fireball", "read", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(
            297,
            "trinkets_book",
            "firebolt",
            "#",
            10,
            1,
            "MSP_ARC1",
            100,
            2,
            0,
            "Fire",
        ),
        action_line(
            900, "bow", "shoot", "MSL", 0, 1, "MSP_BOW1", 400, 8, 0, "Arrows",
        ),
        // Real retail-shaped named spell record: object_id None, school token
        // Dreams, label act044 (Fire Bolt / e_act044).
        action_line(
            290, "#", "act044", "#", 15, 1, "MSP_1LB1", 364, 8, 0, "Dreams",
        ),
    ];
    for offset in 0..6 {
        let id = 512 + offset;
        let label = if offset == 0 { "cut" } else { "knife_cut" };
        actions.push(action_line(
            id,
            "knife",
            label,
            "M1H",
            0,
            (offset + 1) as u16,
            "#",
            0,
            0,
            0,
            "#",
        ));
    }
    fixture.write_text("data/actions.dat", &actions.join("\n"));
    fixture
}

fn session(fixture: &Fixture, items: &[&str]) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(710)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    for item in items {
        session
            .execute_action("AwardOb", &["P", item, item, "1"])
            .expect("award item");
    }
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.secondary[0] = 100;
        player.max_hp = 100;
        player.hp = 50;
    }
    session.refresh_action_sidebar();
    session
}

fn spawn_brigand(session: &mut GameSession, hp: i16) -> CharacterId {
    let mut spawn = CharacterSpawn::new("BRIGAND", "brigand");
    spawn.position = WorldPosition::new(220, 282, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn BRIGAND")
}

fn knife_combo_session(fixture: &Fixture, hp: i16) -> (GameSession, CharacterId) {
    let mut session = session(fixture, &["knife"]);
    let brigand = spawn_brigand(&mut session, hp);
    session.select_sidebar_category(InputAction::SelectMeleeWeapons);
    session.set_combo_editor_open(true);
    let editor = session.combo_editor_mut();
    editor.begin_rename();
    while editor.rename_backspace() {}
    editor.rename_text("Brigand Basher");
    editor.confirm_rename().expect("rename");
    session.persist_combo_editor();
    let action = session
        .action_sidebar()
        .current_action()
        .expect("knife action")
        .clone();
    assert_eq!(
        action.markers,
        vec![ActionMarker::Damage(DamageMarker::Cut)]
    );
    for _ in 0..2 {
        let index = session
            .combo_editor_mut()
            .add_action(action.to_combo_action())
            .expect("add combo action");
        session.combo_editor_mut().select_action(Some(index));
    }
    session
        .combo_editor_mut()
        .set_loop_start(Some(0))
        .expect("loop to first");
    session.persist_combo_editor();
    (session, brigand)
}

#[test]
fn action_slot_keys_resolve_contextually_against_movement_and_interact() {
    // Q top action wins when ready; otherwise UseKey remains.
    assert!(action_slot_takes_priority(0, true, false, true));
    assert!(!action_slot_takes_priority(0, false, true, false));
    // W movement wins unless a combat target is selected.
    assert!(!action_slot_takes_priority(1, true, false, false));
    assert!(action_slot_takes_priority(1, true, true, false));
    // E interact wins when a world target is available; otherwise slot 3.
    assert!(!action_slot_takes_priority(2, true, true, true));
    assert!(action_slot_takes_priority(2, true, true, false));
    // R/T have no conflicting gameplay binding.
    assert!(action_slot_takes_priority(3, true, false, true));
    assert!(action_slot_takes_priority(4, true, false, true));
    assert!(!action_slot_takes_priority(5, true, true, false));
}

#[test]
fn sidebar_populates_six_categories_limits_and_invokes_selected_actions() {
    let fixture = fixture();
    let mut session = session(
        &fixture,
        &[
            "apple",
            "bread",
            "ptn_heal_l",
            "mscroll_fireball",
            "allis_key",
            "trinkets_book",
            "knife",
            "bow",
        ],
    );
    let categories = session.sidebar_objects_for_player();
    assert_eq!(categories.len(), 6);
    assert_eq!(
        categories[&SidebarCategory::Food]
            .iter()
            .map(|object| object.name.as_str())
            .collect::<Vec<_>>(),
        vec!["apple", "bread"]
    );
    assert_eq!(
        categories[&SidebarCategory::PotionsScrolls]
            .iter()
            .map(|object| object.name.as_str())
            .collect::<Vec<_>>(),
        vec!["ptn_heal_l", "mscroll_fireball"]
    );
    assert_eq!(categories[&SidebarCategory::RangedWeapons][0].name, "bow");
    assert_eq!(
        categories[&SidebarCategory::Miscellaneous][0].name,
        "allis_key"
    );
    assert_eq!(
        categories[&SidebarCategory::MagicBooks][0].name,
        "trinkets_book"
    );

    // Six weapon records in actions.dat collapse to the manual maximum of 5.
    let knife = &categories[&SidebarCategory::MeleeWeapons][0];
    assert_eq!(knife.actions().len(), 5);
    assert_eq!(knife.actions()[0].action_id, Some(512));
    assert_eq!(
        knife.actions()[0].markers,
        vec![ActionMarker::Damage(DamageMarker::Cut)]
    );
    let bow = &categories[&SidebarCategory::RangedWeapons][0].actions()[0];
    assert!(bow.markers.contains(&ActionMarker::Targeted));
    assert!(
        bow.markers
            .contains(&ActionMarker::Damage(DamageMarker::Pierce))
    );
    let spell = &categories[&SidebarCategory::MagicBooks][0].actions()[0];
    assert_eq!(spell.action_id, Some(297));
    assert!(spell.markers.contains(&ActionMarker::Targeted));
    assert!(
        spell
            .markers
            .contains(&ActionMarker::Element(MagicElement::Fire))
    );
    assert!(spell.enabled);

    // Deterministic category selection, highlight, and object cycling.
    assert!(session.select_sidebar_category(InputAction::SelectMeleeWeapons));
    assert_eq!(
        session.action_sidebar().selected_category(),
        SidebarCategory::MeleeWeapons
    );
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("knife")
    );
    assert!(session.select_sidebar_action_index(1));
    let view = action_sidebar_view(session.action_sidebar());
    assert_eq!(view.current_action, Some(1));
    assert!(view.actions[1].selected);
    assert_eq!(session.player_selected_action(), Some(513));

    session.select_sidebar_category(InputAction::SelectFood);
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("apple")
    );
    assert!(session.cycle_sidebar_object(1));
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("bread")
    );
    assert!(session.cycle_sidebar_object(1));
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("apple")
    );
    assert!(session.cycle_sidebar_object(-1));
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("bread")
    );

    // Food action: highlight clears the attack selection and pressing the
    // slot consumes the stack and heals.
    session.select_sidebar_category(InputAction::SelectFood);
    let apple_action = session
        .action_sidebar()
        .current_action()
        .expect("apple action")
        .clone();
    assert_eq!(apple_action.action_id, Some(0));
    assert!(!session.sidebar_slot_ready(1));
    let food_outcome = session.activate_sidebar_slot(0);
    assert!(matches!(
        food_outcome,
        SidebarSlotOutcome::UsedItem {
            applied: true,
            consumed_units: 1,
            ..
        }
    ));
    assert_eq!(session.player_selected_action(), None);
    let hp = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    assert_eq!(hp, 70);
    session.refresh_action_sidebar();
    assert_eq!(
        session
            .sidebar_objects_for_player()
            .get(&SidebarCategory::Food)
            .map(Vec::len),
        Some(1),
        "consumed apple disappears from the live sidebar"
    );

    // Potion action invokes through the decoded item-use table.
    session.select_sidebar_category(InputAction::SelectPotionsScrolls);
    let potion_outcome = session.activate_sidebar_slot(0);
    assert!(matches!(
        potion_outcome,
        SidebarSlotOutcome::UsedItem {
            applied: true,
            consumed_units: 1,
            ..
        }
    ));
    let hp = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    assert_eq!(hp, 100);

    // Magic book action greys out when mana is insufficient.
    session.select_sidebar_category(InputAction::SelectMagicBooks);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .secondary[0] = 5;
    session.refresh_action_sidebar();
    assert!(!session.sidebar_slot_ready(0));
    assert!(matches!(
        session.activate_sidebar_slot(0),
        SidebarSlotOutcome::Disabled { .. }
    ));

    // Weapon action selection invokes the #71 player action attack.
    spawn_brigand(&mut session, 100);
    session.select_sidebar_category(InputAction::SelectMeleeWeapons);
    session.select_sidebar_action_index(0);
    let weapon_outcome = session.activate_sidebar_slot(0);
    match weapon_outcome {
        SidebarSlotOutcome::Attack { outcome, .. } => {
            assert!(matches!(
                outcome,
                PlayerAttackOutcome::Started { action_id: 512, .. }
            ));
        }
        other => panic!("expected weapon attack, got {other:?}"),
    }
}

#[test]
fn quickstart_brigand_basher_combo_builds_loops_executes_and_stops_on_death() {
    let fixture = fixture();
    let (mut session, brigand) = knife_combo_session(&fixture, 300);
    let combo = session.combo_editor().current_combo().clone();
    assert_eq!(combo.name, "Brigand Basher");
    assert_eq!(combo.actions.len(), 2);
    assert_eq!(combo.loop_start, Some(0));
    for action in &combo.actions {
        assert_eq!(action.action_id, Some(512));
        assert_eq!(action.object_id.as_deref(), Some("knife"));
        assert_eq!(
            action.markers,
            vec![ActionMarker::Damage(DamageMarker::Cut)]
        );
    }
    // Combo rows are mirrored into marked MacroStore entries.
    assert!(
        session
            .macros()
            .combo_entries()
            .iter()
            .any(|(name, ids, loop_start)| name == "Brigand Basher"
                && ids == &vec![Some(512), Some(512)]
                && *loop_start == Some(0))
    );

    // Outside combat the combo button refuses to start.
    assert_eq!(
        session.activate_combo_button(0),
        ComboButtonOutcome::NotInCombat
    );
    assert_eq!(session.combo_editor().current_combo().actions.len(), 2);

    expect_selected(session.target_select("BRIGAND"), "BRIGAND");
    let started = session.activate_combo_button(0);
    assert!(matches!(started, ComboButtonOutcome::Started(_)));
    let active = session.active_combo().expect("active combo");
    assert_eq!(active.combo_name, "Brigand Basher");
    assert_eq!(active.target, brigand);
    assert_eq!(active.loop_start, Some(0));

    // Two actions loop back to the first: watch for at least three starts.
    let mut starts = 0usize;
    for _ in 0..140 {
        session.tick();
        starts = session
            .recent_combat_events()
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    CombatEvent::ActionAttackStarted { action_id: 512, .. }
                )
            })
            .count();
        if starts >= 3 {
            break;
        }
    }
    assert!(
        starts >= 3,
        "loop did not wrap to the first action ({starts})"
    );
    assert!(session.active_combo().is_some(), "loop keeps running");
    let hp_mid = session
        .entities()
        .find_character(brigand)
        .expect("BRIGAND")
        .hp;
    assert!(
        hp_mid < 300 && hp_mid > 0,
        "target should still be alive: {hp_mid}"
    );

    // Target death stops the loop.
    session
        .entities_mut()
        .character_mut(brigand)
        .expect("BRIGAND")
        .set_hp(0);
    session.tick();
    assert!(session.active_combo().is_none());
    let stop = session.last_combo_stop().expect("stop record");
    assert_eq!(stop.combo_index, 0);
    assert_eq!(stop.combo_name, "Brigand Basher");
    assert_eq!(stop.reason, ComboStopReason::TargetDied);
    let starts_at_stop = session
        .recent_combat_events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                CombatEvent::ActionAttackStarted { action_id: 512, .. }
            )
        })
        .count();
    for _ in 0..20 {
        session.tick();
    }
    let starts_after = session
        .recent_combat_events()
        .iter()
        .filter(|event| {
            matches!(
                event,
                CombatEvent::ActionAttackStarted { action_id: 512, .. }
            )
        })
        .count();
    assert_eq!(starts_at_stop, starts_after);
}

#[test]
fn combo_stops_on_target_loss_move_new_action_and_completion() {
    let fixture = fixture();
    let (mut session, brigand) = knife_combo_session(&fixture, 300);
    session.target_select("BRIGAND");

    // Target canceled.
    assert!(matches!(
        session.activate_combo_button(0),
        ComboButtonOutcome::Started(_)
    ));
    let _ = session.target_cancel();
    assert_eq!(
        session.last_combo_stop().map(|stop| stop.reason.clone()),
        Some(ComboStopReason::TargetLost)
    );

    // Player movement stops the combo immediately.
    session.target_select("BRIGAND");
    assert!(matches!(
        session.activate_combo_button(0),
        ComboButtonOutcome::Started(_)
    ));
    assert!(session.move_player(-24, 0));
    assert_eq!(
        session.last_combo_stop().map(|stop| stop.reason.clone()),
        Some(ComboStopReason::PlayerMoved)
    );

    // A new player action stops the combo.
    session.target_select("BRIGAND");
    assert!(matches!(
        session.activate_combo_button(0),
        ComboButtonOutcome::Started(_)
    ));
    let _ = session.player_action_attack_current(512);
    assert_eq!(
        session.last_combo_stop().map(|stop| stop.reason.clone()),
        Some(ComboStopReason::NewAction)
    );

    // Target movement stops the combo on the next tick.
    session.target_select("BRIGAND");
    assert!(matches!(
        session.activate_combo_button(0),
        ComboButtonOutcome::Started(_)
    ));
    session
        .entities_mut()
        .character_mut(brigand)
        .expect("BRIGAND")
        .position = WorldPosition::new(240, 282, 0);
    session.tick();
    assert_eq!(
        session.last_combo_stop().map(|stop| stop.reason.clone()),
        Some(ComboStopReason::TargetMoved)
    );

    // A non-looping combo that consumes its only action finishes.
    session
        .execute_action("AwardOb", &["P", "apple", "apple", "1"])
        .expect("award apple");
    session.refresh_action_sidebar();
    let mut one_action = opensoulbringer::app::parity::ComboDefinition::new("Snack");
    session.select_sidebar_category(InputAction::SelectFood);
    let apple = session
        .action_sidebar()
        .current_action()
        .expect("apple")
        .clone();
    one_action.actions.push(apple.to_combo_action());
    let index = session.combo_editor_mut().add_combo(one_action);
    session.combo_editor_mut().select_combo(index);
    session.persist_combo_editor();
    session
        .entities_mut()
        .character_mut(brigand)
        .expect("BRIGAND")
        .position = WorldPosition::new(220, 282, 0);
    session.target_select("BRIGAND");
    assert!(session.start_combo(index).is_ok());
    assert_eq!(
        session.last_combo_stop().map(|stop| stop.reason.clone()),
        Some(ComboStopReason::Finished)
    );
    assert!(session.active_combo().is_none());
}

fn expect_selected(outcome: opensoulbringer::session::TargetSelectionOutcome, name: &str) {
    match outcome {
        opensoulbringer::session::TargetSelectionOutcome::Selected { target_name, .. }
            if target_name == name => {}
        other => panic!("expected selected {name}, got {other:?}"),
    }
}

#[test]
fn combo_editor_and_hud_views_reflect_live_sidebar_and_combos() {
    let fixture = fixture();
    let mut session = session(&fixture, &["knife", "apple"]);
    session.select_sidebar_category(InputAction::SelectMeleeWeapons);
    assert!(session.select_sidebar_action_index(0));
    session.set_combo_editor_open(true);
    session.combo_editor_mut().begin_rename();
    while session.combo_editor_mut().rename_backspace() {}
    session.combo_editor_mut().rename_text("Brigand Basher");
    session.combo_editor_mut().confirm_rename().expect("rename");
    let action = session
        .action_sidebar()
        .current_action()
        .expect("apple action")
        .clone();
    session
        .combo_editor_mut()
        .add_action(action.to_combo_action())
        .expect("add");
    session
        .combo_editor_mut()
        .set_loop_start(Some(0))
        .expect("loop");
    session.persist_combo_editor();
    for index in 1..10 {
        let combo =
            opensoulbringer::app::parity::ComboDefinition::new(format!("Combo{}", index + 1));
        session.combo_editor_mut().add_combo(combo);
    }
    session.persist_combo_editor();

    let editor_view = combo_editor_view(session.combo_editor());
    assert!(!editor_view.renaming);
    assert_eq!(editor_view.actions.len(), 1);
    assert_eq!(editor_view.actions[0].markers, vec!["Cut"]);
    assert_eq!(editor_view.loop_start, Some(0));
    assert!(editor_view.loop_line_visible);

    let sidebar_view = action_sidebar_view(session.action_sidebar());
    assert_eq!(sidebar_view.categories.len(), 6);
    assert_eq!(sidebar_view.current_category, SidebarCategory::MeleeWeapons);
    assert_eq!(sidebar_view.current_object.as_deref(), Some("knife"));
    assert_eq!(sidebar_view.current_action, Some(0));
    assert_eq!(sidebar_view.combos.len(), 10);
    assert_eq!(sidebar_view.combos[0].label, "Brigand Basher");

    let hud = hud_state_from_session(&session, None);
    let sidebar = hud.sidebar.expect("HUD sidebar");
    assert_eq!(sidebar.category, "Melee Weapons");
    assert_eq!(sidebar.object, "knife");
    assert_eq!(sidebar.actions[0].slot, Some(0));
    assert_eq!(sidebar.actions[0].markers, "Cut");
    assert!(sidebar.actions[0].selected);
    assert_eq!(sidebar.combo_buttons.len(), 10);
    assert_eq!(sidebar.combo_buttons[0].label, "1");
    assert_eq!(sidebar.combo_buttons[9].label, "0");
    let editor = hud.combo_editor.expect("HUD combo editor");
    assert_eq!(editor.combo_name, "Brigand Basher");
    assert_eq!(editor.actions.len(), 1);
    assert_eq!(editor.actions[0].markers, "Cut");
    assert!(editor.actions[0].loop_start);

    // Closing the editor hides only the overlay; the sidebar stays live.
    session.set_combo_editor_open(false);
    let hud = hud_state_from_session(&session, None);
    assert!(hud.combo_editor.is_none());
    assert!(hud.sidebar.is_some());
}

#[test]
fn magic_book_sidebar_uses_school_spells_and_casts_through_cast_spell() {
    let fixture = fixture();
    let mut session = session(&fixture, &["dreams_book"]);
    session.set_flag("f_ATTUNED_DREAMS", 0);
    session.refresh_action_sidebar();
    let categories = session.sidebar_objects_for_player();
    let books = &categories[&SidebarCategory::MagicBooks];
    assert_eq!(books.len(), 1);
    assert_eq!(books[0].name, "dreams_book");
    let spell = &books[0].actions()[0];
    assert_eq!(spell.action_id, Some(290));
    assert_eq!(spell.name, "e_act044");
    assert!(spell.markers.contains(&ActionMarker::Targeted));
    assert!(
        spell
            .markers
            .contains(&ActionMarker::Element(MagicElement::Fire))
    );
    assert!(spell.enabled);
    assert!(
        session
            .spellbook("P")
            .attuned_schools
            .contains(&SpellSchool::Dreams)
    );

    let brigand = spawn_brigand(&mut session, 100);
    session.select_sidebar_category(InputAction::SelectMagicBooks);
    let outcome = session.activate_sidebar_slot(0);
    match &outcome {
        SidebarSlotOutcome::CastSpell { outcome, .. } => {
            assert_eq!(outcome.action_id, 290);
            assert_eq!(outcome.spell, "act044");
            assert_eq!(outcome.name_key, "e_act044");
            assert_eq!(outcome.school, SpellSchool::Dreams);
            assert_eq!(outcome.mana_cost, 15);
            assert_eq!(outcome.mana_before, 100);
            assert_eq!(outcome.mana_after, 85);
            assert_eq!(outcome.target.as_deref(), Some("BRIGAND"));
        }
        other => panic!("expected spell cast, got {other:?}"),
    }
    let feedback = outcome.message();
    assert!(
        feedback.starts_with("e_act044:"),
        "cast feedback must use the localization key: {feedback}"
    );
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .secondary[0],
        85
    );
    assert!(
        session
            .entities()
            .find_character(brigand)
            .expect("BRIGAND")
            .hp
            < 100
    );
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::DamageApplied { target, .. } if *target == brigand.0
    )));

    // Insufficient mana disables the school row.
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .secondary[0] = 5;
    session.refresh_action_sidebar();
    session.select_sidebar_category(InputAction::SelectMagicBooks);
    assert!(!session.sidebar_slot_ready(0));
    assert!(matches!(
        session.activate_sidebar_slot(0),
        SidebarSlotOutcome::Disabled { .. }
    ));
}
