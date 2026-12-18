//! Clean-room manual parity tests using synthetic data only.

use opensoulbringer::app::input::{
    ActionSupport, BindingMap, InputAction, TargetArrowCommand, TargetArrowPolicy, parse_key_name,
};
use opensoulbringer::app::parity::{
    ACTION_SLOT_COUNT, ActionMarker, ActionSidebarState, ActionSidebarView, BloodSetting,
    COMBO_BUTTON_COUNT, CharacterPanelState, CharacterStat, ComboAction, ComboDefinition,
    ComboEditorState, ComboError, CursorClickAction, CursorContext, CursorController, CursorKind,
    CursorState, DamageMarker, EffectsSetting, HoverTarget, JournalEntry, JournalPanelState,
    MAX_ACTIONS_PER_OBJECT, MAX_COMBO_ACTIONS, MagicElement, OptionsControlId, OptionsControlKind,
    OptionsPanelState, OptionsValues, PanelScreen, PrimaryClickIntent, RunState, SaveLoadFlowState,
    SaveLoadMode, SaveLoadOutcome, SaveLoadPrompt, SaveLoadSlot, SaveLoadStage, ScreenShortcut,
    SidebarAction, SidebarCategory, SidebarError, SidebarObject, TextDisplaySetting,
    action_sidebar_view, character_panel_view, combo_editor_view, journal_panel_view,
    options_panel_view, primary_click_intent, save_load_flow_view, screen_shortcut_for_actions,
};
use opensoulbringer::config::AudioSection;
use opensoulbringer::entity::MAX_CHARACTER_LEVEL;
use opensoulbringer::inventory::ItemClass;
use winit::keyboard::KeyCode;

#[test]
fn every_input_action_has_explicit_handler_or_unsupported_status() {
    for action in InputAction::all() {
        let status = action.support_status();
        assert!(!status.reason().trim().is_empty(), "{action:?}");
        assert!(status.is_handled(), "{action:?} must have a live handler");
    }
    // Sidebar, action slots, combo buttons, and combo editor are live.
    for action in [
        InputAction::ToggleCharacter,
        InputAction::ToggleCombo,
        InputAction::SelectPotionsScrolls,
        InputAction::SelectMagicBooks,
        InputAction::SelectRangedWeapons,
        InputAction::SelectMeleeWeapons,
        InputAction::SelectFood,
        InputAction::SelectMiscellaneous,
        InputAction::CycleActionForward,
        InputAction::CycleActionBackward,
        InputAction::ActivateActionSlot(0),
        InputAction::ActivateCombo(0),
    ] {
        assert!(
            action.support_status().is_handled(),
            "{action:?} must be live"
        );
    }
}

