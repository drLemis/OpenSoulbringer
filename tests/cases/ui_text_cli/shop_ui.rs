//! Focused tests for issue #77 shop UI state, actions, and trade rendering.

use std::fs;
use std::path::PathBuf;

use crate::common::{Fixture, build_test_font, utf16le_bom};
use opensoulbringer::app::input::BindingMap;
use opensoulbringer::app::screens::{
    Screen, ScreenInput, ScreenOutcome, ScreenStack, ShopButtonAction, ShopMode, ShopPage,
    ShopScreenAction, ShopState, perform_shop_action, screen_input_for_actions,
    shop_action_button_specs, shop_screen_view_from_session, shop_state_from_session,
    sync_shop_state,
};
use opensoulbringer::inventory::{
    Equipment, ItemId, available_stock, list_identifiable, list_repairable, list_sellable,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig, ShopPanelState};
use opensoulbringer::text::{
    PAGE_FILE_BYTES, PALETTE_BYTES, TextUiAssets, draw_shop_screen, shop_action_button_rect,
    shop_grid_cell_rect,
};
use winit::keyboard::KeyCode;

fn obj_line(
    id: &str,
    bucket: u8,
    display_name: &str,
    durability: i32,
    value: i32,
    max_stack: u8,
    container: bool,
    auto_identified: bool,
) -> String {
    let mut tokens = vec!["0".to_owned(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = display_name.to_owned();
    tokens[3] = format!("unknown_{id}");
    tokens[5] = if auto_identified { "1" } else { "0" }.to_owned();
    tokens[7] = id.to_owned();
    tokens[8] = format!("icon_{id}");
    tokens[9] = format!("model_{id}");
    tokens[10] = format!("desc_{id}");
    tokens[11] = format!("undesc_{id}");
    tokens[18] = durability.to_string();
    tokens[26] = "1".to_owned();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[29] = if container { "1" } else { "0" }.to_owned();
    tokens[30] = if container { "100" } else { "1" }.to_owned();
    tokens[31] = if container { "1" } else { "0" }.to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn fixture_with_items() -> Fixture {
    let fixture = Fixture::new();
    let items = [
        obj_line("potion", 1, "Potion", 0, 10, 10, false, true),
        obj_line("sword", 5, "Sword", 100, 100, 1, false, true),
        obj_line("ring", 1, "Ring", 0, 200, 1, false, false),
        obj_line("sack", 1, "Sack", 0, 5, 1, true, true),
        obj_line("filler", 1, "Filler", 0, 1, 1, false, true),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &items);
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

fn stock(session: &mut GameSession, shop: &str, id: &str, count: &str) {
    session
        .execute_action("Stock", &[shop, id, count])
        .expect("stock shop item");
}

fn award(session: &mut GameSession, id: &str, name: &str) {
    session
        .execute_action("AwardOb", &["P", id, name])
        .expect("award item");
}

fn open_shop_state(
    session: &mut GameSession,
    shop: &str,
    factors: (i32, i32),
    keeper: &str,
    mode: &str,
) -> ShopState {
    let factor_a = factors.0.to_string();
    let factor_b = factors.1.to_string();
    session
        .execute_action("ShopPanel", &[shop, &factor_a, &factor_b, keeper, mode])
        .expect("ShopPanel");
    let panel = session
        .presentation()
        .shop_panel
        .clone()
        .expect("shop panel state");
    let mut state = shop_state_from_session(session, &panel);
    sync_shop_state(session, &mut state);
    state
}

fn player_gold(session: &GameSession) -> u32 {
    session.character_inventory("P").expect("P inventory").gold
}

fn backpack_count(session: &GameSession, id: &str) -> u32 {
    session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .count_item_recursive(session.items(), session.item_db(), id)
        .expect("count backpack item")
}

fn shop_stock(session: &GameSession, shop_id: &str, id: &str) -> u32 {
    let shop = session
        .shops()
        .iter()
        .find(|shop| shop.id.eq_ignore_ascii_case(shop_id))
        .expect("shop exists");
    available_stock(shop, session.items(), session.item_db(), id)
}

fn find_item(session: &GameSession, id: &str) -> ItemId {
    session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), id)
        .expect("find backpack item")
        .expect("item in backpack")
}

fn write_synthetic_ui_assets(fixture: &Fixture) -> PathBuf {
    let dir = fixture.path("ui_assets");
    fs::create_dir_all(&dir).expect("create ui asset dir");
    let mut palette = vec![0u8; PALETTE_BYTES];
    palette[0..3].copy_from_slice(&[10, 20, 30]);
    palette[3..6].copy_from_slice(&[255, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 255, 0]);
    palette[9..12].copy_from_slice(&[0, 0, 255]);
    fs::write(dir.join("RPG.PAL"), &palette).expect("write palette");
    let mut page = vec![0u8; PAGE_FILE_BYTES];
    page[0] = 0;
    page[1] = 1;
    page[2] = 2;
    page[3] = 3;
    for number in 78..=81 {
        fs::write(dir.join(format!("tpage{number}.bin")), &page).expect("write page");
    }
    let font = build_test_font();
    for name in [
        "magc.fnt", "hbut.fnt", "5pxy.fnt", "5pxx.fnt", "5pxb.fnt", "phil.fnt", "cred.fnt",
    ] {
        fs::write(dir.join(name), &font).expect("write font");
    }
    let lang_dir = dir.join("lang").join("english");
    fs::create_dir_all(&lang_dir).expect("create lang dir");
    let panel = concat!(
        "e_opt0ng \"New Game\"\r\n",
        "e_optlso \"Yes\"\r\n",
        "e_optlsn \"No\"\r\n",
        "e_pan197 \"Replace save game?\"\r\n",
        "e_pan198 \"Error loading game!\"\r\n",
        "e_pan199 \"Error saving game!\"\r\n",
    );
    fs::write(lang_dir.join("e_panel.uni"), utf16le_bom(panel)).expect("write panel");
    dir
}

fn render_frame(
    renderer: &mut Renderer,
    draw: impl FnOnce(&mut Renderer) -> Result<(), opensoulbringer::text::TextError>,
) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw(renderer).expect("draw frame");
    renderer.end_frame().expect("end frame")
}

#[test]
fn shop_buy_sell_repair_identify_flow_and_errors() {
    let fixture = fixture_with_items();
    let mut session = session(&fixture, 77);
    session.add_shop("HAMM_SHOP");
    stock(&mut session, "HAMM_SHOP", "potion", "3");
    stock(&mut session, "HAMM_SHOP", "sword", "2");
    stock(&mut session, "HAMM_SHOP", "ring", "2");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 500;

    // Open on Buy: deterministic view and one-row buy.
    let mut state = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "BUYSELL");
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.title, "Shop - HAMMER");
    assert_eq!(view.page_title, "Buy");
    assert_eq!(view.gold, 500);
    assert_eq!(view.rows.len(), 3);
    assert_eq!(view.rows[0].display_name, "Potion");
    assert_eq!(view.rows[0].suffix, "x3  10g");
    assert!(view.rows[0].selected);
    assert!(!view.rows[0].disabled);
    assert_eq!(
        view.action_buttons
            .iter()
            .map(|button| button.label.as_str())
            .collect::<Vec<_>>(),
        ["e_pan161", "e_pan162", "e_pan164"]
    );
    assert!(view.action_buttons[0].selected);
    assert!(!view.action_buttons[1].selected && !view.action_buttons[2].selected);

    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(player_gold(&session), 490);
    assert_eq!(shop_stock(&session, "HAMM_SHOP", "potion"), 2);
    assert_eq!(backpack_count(&session, "potion"), 1);
    assert_eq!(
        state.status.as_deref(),
        Some("Bought Potion for 10 gold (gold: 490)")
    );
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.gold, 490);
    assert_eq!(view.rows[0].suffix, "x2  10g");
    assert_eq!(
        view.status_line.as_deref(),
        Some("Bought Potion for 10 gold (gold: 490)")
    );

    // Switch to Sell and sell the backpack stack.
    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateButton(1)
    ));
    assert_eq!(state.page, ShopPage::Sell);
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.page_title, "Sell");
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].display_name, "Potion");
    assert_eq!(view.rows[0].suffix, "x1  10g");
    assert!(view.action_buttons[1].selected);
    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(player_gold(&session), 500);
    assert_eq!(shop_stock(&session, "HAMM_SHOP", "potion"), 3);
    assert_eq!(backpack_count(&session, "potion"), 0);
    assert_eq!(
        state.status.as_deref(),
        Some("Sold Potion for 10 gold (gold: 500)")
    );

    // Repair page excludes equipped items; unequipped damaged sword repairs.
    award(&mut session, "sword", "Sword");
    let sword_id = find_item(&session, "sword");
    session
        .items_mut()
        .get_mut(sword_id)
        .expect("sword item")
        .durability = 50;
    let mut repair = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "REPAIR");
    let view = shop_screen_view_from_session(&session, &repair);
    assert_eq!(view.page_title, "Repair");
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].display_name, "Sword");
    assert_eq!(view.rows[0].suffix, "50/100  25g");
    assert!(view.action_buttons[0].selected);
    assert_eq!(view.action_buttons[0].label, "e_pan165");

    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .equipment
        .make_held(Some(sword_id));
    sync_shop_state(&session, &mut repair);
    assert_eq!(repair.row_count, 0);
    assert!(
        shop_screen_view_from_session(&session, &repair)
            .rows
            .is_empty()
    );
    assert!(!perform_shop_action(
        &mut session,
        &mut repair,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(
        session
            .items()
            .get_active(sword_id)
            .expect("sword item")
            .durability,
        50
    );
    assert_eq!(player_gold(&session), 500);
    assert!(!perform_shop_action(
        &mut session,
        &mut repair,
        ShopScreenAction::ActivateButton(0)
    ));
    assert_eq!(repair.status.as_deref(), Some("Select an item"));

    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .equipment = Equipment::new();
    sync_shop_state(&session, &mut repair);
    assert_eq!(repair.row_count, 1);
    assert!(!perform_shop_action(
        &mut session,
        &mut repair,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(
        session
            .items()
            .get_active(sword_id)
            .expect("sword item")
            .durability,
        100
    );
    assert_eq!(player_gold(&session), 475);
    assert_eq!(
        repair.status.as_deref(),
        Some("Repaired Sword for 25 gold (gold: 475)")
    );
    assert_eq!(repair.row_count, 0);

    // Identify lists two same-type rings, excludes containers, and targets one.
    award(&mut session, "ring", "Ring");
    award(&mut session, "ring", "Ring");
    award(&mut session, "sack", "Sack");
    let mut identify = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "IDENTIFY");
    let view = shop_screen_view_from_session(&session, &identify);
    assert_eq!(view.page_title, "Identify");
    assert_eq!(view.rows.len(), 2);
    assert_eq!(view.rows[0].display_name, "Ring");
    assert_eq!(view.rows[0].suffix, "x1  10g");
    assert!(view.action_buttons[0].selected);
    assert_eq!(view.action_buttons[0].label, "e_pan163");
    let entries = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id == "HAMM_SHOP")
            .expect("shop");
        list_identifiable(
            character,
            shop,
            session.items(),
            session.item_db(),
            player_gold(&session),
        )
    };
    assert_eq!(entries.len(), 2);
    let ring_a = ItemId(entries[0].pool_index);
    let ring_b = ItemId(entries[1].pool_index);
    assert_ne!(ring_a, ring_b);
    assert!(
        !session
            .items()
            .get_active(ring_a)
            .expect("ring a")
            .is_identified_flag()
    );
    assert!(
        !session
            .items()
            .get_active(ring_b)
            .expect("ring b")
            .is_identified_flag()
    );

    assert!(!perform_shop_action(
        &mut session,
        &mut identify,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert!(
        session
            .items()
            .get_active(ring_a)
            .expect("ring a")
            .is_identified_flag()
    );
    assert!(
        !session
            .items()
            .get_active(ring_b)
            .expect("ring b")
            .is_identified_flag()
    );
    assert_eq!(player_gold(&session), 465);
    assert_eq!(identify.row_count, 1);
    assert_eq!(
        identify.status.as_deref(),
        Some("Identified Ring for 10 gold (gold: 465)")
    );
    assert!(!perform_shop_action(
        &mut session,
        &mut identify,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert!(
        session
            .items()
            .get_active(ring_a)
            .expect("ring a")
            .is_identified_flag()
    );
    assert!(
        session
            .items()
            .get_active(ring_b)
            .expect("ring b")
            .is_identified_flag()
    );
    assert_eq!(player_gold(&session), 455);
    assert_eq!(identify.row_count, 0);

    // Insufficient gold fails without changing gold, stock, or backpack.
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 0;
    let mut poor = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "BUYSELL");
    let poor_view = shop_screen_view_from_session(&session, &poor);
    assert!(poor_view.rows[0].disabled);
    assert!(!perform_shop_action(
        &mut session,
        &mut poor,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(poor.status.as_deref(), Some("e_trad01"));
    assert_eq!(player_gold(&session), 0);
    assert_eq!(shop_stock(&session, "HAMM_SHOP", "potion"), 3);
    assert_eq!(backpack_count(&session, "potion"), 0);
    assert_eq!(
        shop_screen_view_from_session(&session, &poor)
            .status_line
            .as_deref(),
        Some("e_trad01")
    );

    // Full backpack fails without changing gold, stock, or backpack size.
    session
        .execute_action("DeleteObjectsInBackpackWithID", &["P", "sack"])
        .expect("delete container");
    let free_slots = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .free_slot_indices()
        .len();
    for _ in 0..free_slots {
        award(&mut session, "filler", "Filler");
    }
    assert!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .backpack
            .is_full()
    );
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 500;
    let mut full = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "BUYSELL");
    assert!(!perform_shop_action(
        &mut session,
        &mut full,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(full.status.as_deref(), Some("e_trad05"));
    assert_eq!(player_gold(&session), 500);
    assert_eq!(shop_stock(&session, "HAMM_SHOP", "potion"), 3);
    assert_eq!(backpack_count(&session, "potion"), 0);
    assert_eq!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .backpack
            .len(),
        25
    );

    // Invalid shop leaves state unchanged and reports clear status.
    let mut invalid = full.clone();
    invalid.shop_id = "MISSING_SHOP".to_owned();
    assert!(!perform_shop_action(
        &mut session,
        &mut invalid,
        ShopScreenAction::ActivateRow(0)
    ));
    assert_eq!(invalid.status.as_deref(), Some("Shop unavailable"));
    assert_eq!(invalid.row_count, 0);
    assert_eq!(player_gold(&session), 500);
    assert_eq!(shop_stock(&session, "HAMM_SHOP", "potion"), 3);
    assert!(!perform_shop_action(
        &mut session,
        &mut invalid,
        ShopScreenAction::ActivateButton(99)
    ));
    assert_eq!(player_gold(&session), 500);
}

#[test]
fn shop_givetake_mode_moves_items_for_zero_gold_and_maps_buttons() {
    let fixture = fixture_with_items();
    let mut session = session(&fixture, 78);
    session.add_shop("GIVE_SHOP");
    stock(&mut session, "GIVE_SHOP", "potion", "2");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 123;

    assert_eq!(
        ShopMode::GiveTake.pages(),
        &[ShopPage::Take, ShopPage::Give]
    );
    assert_eq!(ShopMode::GiveTake.initial_page(), ShopPage::Take);
    let specs = shop_action_button_specs(ShopMode::GiveTake);
    assert_eq!(
        specs.iter().map(|spec| spec.label_key).collect::<Vec<_>>(),
        ["e_pan170", "e_pan169", "e_pan164"]
    );
    assert_eq!(specs[0].action, ShopButtonAction::Page(ShopPage::Take));
    assert_eq!(specs[1].action, ShopButtonAction::Page(ShopPage::Give));
    assert_eq!(specs[2].action, ShopButtonAction::Exit);

    let mut state = open_shop_state(&mut session, "GIVE_SHOP", (0, 0), "GIVER", "GIVETAKE");
    assert_eq!(state.mode, ShopMode::GiveTake);
    assert_eq!(state.page, ShopPage::Take);
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.page_title, "Take");
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].display_name, "Potion");
    assert_eq!(view.rows[0].suffix, "x2  0g");
    assert!(view.action_buttons[0].selected && !view.action_buttons[1].selected);

    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(player_gold(&session), 123);
    assert_eq!(shop_stock(&session, "GIVE_SHOP", "potion"), 1);
    assert_eq!(backpack_count(&session, "potion"), 1);
    assert_eq!(
        state.status.as_deref(),
        Some("Took Potion for 0 gold (gold: 123)")
    );

    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateButton(1)
    ));
    assert_eq!(state.page, ShopPage::Give);
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.page_title, "Give");
    assert_eq!(view.rows.len(), 1);
    assert_eq!(view.rows[0].display_name, "Potion");
    assert_eq!(view.rows[0].suffix, "x1  0g");
    assert!(view.action_buttons[1].selected);

    let give_row = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id == "GIVE_SHOP")
            .expect("shop");
        list_sellable(character, shop, session.items(), session.item_db())
            .iter()
            .position(|entry| entry.object_id == "potion")
            .expect("potion sellable")
    };
    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateRow(give_row)
    ));
    assert_eq!(player_gold(&session), 123);
    assert_eq!(shop_stock(&session, "GIVE_SHOP", "potion"), 2);
    assert_eq!(backpack_count(&session, "potion"), 0);
    assert_eq!(
        state.status.as_deref(),
        Some("Gave Potion for 0 gold (gold: 123)")
    );
}

