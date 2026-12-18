#[path = "world_common.rs"]
mod common;

use std::fs;

use common::Fixture;
use opensoulbringer::app::common::{
    AppContext, dialogue_render_options_from_qol, write_options_from_save,
};
use opensoulbringer::app::input::{
    BindingMap, InputAction, MouseSettings, PointerCaptureState, parse_key_name,
};
use opensoulbringer::app::inventory_view::{
    InventoryFilter, InventorySortKey, InventoryViewOptions, build_inventory_view,
    build_item_tooltip, equipped_comparison_target, item_tooltip_for_character,
    sort_inventory_entries,
};
use opensoulbringer::config::{CliOverrides, Config, InventorySort, QolSection, SubtitleContrast};
use opensoulbringer::dialogue::{DIALOGUE_HISTORY_CAPACITY, Dialogue};
use opensoulbringer::inventory::{
    EQUIP_SLOT_BODY, InventorySnapshot, ItemDatabase, ItemId, ItemInstance, ItemPoolSnapshot,
    ItemSnapshot,
};
use opensoulbringer::save::backup_file_path;
use opensoulbringer::session::{
    CharacterInventorySnapshot, EquipmentSnapshot, GameSession, SessionConfig,
};
use opensoulbringer::text::{
    DialogueRenderOptions, choice_row_label, dialogue_log_lines, dialogue_text_contrast_plan,
};
use winit::keyboard::KeyCode;

fn resolve_ctx(fixture: &Fixture, config_text: &str) -> AppContext {
    fixture.write_text("qol_config.toml", config_text);
    AppContext::from_cli(CliOverrides {
        config: Some(fixture.path("qol_config.toml")),
        data_root: Some(fixture.root.clone()),
        ..CliOverrides::default()
    })
    .expect("resolve app context")
}

fn session_without_scripts(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session")
}

fn obj_line(
    bucket: u8,
    id: &str,
    name_key: &str,
    durability: i32,
    weight: i32,
    value: i32,
    body_slot: u8,
    armor_rating: i32,
) -> String {
    let mut t: Vec<String> = Vec::with_capacity(130);
    t.push("START".to_owned());
    t.push(bucket.to_string());
    t.push(name_key.to_owned());
    t.push("ude999".to_owned());
    t.push("0".to_owned());
    t.push("0".to_owned());
    t.push("0".to_owned());
    t.push(id.to_owned());
    t.push(format!("icon_{id}"));
    t.push(format!("model_{id}"));
    t.push("dei001".to_owned());
    t.push("ude999".to_owned());
    for _ in 12..=17 {
        t.push("0".to_owned());
    }
    t.push(durability.to_string());
    for _ in 19..=25 {
        t.push("0".to_owned());
    }
    t.push(weight.to_string());
    t.push(value.to_string());
    t.push("1".to_owned()); // max_stack
    t.push("0".to_owned()); // container flag
    t.push("0".to_owned()); // container max weight
    t.push("0".to_owned()); // capacity
    t.push(body_slot.to_string());
    t.push("0".to_owned()); // armor subtype
    t.push("0".to_owned()); // ammo class
    t.push("0".to_owned()); // unknown t35
    t.push(armor_rating.to_string());
    t.push("0.0".to_owned());
    t.push("0.0".to_owned());
    t.push("0.0".to_owned());
    t.push("0".to_owned()); // charges
    for _ in 0..80 {
        t.push("0".to_owned());
    }
    t.push("0".to_owned()); // unknown t121
    t.push("0".to_owned()); // unknown t122
    t.push(";".to_owned());
    t.push(";".to_owned());
    t.push(";".to_owned());
    t.push("0".to_owned());
    t.push("0.0".to_owned());
    t.push("0.0".to_owned());
    t.push("END".to_owned());
    assert_eq!(t.len(), 130);
    t.join(" ")
}