#[test]
fn character_panel_tracks_five_stats_points_and_level_cap() {
    assert_eq!(CharacterStat::ALL.len(), 5);
    let mut panel = CharacterPanelState::new("Hero")
        .with_points(3)
        .with_stats([2, 3, 4, 5, 6])
        .with_vitals(25, 40, 10, 20);
    panel.experience = 120;
    panel.next_level_experience = Some(300);
    panel.defense = 7;
    panel.gold = 55;
    assert_eq!(panel.stats, [2, 3, 4, 5, 6]);
    assert!(panel.increment(CharacterStat::Speed));
    assert!(panel.increment(CharacterStat::Speed));
    assert_eq!(panel.stats[2], 6);
    assert_eq!(panel.pending_spent(CharacterStat::Speed), 2);
    assert_eq!(panel.advancement_points, 1);
    assert!(panel.decrement(CharacterStat::Speed));
    assert_eq!(panel.stats[2], 5);
    assert_eq!(panel.pending_spent(CharacterStat::Speed), 1);
    assert_eq!(panel.advancement_points, 2);
    assert!(!panel.decrement(CharacterStat::Combat));

    let mut view = character_panel_view(&panel);
    assert_eq!(view.stat_rows.len(), 5);
    assert_eq!(view.level, 1);
    assert_eq!(view.max_level, 41);
    assert_eq!(view.experience_text, "120 / 300");
    assert_eq!(view.hp_text, "25/40");
    assert_eq!(view.mana_text, "10/20");
    assert_eq!(view.defense, 7);
    assert_eq!(view.gold, 55);
    assert!(!view.seculorum_visible);
    assert!(view.seculorum_text.is_none());

    // Leaving locks already spent points and carries unspent points forward.
    let commit = panel.leave_panel();
    assert_eq!(commit.locked_points, 1);
    assert_eq!(commit.carried_points, 2);
    assert_eq!(commit.stats[2], 5);
    assert!(!panel.is_open());
    assert!(!panel.increment(CharacterStat::Speed));
    assert!(panel.decrement(CharacterStat::Speed) == false);
    panel.reopen_panel();
    assert!(panel.is_open());
    assert!(!panel.decrement(CharacterStat::Speed));
    assert_eq!(panel.advancement_points, 2);

    // Level-up grants points, and level 41 is the highest attainable level.
    panel.set_level(40);
    assert!(panel.level_up(6));
    assert_eq!(panel.level, 41);
    assert_eq!(panel.advancement_points, 8);
    assert!(!panel.level_up(6));
    assert_eq!(panel.level, 41);
    panel.set_level(99);
    assert_eq!(panel.level, MAX_CHARACTER_LEVEL);
    assert_eq!(MAX_CHARACTER_LEVEL, 41);
    panel.seculorum = Some([1, 2, 3, 4, 5]);
    view = character_panel_view(&panel);
    assert!(view.seculorum_visible);
    assert!(view.seculorum_text.is_some());
}

#[test]
fn combo_editor_enforces_actions_loop_and_rename_rules() {
    let mut editor = ComboEditorState::default();
    assert_eq!(editor.combo_count(), 1);
    assert_eq!(editor.current_combo().name, "Combo1");
    for index in 0..MAX_COMBO_ACTIONS {
        let mut action = ComboAction::new(format!("Action {index}")).with_action_id(index as i32);
        if index == 0 {
            action = action.with_marker(ActionMarker::Damage(DamageMarker::Cut));
        }
        if index == 1 {
            action = action.with_marker(ActionMarker::Targeted);
        }
        if index == 2 {
            action = action.with_marker(ActionMarker::Element(MagicElement::Fire));
        }
        assert_eq!(editor.add_action(action).expect("action"), index);
    }
    assert_eq!(MAX_COMBO_ACTIONS, 15);
    assert_eq!(
        editor.add_action(ComboAction::new("overflow")),
        Err(ComboError::MaxActions { max: 15 })
    );
    assert_eq!(editor.actions().len(), 15);

    assert!(editor.set_loop_start(Some(3)).is_ok());
    assert_eq!(editor.loop_start(), Some(3));
    assert!(editor.toggle_loop_at(5).expect("toggle"));
    assert_eq!(editor.loop_start(), Some(5));
    assert_eq!(editor.toggle_loop_at(5).expect("toggle off"), false);
    assert_eq!(editor.loop_start(), None);
    editor.set_loop_start(Some(4)).expect("loop");

    // Removing an earlier action moves the loop anchor with its action.
    let removed = editor.remove_action(1).expect("remove");
    assert_eq!(removed.name, "Action 1");
    assert_eq!(editor.loop_start(), Some(3));
    assert_eq!(editor.actions().len(), 14);

    // Moving keeps the loop anchor on the moved action and tracks selection.
    assert!(editor.select_action(Some(3)));
    editor.move_action(3, 0).expect("move action");
    assert_eq!(editor.loop_start(), Some(0));
    assert_eq!(editor.selected_action_index(), Some(0));
    assert_eq!(editor.actions()[0].name, "Action 4");

    // Rename flow: click name, type, optional backspace, Return confirms.
    assert!(!editor.is_renaming());
    assert!(editor.confirm_rename().is_err());
    assert!(editor.begin_rename());
    while editor.rename_backspace() {}
    assert!(editor.rename_text("Brigand Basher"));
    assert_eq!(editor.name_buffer(), Some("Brigand Basher"));
    editor.confirm_rename().expect("rename");
    assert_eq!(editor.current_combo().name, "Brigand Basher");
    assert!(!editor.is_renaming());

    assert!(editor.begin_rename());
    assert_eq!(editor.name_buffer(), Some("Brigand Basher"));
    while editor.rename_backspace() {}
    assert_eq!(editor.confirm_rename(), Err(ComboError::EmptyName));
    editor.cancel_rename();
    assert_eq!(editor.current_combo().name, "Brigand Basher");
    assert!(editor.rename_to("   ").is_err());
    assert_eq!(editor.rename_to("Second"), Ok(()));
    assert_eq!(editor.current_combo().name, "Second");

    let mut second = ComboDefinition::new("Combo2");
    second.actions.push(ComboAction::new("Slash"));
    let index = editor.add_combo(second);
    assert_eq!(index, 1);
    assert!(editor.select_combo(1));
    assert_eq!(editor.current_combo().name, "Combo2");
    assert_eq!(editor.actions().len(), 1);

    let view = combo_editor_view(&editor);
    assert_eq!(view.combo_names, vec!["Second", "Combo2"]);
    assert_eq!(view.actions.len(), 1);
    assert_eq!(view.max_actions, 15);
    assert!(!view.renaming);
    assert_eq!(view.loop_start, None);

    editor
        .add_action(
            ComboAction::new("Slash").with_marker(ActionMarker::Damage(DamageMarker::Pierce)),
        )
        .expect("add");
    editor.set_loop_start(Some(1)).expect("loop");
    let view = combo_editor_view(&editor);
    assert_eq!(view.actions.len(), 2);
    assert_eq!(view.actions[1].markers, vec!["Pierce"]);
    assert_eq!(view.actions[1].marker_ids, vec!["pierce"]);
    assert!(view.loop_line_visible);
    assert_eq!(view.loop_start, Some(1));
}