#[test]
fn shop_screen_stack_navigation_clicks_and_exit_are_wired() {
    let fixture = fixture_with_items();
    let mut session = session(&fixture, 79);
    let panel = ShopPanelState {
        shop: "HAMM_SHOP".to_owned(),
        factor_a: 100,
        factor_b: 100,
        keeper: "HAMMER".to_owned(),
        mode: "BUYSELL".to_owned(),
        active: true,
        request_count: 1,
    };
    let mut state = ShopState::new(&panel, None);
    state.set_row_count(7);
    let mut stack = ScreenStack::new();
    stack.push(Screen::Shop(state));

    // Grid movement on a 5-column grid.
    assert_eq!(stack.handle_input(ScreenInput::Right), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Right), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Left), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Down), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Up), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Left), ScreenOutcome::None);
    let Some(Screen::Shop(shop)) = stack.top() else {
        panic!("shop screen");
    };
    assert_eq!(shop.selected, 0);

    // Toggle cycles Buy/Sell pages and resets page-local state.
    assert_eq!(stack.handle_input(ScreenInput::Toggle), ScreenOutcome::None);
    let Some(Screen::Shop(shop)) = stack.top() else {
        panic!("shop screen");
    };
    assert_eq!(shop.page, ShopPage::Sell);
    assert_eq!(shop.selected, 0);
    assert_eq!(shop.row_count, 0);
    assert_eq!(stack.handle_input(ScreenInput::Toggle), ScreenOutcome::None);
    let Some(Screen::Shop(shop)) = stack.top_mut() else {
        panic!("shop screen");
    };
    assert_eq!(shop.page, ShopPage::Buy);
    shop.set_row_count(7);

    // Confirm and digit keys produce shop actions.
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateSelectedRow)
    );
    assert_eq!(
        stack.handle_input(ScreenInput::Digit(1)),
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateButton(0))
    );
    assert_eq!(
        stack.handle_input(ScreenInput::Digit(2)),
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateButton(1))
    );
    assert_eq!(
        stack.handle_input(ScreenInput::Digit(3)),
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateButton(2))
    );
    assert_eq!(
        stack.handle_input(ScreenInput::Digit(4)),
        ScreenOutcome::None
    );

    let bindings = BindingMap::original();
    let mapped = |key| screen_input_for_actions(&bindings.actions_for_key(key));
    assert_eq!(mapped(KeyCode::Enter), Some(ScreenInput::Confirm));
    assert_eq!(mapped(KeyCode::Tab), Some(ScreenInput::Toggle));
    assert_eq!(mapped(KeyCode::Digit2), Some(ScreenInput::Digit(2)));
    assert_eq!(mapped(KeyCode::ArrowRight), Some(ScreenInput::Right));

    // Pointer hover/click on grid cell and action bar.
    let cell = shop_grid_cell_rect(3);
    let cell_point = (cell.x + cell.width * 0.5, cell.y + cell.height * 0.5);
    stack.pointer_move(cell_point.0, cell_point.1);
    let Some(Screen::Shop(shop)) = stack.top() else {
        panic!("shop screen");
    };
    assert_eq!(shop.hovered, Some(3));
    assert_eq!(
        stack.pointer_click(cell_point.0, cell_point.1),
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateRow(3))
    );
    let Some(Screen::Shop(shop)) = stack.top() else {
        panic!("shop screen");
    };
    assert_eq!(shop.selected, 3);
    assert_eq!(shop.hovered, Some(3));

    let button = shop_action_button_rect(1);
    let button_point = (
        button.x + button.width * 0.5,
        button.y + button.height * 0.5,
    );
    stack.pointer_move(button_point.0, button_point.1);
    let Some(Screen::Shop(shop)) = stack.top() else {
        panic!("shop screen");
    };
    assert_eq!(shop.hovered, None);
    assert_eq!(shop.hovered_button, Some(1));
    assert_eq!(
        stack.pointer_click(button_point.0, button_point.1),
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateButton(1))
    );
    assert_eq!(stack.pointer_click(1.0, 1.0), ScreenOutcome::None);

    // Back closes the shop screen.
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());

    // Exit button action closes through perform_shop_action.
    let mut exit_state = ShopState::new(&panel, None);
    exit_state.set_row_count(1);
    stack.push(Screen::Shop(exit_state));
    let outcome = stack.handle_input(ScreenInput::Digit(3));
    assert_eq!(
        outcome,
        ScreenOutcome::ShopAction(ShopScreenAction::ActivateButton(2))
    );
    let ScreenOutcome::ShopAction(action) = outcome else {
        panic!("shop action");
    };
    let Some(Screen::Shop(mut exit_state)) = stack.pop() else {
        panic!("shop screen");
    };
    assert!(perform_shop_action(&mut session, &mut exit_state, action));
    assert_eq!(exit_state.shop_id, "HAMM_SHOP");
}