fn synthetic_inventory() -> (ItemDatabase, ItemPoolSnapshot, InventorySnapshot) {
    let text = [
        obj_line(1, "apple", "na_apple", 10, 1, 5, 0, 0),
        obj_line(5, "sword", "na_sword", 50, 5, 100, 0, 0),
        obj_line(6, "plate", "na_plate", 100, 10, 200, 8, 8),
    ]
    .join("\n");
    let db = ItemDatabase::parse_obj_str(&text).expect("synthetic item db");
    let mut pool_slots = Vec::new();
    let mut container_slots: Vec<Option<ItemSnapshot>> = vec![None; 5];
    for (index, id) in ["sword", "apple", "plate"].iter().enumerate() {
        let def = db.find(id).expect("def");
        let mut instance = ItemInstance::from_def(def, "err", 100);
        if *id == "apple" {
            instance.stack_count = 3;
        }
        let snapshot = instance
            .snapshot(Some(index as u32), &db)
            .expect("item snapshot");
        pool_slots.push(Some(snapshot.clone()));
        let slot = match *id {
            "sword" => 3,
            "apple" => 1,
            "plate" => 2,
            _ => 0,
        };
        container_slots[slot] = Some(snapshot);
    }
    // Equipped views use separate pool entries (an equipped item is not also in
    // the backpack in normal play).
    let sword_def = db.find("sword").expect("sword def");
    let equipped_sword = ItemInstance::from_def(sword_def, "err", 40)
        .snapshot(Some(3), &db)
        .expect("equipped sword snapshot");
    pool_slots.push(Some(equipped_sword));
    let plate_def = db.find("plate").expect("plate def");
    let equipped_plate = ItemInstance::from_def(plate_def, "err", 100)
        .snapshot(Some(4), &db)
        .expect("equipped plate snapshot");
    pool_slots.push(Some(equipped_plate));
    let pool = ItemPoolSnapshot { slots: pool_slots };
    let inventory = InventorySnapshot {
        capacity: 5,
        slots: container_slots,
    };
    (db, pool, inventory)
}

#[test]
fn dialogue_history_records_lines_bounded_and_never_changes_snapshot() {
    let fresh = Dialogue::new();
    let mut dialogue = Dialogue::new();
    dialogue.say("abc123", None).expect("say");
    assert_eq!(dialogue.history_len(), 1);
    assert_eq!(dialogue.history()[0].line_id, "abc123");
    assert_eq!(dialogue.history()[0].text, "abc123");
    dialogue.skip_speech();
    // History is presentation-only and not part of DialogueView snapshots.
    assert_eq!(dialogue.view(), fresh.view());
    assert!(!dialogue.history().is_empty());

    for index in 0..(DIALOGUE_HISTORY_CAPACITY + 5) {
        let line_id = format!("id{index:04}");
        dialogue.quick_say(&line_id, None).expect("quick say");
    }
    assert_eq!(dialogue.history_len(), DIALOGUE_HISTORY_CAPACITY);
    assert_eq!(dialogue.history()[0].line_id, "id0005");
    assert_eq!(
        dialogue
            .history()
            .last()
            .map(|entry| entry.line_id.as_str()),
        Some("id0068")
    );
    let snapshot = dialogue.history_snapshot();
    assert_eq!(snapshot.len(), DIALOGUE_HISTORY_CAPACITY);
    dialogue.clear_history();
    assert!(dialogue.history().is_empty());

    // Session accessor exposes the same in-memory history.
    let fixture = Fixture::new();
    let mut session = session_without_scripts(&fixture, 3);
    assert!(session.dialogue_history().is_empty());
    session
        .dialogue_mut()
        .quick_say("abc123", None)
        .expect("quick say on session");
    assert_eq!(session.dialogue_history().len(), 1);
    session.clear_dialogue_history();
    assert!(session.dialogue_history().is_empty());
}