#[test]
fn action_sidebar_categories_limits_and_combat_combos() {
    assert_eq!(SidebarCategory::ALL.len(), 6);
    assert_eq!(
        SidebarCategory::from_item_class(ItemClass::PotionScrollBomb),
        Some(SidebarCategory::PotionsScrolls)
    );
    assert_eq!(
        SidebarCategory::from_item_class(ItemClass::FoodHerbMushroom),
        Some(SidebarCategory::Food)
    );
    assert_eq!(
        SidebarCategory::from_item_class(ItemClass::Bow),
        Some(SidebarCategory::RangedWeapons)
    );
    assert_eq!(
        SidebarCategory::from_item_class(ItemClass::MeleeWeapon),
        Some(SidebarCategory::MeleeWeapons)
    );
    assert_eq!(
        SidebarCategory::from_item_class(ItemClass::KeyQuestWand),
        Some(SidebarCategory::Miscellaneous)
    );
    assert_eq!(SidebarCategory::from_item_class(ItemClass::None), None);

    let mut object = SidebarObject::new("Knife");
    for index in 0..MAX_ACTIONS_PER_OBJECT {
        object
            .add_action(SidebarAction::new(format!("Strike {index}")))
            .expect("action");
    }
    assert_eq!(MAX_ACTIONS_PER_OBJECT, 5);
    assert_eq!(
        object.add_action(SidebarAction::new("Overflow")),
        Err(SidebarError::TooManyActions {
            object: "Knife".to_owned(),
            max: 5
        })
    );
    assert_eq!(
        SidebarObject::try_with_actions(
            "TooMany",
            (0..6)
                .map(|i| SidebarAction::new(format!("A{i}")))
                .collect(),
        ),
        Err(SidebarError::TooManyActions {
            object: "TooMany".to_owned(),
            max: 5
        })
    );

    let mut sidebar = ActionSidebarState::new();
    let mut knife = SidebarObject::new("Knife");
    knife
        .add_action(
            SidebarAction::new("Slash").with_markers([ActionMarker::Damage(DamageMarker::Cut)]),
        )
        .expect("slash");
    knife
        .add_action(SidebarAction::new("Throw").with_enabled(false))
        .expect("throw");
    let mut apple = SidebarObject::new("Apple");
    apple
        .add_action(SidebarAction::new("Eat").with_enabled(true))
        .expect("eat");
    sidebar.add_object(SidebarCategory::Food, apple);
    sidebar.add_object(SidebarCategory::MeleeWeapons, knife);
    sidebar.set_objects(
        SidebarCategory::RangedWeapons,
        vec![SidebarObject::new("Bow")],
    );

    assert!(sidebar.select_category_for_action(InputAction::SelectMeleeWeapons));
    assert_eq!(sidebar.selected_category(), SidebarCategory::MeleeWeapons);
    assert_eq!(
        sidebar.current_object().map(|o| o.name.as_str()),
        Some("Knife")
    );
    assert_eq!(
        sidebar.current_action().map(|a| a.name.as_str()),
        Some("Slash")
    );
    assert!(sidebar.select_action(1));
    assert_eq!(sidebar.current_action_index(), Some(1));
    assert!(!sidebar.activate_action_slot(1)); // disabled action
    assert!(sidebar.select_action(0));
    assert!(sidebar.activate_action_slot(0));
    assert!(!sidebar.activate_action_slot(ACTION_SLOT_COUNT));

    assert!(sidebar.select_category(SidebarCategory::Food));
    assert!(sidebar.select_category(SidebarCategory::MeleeWeapons));
    assert!(sidebar.select_category_for_action(InputAction::SelectFood));
    assert_eq!(sidebar.selected_category(), SidebarCategory::Food);
    assert!(sidebar.select_category_index(2));
    assert_eq!(sidebar.selected_category(), SidebarCategory::RangedWeapons);
    assert!(!sidebar.select_category_index(6));

    sidebar.select_category(SidebarCategory::MeleeWeapons);
    let mut second_knife = SidebarObject::new("Dagger");
    second_knife
        .add_action(SidebarAction::new("Stab"))
        .expect("stab");
    sidebar.add_object(SidebarCategory::MeleeWeapons, second_knife);
    assert!(sidebar.cycle_object(1));
    assert_eq!(
        sidebar.current_object().map(|o| o.name.as_str()),
        Some("Dagger")
    );
    assert!(sidebar.cycle_object(1));
    assert_eq!(
        sidebar.current_object().map(|o| o.name.as_str()),
        Some("Knife")
    );
    assert_eq!(sidebar.object_index(), 0);
    assert!(
        sidebar
            .add_action_to_current(SidebarAction::new("Extra"))
            .is_ok()
    );

    // Combos are only usable in combat.
    sidebar.set_combos(vec!["Combo1".to_owned(), "Combo2".to_owned()]);
    assert!(!sidebar.activate_combo(0, false));
    assert!(sidebar.activate_combo(1, true));
    assert_eq!(sidebar.selected_combo_name(), Some("Combo2"));
    assert!(!sidebar.activate_combo(COMBO_BUTTON_COUNT, true));
    assert!(!sidebar.activate_combo(2, true));
    assert!(sidebar.cancel_target_action());
    sidebar.hover_action(Some(0));
    assert_eq!(sidebar.hovered_action(), Some(0));

    let view: ActionSidebarView = action_sidebar_view(&sidebar);
    assert_eq!(view.categories.len(), 6);
    assert_eq!(view.categories[3].category, SidebarCategory::MeleeWeapons);
    assert!(view.categories[3].selected);
    assert_eq!(view.objects.len(), 2);
    assert_eq!(view.current_object.as_deref(), Some("Knife"));
    assert!(view.actions.len() >= 2);
    assert_eq!(view.current_action, Some(0));
    assert_eq!(view.combos.len(), 2);
    assert_eq!(view.selected_combo, Some(1));
    assert_eq!(view.max_actions_per_object, 5);
}

