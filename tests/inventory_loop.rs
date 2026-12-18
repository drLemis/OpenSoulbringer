#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::inventory_view::InventoryViewOptions;
use opensoulbringer::app::screens::{
    InventoryActionOutcome, InventoryScreenAction, InventoryState, Screen, ScreenInput,
    ScreenStack, drop_selected_inventory_item, equip_selected_inventory_item,
    examine_selected_inventory_item, inventory_entry_count, inventory_view_from_session,
    refresh_inventory_state, screen_input_for_actions, unequip_selected_inventory_item,
    use_selected_inventory_item,
};
use opensoulbringer::config::QolSection;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::{
    EQUIP_SLOT_BODY, EQUIP_SLOT_HEAD, EQUIP_SLOT_HELD, EQUIP_SLOT_RING_1, EQUIP_SLOT_RING_2,
    ItemCategory,
};
use opensoulbringer::session::{GameSession, PlayerAttackOutcome, SessionConfig};
use opensoulbringer::text::{INVENTORY_ACTION_BUTTON_COUNT, inventory_action_button_rect};
use winit::keyboard::KeyCode;

fn obj_line(
    bucket: u8,
    id: &str,
    class: u16,
    durability: i32,
    weight: i32,
    value: i32,
    max_stack: u8,
    body_slot: u8,
    armor_rating: i32,
    armor_coeff: [f32; 3],
    unknown_t128: f32,
) -> String {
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
    tokens[18] = durability.to_string();
    tokens[26] = weight.to_string();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[31] = "25".to_owned();
    tokens[32] = body_slot.to_string();
    tokens[36] = armor_rating.to_string();
    tokens[37] = format!("{:.4}", armor_coeff[0]);
    tokens[38] = format!("{:.4}", armor_coeff[1]);
    tokens[39] = format!("{:.4}", armor_coeff[2]);
    tokens[121] = "0".to_owned();
    tokens[122] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = format!("{unknown_t128:.4}");
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn inventory_fixture() -> Fixture {
    let fixture = Fixture::new();
    let obj = [
        obj_line(1, "apple", 2, 100, 1, 3, 10, 0, 0, [0.0; 3], 1.0),
        obj_line(5, "sword", 3, 3200, 28, 200, 1, 0, 0, [0.0; 3], 1.0),
        obj_line(5, "knife", 3, 2800, 5, 4, 1, 0, 0, [0.0; 3], 0.17),
        obj_line(6, "helm", 0, 8000, 20, 200, 1, 6, 100, [1.0, 0.7, 0.3], 1.0),
        obj_line(
            6,
            "armor",
            0,
            8000,
            20,
            200,
            1,
            8,
            100,
            [1.0, 0.7, 0.3],
            1.0,
        ),
        obj_line(6, "cloak", 0, 8000, 20, 200, 1, 7, 40, [0.5, 1.0, 0.0], 1.0),
        obj_line(6, "ring_str", 0, 100, 1, 200, 1, 1, 0, [0.0; 3], 1.0),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &obj);
    fixture
}

fn session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn options() -> InventoryViewOptions {
    InventoryViewOptions::from_qol(&QolSection::default())
}

fn select_item(session: &GameSession, state: &mut InventoryState, object_id: &str) -> bool {
    let options = options();
    refresh_inventory_state(session, state, &options);
    let snapshot = session.game_snapshot();
    let Some(character) = snapshot
        .inventory
        .characters
        .iter()
        .find(|character| character.name.eq_ignore_ascii_case("P"))
        .or_else(|| snapshot.inventory.characters.first())
    else {
        return false;
    };
    let view_options = options;
    let view = opensoulbringer::app::inventory_view::build_inventory_view(
        &character.backpack,
        session.item_db(),
        &view_options,
    );
    let Some(index) = view
        .entries
        .iter()
        .position(|entry| entry.item.object_id == object_id)
    else {
        return false;
    };
    state.set_row_count(view.entries.len());
    state.select_index(index);
    true
}

fn award(session: &mut GameSession, object_id: &str, name: &str) {
    session
        .execute_action("AwardOb", &["P", object_id, name])
        .expect("award item");
}

fn spawn_target(session: &mut GameSession, name: &str, x: u16, y: u16, hp: i16, max_hp: i16) {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

#[test]
fn inventory_input_mapping_reaches_every_action_from_keys_and_mouse() {
    let bindings = BindingMap::original();
    let input_for = |key| screen_input_for_actions(&bindings.actions_for_key(key));
    assert_eq!(input_for(KeyCode::KeyE), Some(ScreenInput::Equip));
    assert_eq!(input_for(KeyCode::KeyF), Some(ScreenInput::Filter));
    assert_eq!(input_for(KeyCode::KeyU), Some(ScreenInput::Unequip));
    assert_eq!(input_for(KeyCode::KeyG), Some(ScreenInput::Drop));
    assert_eq!(input_for(KeyCode::KeyX), Some(ScreenInput::Examine));
    assert_eq!(input_for(KeyCode::Enter), Some(ScreenInput::Confirm));

    let mut stack = ScreenStack::new();
    stack.push(Screen::Inventory(InventoryState::new(None, 4)));
    assert_eq!(
        stack.inventory_action(ScreenInput::Confirm),
        Some(InventoryScreenAction::UseSelected)
    );
    assert_eq!(
        stack.inventory_action(ScreenInput::Equip),
        Some(InventoryScreenAction::EquipSelected)
    );
    assert_eq!(
        stack.inventory_action(ScreenInput::Unequip),
        Some(InventoryScreenAction::UnequipSelected)
    );
    assert_eq!(
        stack.inventory_action(ScreenInput::Drop),
        Some(InventoryScreenAction::DropSelected)
    );
    assert_eq!(
        stack.inventory_action(ScreenInput::Examine),
        Some(InventoryScreenAction::ExamineSelected)
    );
    assert_eq!(
        stack.inventory_action(ScreenInput::Filter),
        Some(InventoryScreenAction::CycleFilter)
    );
    let expected = [
        InventoryScreenAction::UseSelected,
        InventoryScreenAction::EquipSelected,
        InventoryScreenAction::UnequipSelected,
        InventoryScreenAction::DropSelected,
        InventoryScreenAction::ExamineSelected,
        InventoryScreenAction::CycleFilter,
    ];
    assert_eq!(expected.len(), INVENTORY_ACTION_BUTTON_COUNT);
    for (index, action) in expected.into_iter().enumerate() {
        let rect = inventory_action_button_rect(index);
        let x = rect.x + rect.width / 2.0;
        let y = rect.y + rect.height / 2.0;
        stack.pointer_move(x, y);
        let Some(Screen::Inventory(state)) = stack.top() else {
            panic!("inventory");
        };
        assert_eq!(state.hovered_button, Some(index));
        assert_eq!(stack.inventory_pointer_action(x, y), Some(action));
        assert_eq!(
            InventoryScreenAction::for_screen_input(match index {
                0 => ScreenInput::Confirm,
                1 => ScreenInput::Equip,
                2 => ScreenInput::Unequip,
                3 => ScreenInput::Drop,
                4 => ScreenInput::Examine,
                _ => ScreenInput::Filter,
            }),
            Some(action)
        );
    }
    assert_eq!(stack.inventory_pointer_action(0.0, 0.0), None);
    assert!(InputAction::all().contains(&InputAction::InventoryEquip));
    assert_eq!(
        InputAction::parse_name("inventory_examine"),
        Some(InputAction::InventoryExamine)
    );
}

#[test]
fn inventory_actions_use_equip_unequip_examine_drop_filter_and_reload() {
    let fixture = inventory_fixture();
    let mut session = session(&fixture, 17);
    for (id, name) in [
        ("apple", "Apple"),
        ("helm", "Helm"),
        ("armor", "Armor"),
        ("cloak", "Cloak"),
        ("sword", "Sword"),
        ("ring_str", "Ring"),
    ] {
        award(&mut session, id, name);
    }
    let options = options();
    let mut state = InventoryState::new(None, 0);
    refresh_inventory_state(&session, &mut state, &options);
    assert_eq!(state.row_count, 6);

    // Use: apple heals the player.
    let player = session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P");
    player.set_hp(40);
    assert!(select_item(&session, &mut state, "apple"));
    let outcome = use_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Used { .. }));
    assert!(outcome.status().contains("HP 40"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("player P")
            .hp,
        60
    );

    // Equip a helmet: head slot and visible defense increase.
    assert!(select_item(&session, &mut state, "helm"));
    let outcome = equip_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Equipped { .. }));
    assert!(outcome.status().contains("Equipped helm"));
    let inventory = session.character_inventory("P").expect("P inventory");
    assert!(inventory.equipment.slots[EQUIP_SLOT_HEAD].is_some());
    let view = inventory_view_from_session(&session, &state, &options, true);
    assert!(view.subtitle.contains("defense: 25"));
    assert!(view.subtitle.contains("gold:"));
    assert!(view.subtitle.contains("shown:"));
    assert!(
        view.equipped_lines
            .iter()
            .any(|line| line.contains("na_helm"))
    );
    assert!(
        view.detail_lines
            .iter()
            .any(|line| line.contains("icon: helm_icon"))
    );

    // Equip body armor and cloak: cloak covers all regions.
    assert!(select_item(&session, &mut state, "armor"));
    let outcome = equip_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Equipped { .. }));
    assert!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .equipment
            .slots[EQUIP_SLOT_BODY]
            .is_some()
    );
    assert!(select_item(&session, &mut state, "cloak"));
    let outcome = equip_selected_inventory_item(&mut session, &mut state, &options);
    assert!(outcome.changed());
    assert_eq!(
        session
            .equipment_bonuses("P")
            .expect("bonuses")
            .effective_defense,
        (100 + 40 + 100 + 40 + 40 + 40) / 4
    );

    // Equip a weapon into the held/drawn pointers and a ring into slot 9.
    assert!(select_item(&session, &mut state, "sword"));
    let outcome = equip_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Equipped { .. }));
    assert!(outcome.status().contains("in hand"));
    let inventory = session.character_inventory("P").expect("P inventory");
    assert_eq!(
        inventory.equipment.held,
        inventory.equipment.equipped_mirror
    );
    assert!(inventory.equipment.held.is_some());
    assert!(select_item(&session, &mut state, "ring_str"));
    let outcome = equip_selected_inventory_item(&mut session, &mut state, &options);
    assert!(outcome.changed());
    let inventory = session.character_inventory("P").expect("P inventory");
    assert!(
        inventory.equipment.slots[EQUIP_SLOT_RING_1].is_some()
            || inventory.equipment.slots[EQUIP_SLOT_RING_2].is_some()
    );
    let bonuses = session.equipment_bonuses("P").expect("bonuses");
    assert_eq!(bonuses.stats.strength, 5);
    assert_eq!(bonuses.weapon_damage_bonus, 10);
    assert_eq!(bonuses.damage_bonus(), 15);

    // Examine marks the item examined and reports feedback.
    assert!(select_item(&session, &mut state, "helm"));
    let outcome = examine_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Examined { .. }));
    assert!(outcome.status().contains("Examined helm"));
    let snapshot = session.game_snapshot();
    let helm = snapshot
        .inventory
        .item_pool
        .slots
        .iter()
        .flatten()
        .find(|item| item.object_id == "helm")
        .expect("helm snapshot");
    assert!(helm.examined);

    // Unequip removes the armor slot and changes the displayed defense.
    let outcome = unequip_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Unequipped { .. }));
    assert!(outcome.status().contains("Unequipped helm"));
    let inventory = session.character_inventory("P").expect("P inventory");
    assert!(inventory.equipment.slots[EQUIP_SLOT_HEAD].is_none());
    let view = inventory_view_from_session(&session, &state, &options, true);
    assert!(view.subtitle.contains("defense: 65"));

    // Filter key/action is reachable even with qol inventory_filter disabled.
    let before_filter = inventory_entry_count(&session, &state, &options);
    assert_eq!(state.cycle_filter(), Some(ItemCategory::General));
    refresh_inventory_state(&session, &mut state, &options);
    let filtered_count = inventory_entry_count(&session, &state, &options);
    assert!(filtered_count < before_filter);
    let view = inventory_view_from_session(&session, &state, &options, false);
    assert!(view.subtitle.contains("filter: general"));
    state.cycle_filter(); // weapon
    state.cycle_filter(); // armor
    state.cycle_filter(); // back to all
    refresh_inventory_state(&session, &mut state, &options);
    assert_eq!(state.row_count, before_filter);

    // Drop removes the selected item from the backpack and clears equipment refs.
    assert!(select_item(&session, &mut state, "sword"));
    let sword_count_before = session.items().active_count();
    let outcome = drop_selected_inventory_item(&mut session, &mut state, &options);
    assert!(matches!(outcome, InventoryActionOutcome::Dropped { .. }));
    assert!(outcome.status().contains("Dropped sword"));
    let inventory = session.character_inventory("P").expect("P inventory");
    assert!(inventory.equipment.held.is_none());
    assert!(inventory.equipment.equipped_mirror.is_none());
    assert!(!inventory.backpack.slots().iter().flatten().any(|id| {
        session
            .items()
            .get_active(*id)
            .ok()
            .is_some_and(|instance| {
                session
                    .item_db()
                    .require(instance.def_ref)
                    .is_ok_and(|def| def.id == "sword")
            })
    }));
    assert_eq!(session.items().active_count(), sword_count_before);
    let dropped = session
        .items()
        .iter_active()
        .find(|(_, instance)| {
            session
                .item_db()
                .require(instance.def_ref)
                .is_ok_and(|def| def.id == "sword")
        })
        .map(|(_, instance)| instance.clone())
        .expect("dropped sword instance");
    assert_eq!(dropped.tag, "demo");

    // Save and reload preserves equipment, backpack contents, and examined flag.
    let save_dir = fixture.path("inventory_loop_save");
    let before_inventory = session
        .character_inventory("P")
        .expect("P inventory")
        .clone();
    session.save_to_path(&save_dir).expect("save");
    let mut reloaded = session_with_reload(&fixture, 99);
    reloaded.load_from_path(&save_dir).expect("load");
    let after_inventory = reloaded
        .character_inventory("P")
        .expect("reloaded P inventory");
    assert_eq!(after_inventory.equipment, before_inventory.equipment);
    assert_eq!(after_inventory.backpack, before_inventory.backpack);
    assert_eq!(after_inventory.gold, before_inventory.gold);
    let reloaded_snapshot = reloaded.game_snapshot();
    let reloaded_ids: Vec<String> = reloaded_snapshot
        .inventory
        .item_pool
        .slots
        .iter()
        .flatten()
        .map(|item| item.object_id.clone())
        .collect();
    assert!(
        reloaded_ids.iter().any(|id| id == "armor"),
        "ids after reload: {reloaded_ids:?} pool_error={:?} live_len={}",
        reloaded_snapshot.inventory.item_pool_error,
        reloaded.items().len()
    );
    let reloaded_helm = reloaded
        .game_snapshot()
        .inventory
        .item_pool
        .slots
        .iter()
        .flatten()
        .find(|item| item.object_id == "helm")
        .cloned()
        .expect("helm after reload");
    assert!(reloaded_helm.examined);
    let saved_sword = reloaded
        .game_snapshot()
        .inventory
        .item_pool
        .slots
        .iter()
        .flatten()
        .find(|item| item.object_id == "sword")
        .cloned()
        .expect("dropped sword persists in item pool");
    assert_eq!(saved_sword.tag, "demo");
    assert!(
        reloaded
            .equipment_bonuses("P")
            .expect("reloaded bonuses")
            .stats
            .strength
            == 5
    );
}