#[test]
fn numbered_choices_and_contrast_helpers_keep_original_defaults() {
    assert_eq!(choice_row_label(0, "Yes", true), "1. Yes");
    assert_eq!(choice_row_label(0, "Yes", false), "Yes");
    assert_eq!(choice_row_label(9, "Leave", true), "10. Leave");

    let options = DialogueRenderOptions::default();
    assert!(options.is_default());
    let qol = QolSection::default();
    assert!(dialogue_render_options_from_qol(&qol).is_default());

    let rect = opensoulbringer::renderer::Rect::new(353.0, 65.8, 114.2, 50.6);
    let original = dialogue_text_contrast_plan(SubtitleContrast::Original, rect);
    assert!(original.outline_offsets.is_empty());
    assert!(original.backing.is_none());
    assert!(original.backing_color.is_none());

    let outline = dialogue_text_contrast_plan(SubtitleContrast::Outline, rect);
    assert_eq!(outline.outline_offsets.len(), 8);
    assert!(outline.backing.is_none());

    let backing = dialogue_text_contrast_plan(SubtitleContrast::Backing, rect);
    assert!(backing.outline_offsets.is_empty());
    let backing_rect = backing.backing.expect("backing rect");
    assert!(backing_rect.width > rect.width);
    assert!(backing_rect.height > rect.height);
    assert!(backing.backing_color.is_some());

    let mut qol = QolSection::default();
    qol.subtitle_contrast = SubtitleContrast::Outline;
    assert_eq!(
        dialogue_render_options_from_qol(&qol).contrast,
        SubtitleContrast::Outline
    );

    let entries = vec![
        opensoulbringer::dialogue::DialogueHistoryEntry {
            line_id: "id0001".to_owned(),
            speaker: Some("Ash".to_owned()),
            text: "Hello".to_owned(),
        },
        opensoulbringer::dialogue::DialogueHistoryEntry {
            line_id: "id0002".to_owned(),
            speaker: None,
            text: "Second line".to_owned(),
        },
    ];
    assert_eq!(
        dialogue_log_lines(&entries, 2),
        vec!["Ash: Hello".to_owned(), "Second line".to_owned()]
    );
    assert_eq!(
        dialogue_log_lines(&entries, 1),
        vec!["Second line".to_owned()]
    );
}

#[test]
fn binding_map_loads_qol_bindings_and_defaults_match_original_controls() {
    let original = BindingMap::original();
    assert!(original.is_bound(InputAction::MoveUp, KeyCode::ArrowUp));
    assert!(original.is_bound(InputAction::MoveUp, KeyCode::KeyW));
    assert!(original.is_bound(InputAction::Confirm, KeyCode::Enter));
    assert!(original.is_bound(InputAction::Back, KeyCode::Escape));
    assert!(original.is_bound(InputAction::Quickload, KeyCode::F9));
    for (row, digit) in [
        (0u8, KeyCode::Digit1),
        (4, KeyCode::Digit5),
        (8, KeyCode::Digit9),
    ] {
        let actions = original.actions_for_key(digit);
        assert!(
            actions.contains(&InputAction::ChoiceRow(row)),
            "digit maps to choice row {row}"
        );
    }
    assert!(original.is_bound(InputAction::ChoiceRow(0), KeyCode::Numpad1));
    assert_eq!(parse_key_name("Space"), Some(KeyCode::Space));
    assert_eq!(parse_key_name("NumpadEnter"), Some(KeyCode::NumpadEnter));
    assert_eq!(parse_key_name("nonsense"), None);

    // A [qol.bindings] table is preserved in the flattened extra map and is
    // only consumed when qol.key_rebinding is true.
    let loaded = Config::parse_toml(
        r#"schema_version = 1

[qol]
key_rebinding = true

[qol.bindings]
confirm = "Space"
move_up = ["ArrowUp", "I"]
choice_1 = "Numpad1"
"#,
    )
    .expect("config with qol.bindings");
    let effective = loaded
        .config
        .effective_for_profile("default")
        .expect("effective");
    let (map, warnings) = BindingMap::from_qol(&effective.qol);
    assert!(warnings.is_empty(), "warnings: {warnings:?}");
    assert_eq!(map.keys_for(InputAction::Confirm), &[KeyCode::Space]);
    assert_eq!(
        map.keys_for(InputAction::MoveUp),
        &[KeyCode::ArrowUp, KeyCode::KeyI]
    );
    assert_eq!(map.keys_for(InputAction::ChoiceRow(0)), &[KeyCode::Numpad1]);

    let mut disabled = effective.qol.clone();
    disabled.key_rebinding = false;
    let (defaults, warnings) = BindingMap::from_qol(&disabled);
    assert!(warnings.is_empty());
    assert_eq!(
        defaults.keys_for(InputAction::Confirm),
        &[KeyCode::Enter, KeyCode::NumpadEnter]
    );
}