#[test]
fn save_and_load_flows_require_manual_confirmation() {
    let slots = vec![
        SaveLoadSlot::new("Slot 1", "Old Save").with_detail("Demo"),
        SaveLoadSlot::new("Slot 2", "Other Save"),
    ];

    // Load: row click -> Yes/No -> No returns; Yes requests the load.
    let mut load = SaveLoadFlowState::new_load(slots.clone());
    assert_eq!(load.mode(), SaveLoadMode::Load);
    assert_eq!(load.click_slot(1), SaveLoadOutcome::PromptOpened);
    let confirmation = load.confirmation().expect("load confirmation");
    assert_eq!(confirmation.prompt, SaveLoadPrompt::LoadGame);
    assert_eq!(confirmation.slot, 1);
    assert!(confirmation.yes_selected);
    assert_eq!(load.confirm_no(), SaveLoadOutcome::Declined);
    assert_eq!(load.stage(), &SaveLoadStage::Browsing);
    assert_eq!(load.click_slot(0), SaveLoadOutcome::PromptOpened);
    assert_eq!(
        load.confirm_yes(),
        SaveLoadOutcome::LoadRequested { slot: 0 }
    );
    assert_eq!(load.back(), SaveLoadOutcome::Closed);

    // Save: slot click -> type name -> Return -> Yes/No -> Yes writes.
    let mut save = SaveLoadFlowState::new_save(slots.clone());
    assert_eq!(save.mode(), SaveLoadMode::Save);
    assert_eq!(
        save.click_slot(0),
        SaveLoadOutcome::NameEntryStarted { slot: 0 }
    );
    assert_eq!(save.submit_name(), SaveLoadOutcome::NameRequired);
    assert!(save.type_text("  "));
    assert_eq!(save.submit_name(), SaveLoadOutcome::NameRequired);
    while save.backspace() {}
    assert!(!save.backspace());
    assert!(save.type_text("Tower Run"));
    assert_eq!(save.name_buffer(), Some("Tower Run"));
    assert_eq!(save.submit_name(), SaveLoadOutcome::PromptOpened);
    let confirmation = save.confirmation().expect("save confirmation");
    assert_eq!(confirmation.prompt, SaveLoadPrompt::SaveGame);
    assert_eq!(confirmation.slot, 0);
    assert_eq!(confirmation.name.as_deref(), Some("Tower Run"));
    assert_eq!(save.confirm_no(), SaveLoadOutcome::Declined);

    assert_eq!(
        save.activate_selected(),
        SaveLoadOutcome::NameEntryStarted { slot: 0 }
    );
    save.type_text("Final Name");
    assert_eq!(save.submit_name(), SaveLoadOutcome::PromptOpened);
    assert_eq!(
        save.confirm_yes(),
        SaveLoadOutcome::SaveRequested {
            slot: 0,
            name: "Final Name".to_owned()
        }
    );

    // Back returns to row browsing from name entry or confirmation.
    save.click_slot(1);
    save.type_char('X');
    assert_eq!(save.back(), SaveLoadOutcome::None);
    assert_eq!(save.stage(), &SaveLoadStage::Browsing);
    save.click_slot(1);
    save.type_char('X');
    save.submit_name();
    assert_eq!(save.back(), SaveLoadOutcome::Declined);
    assert_eq!(save.stage(), &SaveLoadStage::Browsing);

    assert!(save.select_index(0));
    save.move_selection(1);
    assert_eq!(save.selected_index(), 1);
    save.hover_index(Some(0));
    let view = save_load_flow_view(&save);
    assert_eq!(view.mode, SaveLoadMode::Save);
    assert_eq!(view.rows.len(), 2);
    assert_eq!(view.rows[1].name, "Other Save");
    assert!(view.rows[0].hovered);
    assert!(view.selected == 1);

    let load_view = save_load_flow_view(&SaveLoadFlowState::new_load(slots));
    assert_eq!(load_view.mode, SaveLoadMode::Load);
    assert_eq!(load_view.title, "Load Game");
}