#[test]
fn shop_duplicate_instance_row_selection_targets_selected_row() {
    let fixture = fixture_with_items();
    let mut session = session(&fixture, 81);
    session.add_shop("HAMM_SHOP");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 500;

    // Two damaged swords: repairing row 1 must affect only the second instance.
    award(&mut session, "sword", "Sword A");
    award(&mut session, "sword", "Sword B");
    let sword_ids: Vec<ItemId> = session
        .items()
        .iter_active()
        .filter_map(|(id, item)| {
            (item.object_id(session.item_db()).ok() == Some("sword")).then_some(id)
        })
        .collect();
    assert_eq!(sword_ids.len(), 2);
    for &sword in &sword_ids {
        session
            .items_mut()
            .get_mut(sword)
            .expect("sword item")
            .durability = 50;
    }
    let repair_entries = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id == "HAMM_SHOP")
            .expect("shop");
        list_repairable(
            character,
            shop,
            session.items(),
            session.item_db(),
            player_gold(&session),
        )
    };
    assert_eq!(repair_entries.len(), 2);
    let sword_a = ItemId(repair_entries[0].pool_index);
    let sword_b = ItemId(repair_entries[1].pool_index);
    assert_ne!(sword_a, sword_b);
    let mut repair = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "REPAIR");
    let view = shop_screen_view_from_session(&session, &repair);
    assert_eq!(view.rows.len(), 2);
    assert_eq!(view.rows[0].display_name, "Sword");
    assert_eq!(view.rows[1].display_name, "Sword");
    repair.select_index(1);
    assert!(!perform_shop_action(
        &mut session,
        &mut repair,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert_eq!(
        session
            .items()
            .get_active(sword_a)
            .expect("sword a")
            .durability,
        50
    );
    assert_eq!(
        session
            .items()
            .get_active(sword_b)
            .expect("sword b")
            .durability,
        100
    );

    // Two unidentified rings: identifying row 1 must affect only the second instance.
    award(&mut session, "ring", "Ring A");
    award(&mut session, "ring", "Ring B");
    let identify_entries = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id == "HAMM_SHOP")
            .expect("shop");
        list_identifiable(
            character,
            shop,
            session.items(),
            session.item_db(),
            player_gold(&session),
        )
    };
    assert_eq!(identify_entries.len(), 2);
    let ring_a = ItemId(identify_entries[0].pool_index);
    let ring_b = ItemId(identify_entries[1].pool_index);
    assert_ne!(ring_a, ring_b);
    let mut identify = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "IDENTIFY");
    let view = shop_screen_view_from_session(&session, &identify);
    assert_eq!(view.rows.len(), 2);
    assert_eq!(view.rows[0].display_name, "Ring");
    assert_eq!(view.rows[1].display_name, "Ring");
    identify.select_index(1);
    assert!(!perform_shop_action(
        &mut session,
        &mut identify,
        ShopScreenAction::ActivateSelectedRow
    ));
    assert!(
        !session
            .items()
            .get_active(ring_a)
            .expect("ring a")
            .is_identified_flag()
    );
    assert!(
        session
            .items()
            .get_active(ring_b)
            .expect("ring b")
            .is_identified_flag()
    );

    // Unaffordable Repair and Identify rows are disabled.
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 0;
    let poor_repair = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "REPAIR");
    let poor_repair_view = shop_screen_view_from_session(&session, &poor_repair);
    assert!(!poor_repair_view.rows.is_empty());
    assert!(poor_repair_view.rows.iter().all(|row| row.disabled));
    let poor_identify =
        open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "IDENTIFY");
    let poor_identify_view = shop_screen_view_from_session(&session, &poor_identify);
    assert!(!poor_identify_view.rows.is_empty());
    assert!(poor_identify_view.rows.iter().all(|row| row.disabled));
}