#[test]
fn mouse_and_pointer_capture_helpers_honor_qol_math() {
    let mut qol = QolSection::default();
    let defaults = MouseSettings::from_qol(&qol);
    assert!(defaults.is_default());
    assert_eq!(defaults.apply_delta((12.0, -6.0)), (12.0, -6.0));

    qol.invert_x = true;
    let invert_x = MouseSettings::from_qol(&qol);
    assert!(!invert_x.is_default());
    assert_eq!(invert_x.apply_delta((12.0, -6.0)), (-12.0, -6.0));

    qol.invert_x = false;
    qol.invert_y = true;
    let invert_y = MouseSettings::from_qol(&qol);
    assert_eq!(invert_y.apply_delta((12.0, -6.0)), (12.0, 6.0));

    qol.invert_x = true;
    qol.invert_y = true;
    let both = MouseSettings::from_qol(&qol);
    assert_eq!(both.apply_delta((12.0, -6.0)), (-12.0, 6.0));

    qol.mouse_sensitivity = 2.0;
    qol.invert_x = true;
    qol.invert_y = false;
    let scaled_x = MouseSettings::from_qol(&qol);
    assert_eq!(scaled_x.apply_delta((12.0, -6.0)), (-24.0, -12.0));

    qol.invert_x = false;
    qol.invert_y = true;
    let scaled_y = MouseSettings::from_qol(&qol);
    assert_eq!(scaled_y.apply_delta((12.0, -6.0)), (24.0, 12.0));

    qol.invert_x = true;
    qol.invert_y = true;
    let scaled_both = MouseSettings::from_qol(&qol);
    assert_eq!(scaled_both.apply_delta((12.0, -6.0)), (-24.0, 12.0));

    let mut capture = PointerCaptureState::new(qol.pointer_capture);
    assert!(!capture.enabled());
    assert!(!capture.update(true, true, true, false));
    let mut capture = PointerCaptureState::new(true);
    assert!(capture.update(true, true, true, false));
    assert!(!capture.update(false, true, true, false));
    assert!(!capture.update(true, true, true, true));
    assert!(!capture.update(true, true, true, true)); // paused resets
    assert!(!capture.active());
    assert!(capture.update(true, true, true, false));
    assert!(capture.release());
    assert!(!capture.active());
}