#[test]
fn cursor_model_has_seven_states_and_click_semantics() {
    assert_eq!(CursorKind::ALL.len(), 7);
    assert_eq!(CursorState::normal().kind, CursorKind::Normal);
    assert_eq!(CursorState::cutscene().kind, CursorKind::Cutscene);
    assert_eq!(CursorState::target(true).id(), "target_action.animated");
    assert_eq!(CursorState::target(false).id(), "target_action.still");
    assert!(CursorState::target(true).is_animated());
    assert!(CursorState::target(false).is_still());
    assert!(CursorState::normal().world_click_enabled());
    assert!(!CursorState::cutscene().world_click_enabled());
    assert!(CursorState::normal().world_click_enabled());
    assert!(CursorState::target(true).executes_target_on_click());
    assert!(!CursorState::target(false).executes_target_on_click());

    let contexts = [
        (
            HoverTarget::None,
            CursorState::normal(),
            CursorClickAction::MoveToLocation,
        ),
        (
            HoverTarget::UsableObject,
            CursorState::interact_object(),
            CursorClickAction::InteractObject,
        ),
        (
            HoverTarget::PickableItem,
            CursorState::pickup_item(),
            CursorClickAction::PickupItem,
        ),
        (
            HoverTarget::TalkableCharacter,
            CursorState::talk(),
            CursorClickAction::TalkToCharacter,
        ),
        (
            HoverTarget::AttackableCharacter,
            CursorState::fight(),
            CursorClickAction::AttackCharacter,
        ),
    ];
    for (hover, expected_state, expected_click) in contexts {
        let resolved = CursorContext {
            cutscene: false,
            hover,
            target_action_active: false,
            target_valid: false,
        }
        .resolve();
        assert_eq!(resolved, expected_state);
        assert_eq!(resolved.click_action(), expected_click);
    }

    let cutscene = CursorContext {
        cutscene: true,
        hover: HoverTarget::AttackableCharacter,
        target_action_active: true,
        target_valid: true,
    }
    .resolve();
    assert_eq!(cutscene, CursorState::cutscene());
    assert_eq!(cutscene.click_action(), CursorClickAction::Disabled);

    let target = CursorContext {
        cutscene: false,
        hover: HoverTarget::None,
        target_action_active: true,
        target_valid: true,
    }
    .resolve();
    assert_eq!(target, CursorState::target(true));
    assert_eq!(target.click_action(), CursorClickAction::ExecuteTarget);

    let invalid_target = CursorContext {
        cutscene: false,
        hover: HoverTarget::None,
        target_action_active: true,
        target_valid: false,
    }
    .resolve();
    assert_eq!(invalid_target, CursorState::target(false));
    assert_eq!(
        invalid_target.click_action(),
        CursorClickAction::BlockedInvalidTarget
    );

    let mut controller = CursorController::new();
    assert_eq!(controller.state(), CursorState::normal());
    assert_eq!(
        primary_click_intent(true, true, CursorState::normal()),
        PrimaryClickIntent::DialogueChoice
    );
    assert_eq!(
        primary_click_intent(false, true, CursorState::normal()),
        PrimaryClickIntent::AdvanceSpeech
    );
    assert_eq!(
        primary_click_intent(false, false, CursorState::cutscene()),
        PrimaryClickIntent::World(CursorClickAction::Disabled)
    );
    assert_eq!(
        primary_click_intent(false, false, CursorState::normal()),
        PrimaryClickIntent::World(CursorClickAction::MoveToLocation)
    );
    assert_eq!(
        controller.set_target_action(true, false),
        CursorState::target(false)
    );
    assert_eq!(
        controller.update(false, HoverTarget::TalkableCharacter, false),
        CursorState::target(false)
    );
    assert_eq!(
        controller.cancel_target_action(false, HoverTarget::UsableObject),
        CursorState::interact_object()
    );
    assert!(!controller.target_action_active());
}