fn session_with_reload(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("reload session")
}

#[test]
fn equipped_armor_weapon_and_ring_change_live_combat_numbers() {
    let fixture = inventory_fixture();

    // Unarmed baseline attack damage.
    let mut baseline = session(&fixture, 31);
    spawn_target(&mut baseline, "TARGET", 220, 282, 100, 100);
    let base_damage = match baseline.player_attack_nearest() {
        PlayerAttackOutcome::Hit { damage, .. } => damage,
        other => panic!("expected baseline hit, got {other:?}"),
    };

    // Equipped sword adds +10 damage; ring_str adds +5.
    let mut armed = session(&fixture, 31);
    spawn_target(&mut armed, "TARGET", 220, 282, 100, 100);
    award(&mut armed, "sword", "Sword");
    let sword_id = armed
        .character_inventory("P")
        .expect("P inventory")
        .find_backpack_item(armed.items(), armed.item_db(), "sword")
        .expect("find sword")
        .expect("sword in backpack");
    assert_eq!(
        armed.equip_item("P", sword_id).expect("equip sword").slot,
        EQUIP_SLOT_HELD
    );
    let expected_sword_damage = base_damage + 10;
    let sword_damage = match armed.player_attack_nearest() {
        PlayerAttackOutcome::Hit { damage, .. } => damage,
        other => panic!("expected armed hit, got {other:?}"),
    };
    assert_eq!(sword_damage, expected_sword_damage);

    let mut ringed = session(&fixture, 31);
    spawn_target(&mut ringed, "TARGET", 220, 282, 100, 100);
    award(&mut ringed, "sword", "Sword");
    award(&mut ringed, "ring_str", "Ring");
    for id in ["sword", "ring_str"] {
        let item = ringed
            .character_inventory("P")
            .expect("P inventory")
            .find_backpack_item(ringed.items(), ringed.item_db(), id)
            .expect("find item")
            .expect("item in backpack");
        ringed.equip_item("P", item).expect("equip");
    }
    let ring_damage = match ringed.player_attack_nearest() {
        PlayerAttackOutcome::Hit { damage, .. } => damage,
        other => panic!("expected ringed hit, got {other:?}"),
    };
    assert_eq!(ring_damage, base_damage + 15);

    // Armor increases live defense and reduces damage taken from an attacker.
    let mut unarmored = session(&fixture, 77);
    spawn_target(&mut unarmored, "TARGET", 220, 282, 100, 100);
    let hp_before = unarmored
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    unarmored
        .execute_action("AttackDemo2", &["TARGET", "P"])
        .expect("target attack");
    for _ in 0..20 {
        unarmored.tick();
    }
    let hp_after = unarmored
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    let unarmored_loss = i32::from(hp_before - hp_after);
    assert!(unarmored_loss > 0, "target must hit the player");

    let mut armored = session(&fixture, 77);
    spawn_target(&mut armored, "TARGET", 220, 282, 100, 100);
    award(&mut armored, "helm", "Helm");
    award(&mut armored, "armor", "Armor");
    award(&mut armored, "cloak", "Cloak");
    for id in ["helm", "armor", "cloak"] {
        let item = armored
            .character_inventory("P")
            .expect("P inventory")
            .find_backpack_item(armored.items(), armored.item_db(), id)
            .expect("find armor")
            .expect("armor in backpack");
        armored.equip_item("P", item).expect("equip armor");
    }
    assert!(
        armored
            .equipment_bonuses("P")
            .expect("bonuses")
            .effective_defense
            > 0
    );
    let hp_before = armored
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    armored
        .execute_action("AttackDemo2", &["TARGET", "P"])
        .expect("target attack");
    for _ in 0..20 {
        armored.tick();
    }
    let hp_after = armored
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    let armored_loss = i32::from(hp_before - hp_after);
    assert!(
        armored_loss < unarmored_loss,
        "armor should reduce incoming damage: unarmored={unarmored_loss} armored={armored_loss}"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_equipped_armor_and_weapon_change_defense_and_damage() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let make_session = |seed: u64| {
        let mut session =
            GameSession::new(SessionConfig::new(&root).with_seed(seed)).expect("real session");
        session.load_map("eriv").expect("load eriv");
        let player = session
            .entities()
            .find_character_by_name("P")
            .expect("player P")
            .clone();
        let player_position = player.position;
        let spawn = CharacterSpawn {
            script_id: "TARGET".to_owned(),
            profile: "TARGET".to_owned(),
            position: WorldPosition::new(
                player_position.x.saturating_add(40),
                player_position.y,
                player_position.z,
            ),
            hp: 100,
            max_hp: 100,
            ..CharacterSpawn::default()
        };
        session
            .entities_mut()
            .spawn_character(spawn)
            .expect("spawn target");
        session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P")
            .facing = 0.0;
        session
    };

    let mut baseline = make_session(11);
    let baseline_damage = match baseline.player_attack_nearest() {
        PlayerAttackOutcome::Hit { damage, .. } => damage,
        other => panic!("expected baseline real hit, got {other:?}"),
    };

    let mut equipped = make_session(11);
    award(&mut equipped, "ar_plt_hd_merc", "Merc Helm");
    award(&mut equipped, "longsword", "Longsword");
    for id in ["ar_plt_hd_merc", "longsword"] {
        let item = equipped
            .character_inventory("P")
            .expect("P inventory")
            .find_backpack_item(equipped.items(), equipped.item_db(), id)
            .expect("find item")
            .expect("item in backpack");
        equipped.equip_item("P", item).expect("equip");
    }
    let bonuses = equipped.equipment_bonuses("P").expect("bonuses");
    assert!(bonuses.effective_defense > 0, "helm must add defense");
    assert!(bonuses.weapon_damage_bonus > 0, "longsword must add damage");
    let equipped_damage = match equipped.player_attack_nearest() {
        PlayerAttackOutcome::Hit { damage, .. } => damage,
        other => panic!("expected armed real hit, got {other:?}"),
    };
    assert!(
        equipped_damage > baseline_damage,
        "equipped longsword must increase damage: baseline={baseline_damage} equipped={equipped_damage}"
    );
}