#[test]
fn inventory_view_sort_filter_and_tooltip_helpers_are_read_only() {
    let (db, pool, inventory) = synthetic_inventory();
    let source_before = inventory.clone();

    // Default view equals original slot order of occupied slots.
    let default_options = InventoryViewOptions::default();
    let default_view = build_inventory_view(&inventory, &db, &default_options);
    let default_slots: Vec<usize> = default_view.entries.iter().map(|e| e.slot_index).collect();
    assert_eq!(default_slots, vec![1, 2, 3]);
    assert_eq!(inventory, source_before);

    // Name sorting changes view order only; authoritative snapshot is intact.
    let by_name = InventoryViewOptions {
        sort: InventorySortKey::from_config(InventorySort::Name),
        ..default_options.clone()
    };
    let name_view = build_inventory_view(&inventory, &db, &by_name);
    let names: Vec<&str> = name_view
        .entries
        .iter()
        .map(|entry| entry.display_name.as_str())
        .collect();
    assert_eq!(names, vec!["na_apple", "na_plate", "na_sword"]);
    assert_eq!(inventory, source_before);

    // Category sorting groups general, weapon, armor.
    let by_category = InventoryViewOptions {
        sort: InventorySortKey::from_config(InventorySort::Category),
        ..default_options.clone()
    };
    let category_view = build_inventory_view(&inventory, &db, &by_category);
    let ids: Vec<&str> = category_view
        .entries
        .iter()
        .map(|entry| entry.item.object_id.as_str())
        .collect();
    assert_eq!(ids, vec!["apple", "sword", "plate"]);

    // Stack/count and value sort keys are available on the same view.
    let mut count_sorted = default_view.entries.clone();
    sort_inventory_entries(&mut count_sorted, InventorySortKey::StackCount);
    assert_eq!(count_sorted[0].item.object_id, "apple");
    let mut value_sorted = default_view.entries.clone();
    sort_inventory_entries(&mut value_sorted, InventorySortKey::Value);
    assert_eq!(value_sorted[0].item.object_id, "plate");

    // Filtering by category/query is view-only.
    let filtered_options = InventoryViewOptions {
        sort: InventorySortKey::Original,
        filter: InventoryFilter {
            enabled: true,
            query: None,
            category: Some(opensoulbringer::inventory::ItemCategory::Weapon),
        },
    };
    let filtered = build_inventory_view(&inventory, &db, &filtered_options);
    assert_eq!(filtered.entries.len(), 1);
    assert_eq!(filtered.entries[0].item.object_id, "sword");
    let query_filter = InventoryViewOptions {
        sort: InventorySortKey::Original,
        filter: InventoryFilter {
            enabled: true,
            query: Some("PLA".to_owned()),
            category: None,
        },
    };
    let query_view = build_inventory_view(&inventory, &db, &query_filter);
    assert_eq!(query_view.entries.len(), 1);
    assert_eq!(query_view.entries[0].item.object_id, "plate");
    assert_eq!(inventory, source_before);

    // Disabled filter ignores query/category and keeps original order.
    let disabled_filter = InventoryViewOptions {
        sort: InventorySortKey::Original,
        filter: InventoryFilter {
            enabled: false,
            query: Some("zzz".to_owned()),
            category: Some(opensoulbringer::inventory::ItemCategory::Weapon),
        },
    };
    assert_eq!(
        build_inventory_view(&inventory, &db, &disabled_filter)
            .entries
            .len(),
        3
    );

    // Tooltip data uses verified fields only and compares against equipped.
    let sword = inventory.slots[3].as_ref().expect("sword slot");
    let plate = inventory.slots[2].as_ref().expect("plate slot");
    let mut equipment_slots = [None; opensoulbringer::inventory::EQUIP_SLOT_COUNT];
    equipment_slots[EQUIP_SLOT_BODY] = Some(ItemId(4));
    let character = CharacterInventorySnapshot {
        name: "P".to_owned(),
        gold: 0,
        backpack: inventory.clone(),
        equipment: EquipmentSnapshot {
            held: Some(ItemId(3)),
            equipped_mirror: None,
            left_hand: None,
            slots: equipment_slots,
        },
    };
    let tooltip = item_tooltip_for_character(sword, &character, &pool, &db);
    assert_eq!(tooltip.object_id, "sword");
    assert_eq!(tooltip.value, Some(100));
    let comparison = tooltip.comparison.expect("equipped comparison");
    assert_eq!(comparison.equipped.object_id, "sword");
    assert_eq!(comparison.durability_delta, 50 - 20);

    // Building a tooltip without a matching equipped item still works.
    let no_equipped = build_item_tooltip(plate, &db, None);
    assert_eq!(no_equipped.object_id, "plate");
    assert_eq!(no_equipped.armor_rating, Some(8));
    assert!(no_equipped.comparison.is_none());
    let lines = no_equipped.lines();
    assert!(lines.iter().any(|line| line.contains("armor rating: 8")));
    assert!(
        equipped_comparison_target(plate, &character, &pool, &db).is_some(),
        "plate compares with the equipped armor body slot"
    );

    // Tooltip comparison math uses only verified fields.
    let weaker = build_item_tooltip(
        &inventory.slots[1].as_ref().unwrap().clone(),
        &db,
        Some(plate),
    );
    let comparison = weaker.comparison.expect("comparison");
    assert_eq!(comparison.weight_delta, Some(1 - 10));
    assert_eq!(comparison.value_delta, Some(5 - 200));
    assert_eq!(comparison.durability_delta, 10 - 100);
    assert_eq!(comparison.armor_rating_delta, Some(0 - 8));
}