#[test]
fn journal_tracks_completion_strike_through_and_bookmark() {
    let mut journal = JournalPanelState::new(vec![
        JournalEntry::new("q1", "Drive Off Brigand", "First description"),
        JournalEntry::new("q2", "Find Ferryman", "Second description").completed(),
    ]);
    let view = journal_panel_view(&journal);
    assert_eq!(view.rows.len(), 2);
    assert!(!view.rows[0].completed);
    assert!(!view.rows[0].strike_through);
    assert!(view.rows[1].completed);
    assert!(view.rows[1].strike_through);
    assert!(view.detail.is_none());

    assert!(journal.open_entry("q1"));
    assert!(journal.is_detail_open());
    let view = journal_panel_view(&journal);
    let detail = view.detail.expect("detail");
    assert_eq!(detail.title, "Drive Off Brigand");
    assert!(detail.bookmark_visible);
    assert!(journal.update_body("q1", "Updated description"));
    assert!(journal.set_completed("q1", true));
    let view = journal_panel_view(&journal);
    let detail = view.detail.expect("detail");
    assert_eq!(detail.body, "Updated description");
    assert!(detail.strike_through);

    assert!(journal.bookmark_back());
    assert!(!journal.is_detail_open());
    assert!(!journal.bookmark_back());
    journal.move_selection(1);
    assert_eq!(journal.selected_index(), 1);
    assert!(!journal.select_index(9));
    journal.add_or_update(JournalEntry::new("q2", "Find Ferryman", "New body"));
    assert_eq!(journal.entries().len(), 2);
    assert_eq!(journal.entries()[1].body, "New body");
}