#[test]
fn shop_screen_view_and_fallback_background_render_deterministically() {
    let fixture = fixture_with_items();
    let asset_dir = write_synthetic_ui_assets(&fixture);
    let mut session = session(&fixture, 80);
    session.add_shop("HAMM_SHOP");
    stock(&mut session, "HAMM_SHOP", "potion", "3");
    stock(&mut session, "HAMM_SHOP", "sword", "2");
    stock(&mut session, "HAMM_SHOP", "ring", "2");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 123;

    let state = open_shop_state(&mut session, "HAMM_SHOP", (100, 100), "HAMMER", "BUYSELL");
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.title, "Shop - HAMMER");
    assert_eq!(view.page_title, "Buy");
    assert_eq!(view.gold, 123);
    assert_eq!(view.rows.len(), 3);
    assert_eq!(view.rows[0].display_name, "Potion");
    assert_eq!(view.rows[0].suffix, "x3  10g");
    assert_eq!(view.status_line, None);

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &asset_dir).expect("load synthetic ui assets");
    assert!(
        assets.trade_background.is_none(),
        "synthetic assets exercise fallback trade background"
    );
    let first = render_frame(&mut renderer, |renderer| {
        draw_shop_screen(renderer, &assets, &view)
    });
    let second = render_frame(&mut renderer, |renderer| {
        draw_shop_screen(renderer, &assets, &view)
    });
    assert_eq!(first, second);
    assert_eq!((first.width(), first.height()), (640, 480));
    assert_eq!(
        first.pixel(100, 100),
        Some([26, 24, 34, 255]),
        "fallback keeper portrait box is drawn"
    );
    let non_black = first
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 8 || pixel[1] > 8 || pixel[2] > 8)
        .count();
    assert!(non_black > 1_000, "fallback shop frame is non-empty");
    let black = render_frame(&mut renderer, |_| Ok(()));
    assert_ne!(first, black);

    let mut moved = state.clone();
    moved.select_index(1);
    let moved_view = shop_screen_view_from_session(&session, &moved);
    let moved_frame = render_frame(&mut renderer, |renderer| {
        draw_shop_screen(renderer, &assets, &moved_view)
    });
    assert_ne!(first, moved_frame);
    assert_eq!(
        moved_frame,
        render_frame(&mut renderer, |renderer| {
            draw_shop_screen(renderer, &assets, &moved_view)
        })
    );
    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