#[test]
fn inventory_view_helpers_do_not_change_session_snapshot() {
    let fixture = Fixture::new();
    let ctx = resolve_ctx(&fixture, "schema_version = 1\n");
    let mut session = ctx.create_session(7).expect("session");
    session.load_map("demo").expect("load demo");
    session.set_flag("gg_view", 9);
    let before = session.game_snapshot();
    let persistent_before = before.persistent_snapshot();

    let mut sorted_options = InventoryViewOptions::from_qol(&QolSection::default());
    sorted_options.sort = InventorySortKey::Name;
    sorted_options.filter.enabled = true;
    for character in &before.inventory.characters {
        let _ = build_inventory_view(&character.backpack, session.item_db(), &sorted_options);
    }

    let after = session.game_snapshot();
    assert_eq!(after.inventory, before.inventory);
    assert_eq!(after.persistent_snapshot(), persistent_before);
}

#[test]
fn save_options_map_from_config_and_quicksave_round_trip_with_failures() {
    let fixture = Fixture::new();
    let defaults = write_options_from_save(&opensoulbringer::config::SaveSection::default());
    assert!(defaults.atomic);
    assert!(defaults.backups);

    // With the default toggle (`false`) the app quicksave path refuses clearly.
    let disabled_fixture = Fixture::new();
    let disabled_ctx = resolve_ctx(&disabled_fixture, "schema_version = 1\n");
    assert!(!disabled_ctx.quicksave_enabled());
    let mut disabled_session = session_without_scripts(&disabled_fixture, 2);
    let error = disabled_ctx
        .save_quick_session(&mut disabled_session)
        .expect_err("quicksave disabled by default");
    assert!(error.message.contains("quicksave is disabled"));
    let error = disabled_ctx
        .load_quick_session(&mut disabled_session)
        .expect_err("quickload disabled by default");
    assert!(error.message.contains("quickload is disabled"));

    let ctx = resolve_ctx(
        &fixture,
        r#"schema_version = 1

[save]
quicksave = true
atomic = true
backups = true
"#,
    );
    assert!(ctx.quicksave_enabled());
    let mut session = session_without_scripts(&fixture, 21);
    session.load_map("demo").expect("load demo");
    session.set_flag("gg_quick", 42);
    session.advance_ticks(3);
    let before = session.game_snapshot().persistent_snapshot();
    let quick_dir = ctx.save_quick_session(&mut session).expect("quicksave");
    assert!(quick_dir.ends_with("save-quick"));
    assert!(quick_dir.join("s_main.sav").is_file());
    assert!(quick_dir.join("s_script.sav").is_file());
    assert!(quick_dir.join("s_ai.sav").is_file());
    assert!(quick_dir.join("quicksave.json").is_file());

    let mut reloaded = session_without_scripts(&fixture, 99);
    let description = ctx.load_quick_session(&mut reloaded).expect("quickload");
    assert!(
        description.contains("save-quick"),
        "description: {description}"
    );
    assert_eq!(reloaded.flag("gg_quick"), Some(42));
    assert_eq!(reloaded.game_snapshot().persistent_snapshot(), before);

    // Overwrite creates rolling backups when backups are enabled.
    ctx.save_quick_session(&mut session)
        .expect("second quicksave");
    assert!(backup_file_path(&quick_dir.join("s_main.sav"), 1).is_file());

    // Corrupt metadata is rejected without mutating the live session.
    fs::write(quick_dir.join("quicksave.json"), b"{not json").unwrap();
    let before_failed = reloaded.game_snapshot().persistent_snapshot();
    let error = ctx
        .load_quick_session(&mut reloaded)
        .expect_err("corrupt quicksave metadata");
    assert!(
        error.message.contains("quicksave"),
        "message: {}",
        error.message
    );
    assert_eq!(
        reloaded.game_snapshot().persistent_snapshot(),
        before_failed
    );

    // Missing component reports the missing file without mutating state.
    fs::remove_file(quick_dir.join("s_script.sav")).unwrap();
    let error = ctx
        .load_quick_session(&mut reloaded)
        .expect_err("missing quicksave component");
    assert!(
        error.message.contains("s_script.sav"),
        "message: {}",
        error.message
    );
    assert_eq!(
        reloaded.game_snapshot().persistent_snapshot(),
        before_failed
    );

    // Empty quicksave slot on a fresh fixture reports a clear error.
    let empty_fixture = Fixture::new();
    let empty_ctx = resolve_ctx(
        &empty_fixture,
        "schema_version = 1\n\n[save]\nquicksave = true\n",
    );
    let mut empty = session_without_scripts(&empty_fixture, 1);
    let snapshot_before = empty.game_snapshot().persistent_snapshot();
    let error = empty_ctx
        .load_quick_session(&mut empty)
        .expect_err("empty quicksave slot");
    assert!(
        error.message.contains("empty or missing save slot"),
        "message: {}",
        error.message
    );
    assert_eq!(empty.game_snapshot().persistent_snapshot(), snapshot_before);

    // Save-dir override writes quicksave under `<dir>/save/save-quick` with
    // sidecar metadata and honors inline metadata validation on load.
    let override_fixture = Fixture::new();
    let save_dir = override_fixture.path("alt-saves");
    let escaped = save_dir.to_string_lossy().replace('\\', "\\\\");
    let override_ctx = resolve_ctx(
        &override_fixture,
        &format!(
            "schema_version = 1\n\n[save]\ndir = \"{escaped}\"\nquicksave = true\natomic = false\nbackups = false\n"
        ),
    );
    let options = override_ctx.write_options();
    assert!(!options.atomic);
    assert!(!options.backups);
    let mut override_session = session_without_scripts(&override_fixture, 4);
    override_session.load_map("demo").expect("load demo");
    override_session.set_flag("gg_alt_quick", 13);
    let before_alt = override_session.game_snapshot().persistent_snapshot();
    let alt_dir = override_ctx
        .save_quick_session(&mut override_session)
        .expect("quicksave under save-dir override");
    assert!(alt_dir.starts_with(&save_dir));
    assert!(alt_dir.ends_with("save-quick"));
    assert!(alt_dir.join("quicksave.json").is_file());
    // Without backups, a second save must not create a backup directory.
    override_ctx
        .save_quick_session(&mut override_session)
        .expect("second quicksave under override");
    assert!(!alt_dir.join("backup").exists());
    let mut alt_reload = session_without_scripts(&override_fixture, 8);
    override_ctx
        .load_quick_session(&mut alt_reload)
        .expect("load quicksave under save-dir override");
    assert_eq!(alt_reload.flag("gg_alt_quick"), Some(13));
    assert_eq!(alt_reload.game_snapshot().persistent_snapshot(), before_alt);
}