#[test]
fn panel_shortcuts_and_run_state_follow_manual_contexts() {
    let back = [InputAction::PanelBack];
    assert_eq!(
        screen_shortcut_for_actions(&back, true, false),
        Some(ScreenShortcut::BackToGame)
    );
    assert_eq!(
        screen_shortcut_for_actions(&[InputAction::OpenOptions], true, false),
        Some(ScreenShortcut::BackToGame)
    );
    assert_eq!(screen_shortcut_for_actions(&back, false, false), None);
    assert_eq!(
        screen_shortcut_for_actions(
            &[InputAction::PanelBack, InputAction::SkipSpeech],
            false,
            false
        ),
        Some(ScreenShortcut::SkipSpeech)
    );
    assert_eq!(
        screen_shortcut_for_actions(&[InputAction::SkipCutscene], false, true),
        Some(ScreenShortcut::SkipCutscene)
    );
    assert_eq!(
        screen_shortcut_for_actions(&[InputAction::SkipCutscene], false, false),
        None
    );

    // Manual default keys resolve shared bindings contextually.
    let map = BindingMap::original();
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::F5), false, false),
        Some(ScreenShortcut::OpenPanel(PanelScreen::Save))
    );
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::F6), false, false),
        Some(ScreenShortcut::OpenPanel(PanelScreen::Load))
    );
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::Escape), false, false),
        Some(ScreenShortcut::OpenPanel(PanelScreen::Options))
    );
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::Space), true, false),
        Some(ScreenShortcut::BackToGame)
    );
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::Space), false, false),
        Some(ScreenShortcut::SkipSpeech)
    );
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::Period), false, true),
        Some(ScreenShortcut::SkipCutscene)
    );
    assert_eq!(
        screen_shortcut_for_actions(&map.actions_for_key(KeyCode::Period), false, false),
        None
    );

    let panels = [
        (InputAction::ToggleInventory, PanelScreen::Inventory),
        (InputAction::ToggleCharacter, PanelScreen::Character),
        (InputAction::ToggleCombo, PanelScreen::Combo),
        (InputAction::ToggleJournal, PanelScreen::Journal),
        (InputAction::OpenSaveScreen, PanelScreen::Save),
        (InputAction::OpenLoadScreen, PanelScreen::Load),
        (InputAction::OpenOptions, PanelScreen::Options),
    ];
    for (action, panel) in panels {
        assert_eq!(
            screen_shortcut_for_actions(&[action], false, false),
            Some(ScreenShortcut::OpenPanel(panel))
        );
    }

    let mut run = RunState::default();
    assert!(!run.always_run_active());
    assert!(!run.should_run(false));
    assert!(run.should_run(true));
    run.options_always_run = true;
    assert!(run.should_run(false));
    run.options_always_run = false;
    assert!(run.toggle_caps_lock());
    assert!(run.always_run_active());
    assert!(run.should_run(false));
    assert!(!run.toggle_caps_lock());
}
