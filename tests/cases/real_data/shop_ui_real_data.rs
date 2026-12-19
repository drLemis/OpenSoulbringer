//! Ignored real-data tests for issue #77 original trade UI assets and shop flow.

use std::path::{Path, PathBuf};

use opensoulbringer::app::screens::{
    ShopPage, ShopScreenAction, perform_shop_action, shop_screen_view_from_session,
    shop_state_from_session, sync_shop_state,
};
use opensoulbringer::inventory::{
    BUCKET_COUNT, available_stock, list_identifiable, list_repairable, list_sellable, list_stock,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{ShopScreenView, TextUiAssets, draw_shop_screen};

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

fn shop_stock(session: &GameSession, id: &str) -> u32 {
    let shop = session
        .shops()
        .iter()
        .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
        .expect("HAMM_SHOP exists");
    available_stock(shop, session.items(), session.item_db(), id)
}

fn render_shop_frame(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &ShopScreenView,
) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw_shop_screen(renderer, assets, view).expect("draw shop screen");
    renderer.end_frame().expect("end frame")
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_shop_ui_trade_flow_and_trade_background_render() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(77)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    assert!(
        session.character_inventory("P").is_some(),
        "eriv setup creates P inventory"
    );
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 1_000_000;

    session
        .execute_action(
            "ShopPanel",
            &["HAMM_SHOP", "100", "65", "HAMMER", "BUYSELL"],
        )
        .expect("ShopPanel");
    let panel = session
        .presentation()
        .shop_panel
        .clone()
        .expect("shop panel state");
    assert_eq!(
        (
            panel.shop.as_str(),
            panel.factor_a,
            panel.factor_b,
            panel.keeper.as_str(),
            panel.mode.as_str()
        ),
        ("HAMM_SHOP", 100, 65, "HAMMER", "BUYSELL")
    );
    let shop = session
        .shops()
        .iter()
        .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
        .expect("HAMM_SHOP exists");
    assert!(
        (shop.buy_factor - 1.0).abs() < 1e-6,
        "buy factor = {}",
        shop.buy_factor
    );
    assert!(
        (shop.sell_factor - 0.65).abs() < 1e-6,
        "sell factor = {}",
        shop.sell_factor
    );

    let mut state = shop_state_from_session(&session, &panel);
    sync_shop_state(&session, &mut state);
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.title, "Shop - HAMMER");
    assert_eq!(view.page_title, "Buy");
    assert_eq!(view.gold, 1_000_000);
    assert!(!view.rows.is_empty());
    assert_eq!(
        view.action_buttons
            .iter()
            .map(|button| button.label.as_str())
            .collect::<Vec<_>>(),
        ["e_pan161", "e_pan162", "e_pan164"]
    );

    // Deterministic buy of a real HAMM_SHOP stock entry absent from the backpack.
    let stock_rows = {
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
            .expect("HAMM_SHOP exists");
        list_stock(
            shop,
            session.items(),
            session.item_db(),
            player_gold(&session),
        )
    };
    let (buy_index, buy_entry) = stock_rows
        .iter()
        .enumerate()
        .find_map(|(index, entry)| {
            if entry.count == 0
                || entry.unit_price < 0
                || entry.unit_price as u32 > player_gold(&session)
            {
                return None;
            }
            let in_backpack = backpack_count(&session, &entry.object_id);
            (in_backpack == 0).then(|| (index, entry.clone()))
        })
        .expect("a real HAMM_SHOP stock entry absent from the backpack");
    let gold_before_buy = player_gold(&session);
    let stock_before_buy = shop_stock(&session, &buy_entry.object_id);
    let bag_before_buy = backpack_count(&session, &buy_entry.object_id);
    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateRow(buy_index)
    ));
    assert_eq!(
        player_gold(&session),
        gold_before_buy - buy_entry.unit_price as u32
    );
    assert_eq!(
        shop_stock(&session, &buy_entry.object_id),
        stock_before_buy - 1
    );
    assert_eq!(
        backpack_count(&session, &buy_entry.object_id),
        bag_before_buy + 1
    );
    assert!(
        state
            .status
            .as_deref()
            .is_some_and(|status| status.starts_with("Bought ")),
        "status = {:?}",
        state.status
    );
    let view = shop_screen_view_from_session(&session, &state);
    assert_eq!(view.gold, player_gold(&session));
    assert_eq!(view.status_line, state.status);

    // Sell the purchased real backpack item back to HAMM_SHOP.
    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateButton(1)
    ));
    assert_eq!(state.page, ShopPage::Sell);
    let sell_rows = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
            .expect("HAMM_SHOP exists");
        list_sellable(character, shop, session.items(), session.item_db())
    };
    let sell_index = sell_rows
        .iter()
        .position(|entry| entry.object_id == buy_entry.object_id)
        .expect("purchased item sellable");
    let sell_price = sell_rows[sell_index].unit_price.max(0) as u32;
    let gold_before_sell = player_gold(&session);
    assert!(!perform_shop_action(
        &mut session,
        &mut state,
        ShopScreenAction::ActivateRow(sell_index)
    ));
    assert_eq!(player_gold(&session), gold_before_sell + sell_price);
    assert_eq!(shop_stock(&session, &buy_entry.object_id), stock_before_buy);
    assert_eq!(
        backpack_count(&session, &buy_entry.object_id),
        bag_before_buy
    );
    assert!(
        state
            .status
            .as_deref()
            .is_some_and(|status| status.starts_with("Sold ")),
        "status = {:?}",
        state.status
    );

    // Repair a real damaged unequipped backpack item through Repair mode.
    let repair_id = {
        let db = session.item_db();
        let candidates: Vec<String> = (0..BUCKET_COUNT as u8)
            .flat_map(|bucket| db.defs(bucket).iter())
            .filter(|def| def.durability > 0 && !def.is_container() && !def.id.is_empty())
            .map(|def| def.id.clone())
            .collect();
        candidates
            .into_iter()
            .find(|id| backpack_count(&session, id) == 0)
            .expect("real repairable definition absent from backpack")
    };
    session
        .execute_action("AwardOb", &["P", repair_id.as_str(), "Repair Target"])
        .expect("award repair target");
    let repair_item = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), &repair_id)
        .expect("find repair item")
        .expect("repair item in backpack");
    let max_durability = session
        .item_db()
        .resolve(&repair_id)
        .expect("repair def")
        .durability;
    let damaged = (max_durability / 2).clamp(0, i32::from(u16::MAX)) as u16;
    session
        .items_mut()
        .get_mut(repair_item)
        .expect("repair item active")
        .durability = damaged;
    let repaired_durability = max_durability.clamp(0, i32::from(u16::MAX)) as u16;
    let mut repair_panel = panel.clone();
    repair_panel.mode = "REPAIR".to_owned();
    let mut repair_state = shop_state_from_session(&session, &repair_panel);
    sync_shop_state(&session, &mut repair_state);
    let repair_entries = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
            .expect("HAMM_SHOP exists");
        list_repairable(
            character,
            shop,
            session.items(),
            session.item_db(),
            player_gold(&session),
        )
    };
    let repair_row = repair_entries
        .iter()
        .position(|entry| entry.object_id == repair_id && entry.pool_index == repair_item.index())
        .expect("damaged item listed for repair");
    let repair_price = repair_entries[repair_row].unit_price.max(0) as u32;
    assert!(repair_price > 0, "repair price should be positive");
    let gold_before_repair = player_gold(&session);
    assert!(!perform_shop_action(
        &mut session,
        &mut repair_state,
        ShopScreenAction::ActivateRow(repair_row)
    ));
    assert_eq!(
        session
            .items()
            .get_active(repair_item)
            .expect("repair item active")
            .durability,
        repaired_durability
    );
    assert_eq!(player_gold(&session), gold_before_repair - repair_price);
    assert!(
        repair_state
            .status
            .as_deref()
            .is_some_and(|status| status.starts_with("Repaired ")),
        "status = {:?}",
        repair_state.status
    );

    // Identify a real unidentified non-container item through Identify mode.
    let identify_id = {
        let db = session.item_db();
        let candidates: Vec<String> = (0..BUCKET_COUNT as u8)
            .flat_map(|bucket| db.defs(bucket).iter())
            .filter(|def| {
                !def.is_container() && !def.auto_identified() && def.value > 0 && !def.id.is_empty()
            })
            .map(|def| def.id.clone())
            .collect();
        candidates
            .into_iter()
            .find(|id| backpack_count(&session, id) == 0)
            .expect("real identifiable definition absent from backpack")
    };
    session
        .execute_action("AwardOb", &["P", identify_id.as_str(), "Identify Target"])
        .expect("award identify target");
    let identify_item = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), &identify_id)
        .expect("find identify item")
        .expect("identify item in backpack");
    assert!(
        !session
            .items()
            .get_active(identify_item)
            .expect("identify item active")
            .is_identified_flag()
    );
    let mut identify_panel = panel.clone();
    identify_panel.mode = "IDENTIFY".to_owned();
    let mut identify_state = shop_state_from_session(&session, &identify_panel);
    sync_shop_state(&session, &mut identify_state);
    let identify_entries = {
        let character = session.character_inventory("P").expect("P inventory");
        let shop = session
            .shops()
            .iter()
            .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
            .expect("HAMM_SHOP exists");
        list_identifiable(
            character,
            shop,
            session.items(),
            session.item_db(),
            player_gold(&session),
        )
    };
    let identify_row = identify_entries
        .iter()
        .position(|entry| {
            entry.object_id == identify_id && entry.pool_index == identify_item.index()
        })
        .expect("unidentified item listed for identify");
    let identify_price = identify_entries[identify_row].unit_price.max(0) as u32;
    assert!(identify_price > 0, "identify price should be positive");
    let gold_before_identify = player_gold(&session);
    assert!(!perform_shop_action(
        &mut session,
        &mut identify_state,
        ShopScreenAction::ActivateRow(identify_row)
    ));
    assert!(
        session
            .items()
            .get_active(identify_item)
            .expect("identify item active")
            .is_identified_flag()
    );
    assert_eq!(player_gold(&session), gold_before_identify - identify_price);
    assert!(
        identify_state
            .status
            .as_deref()
            .is_some_and(|status| status.starts_with("Identified ")),
        "status = {:?}",
        identify_state.status
    );

    // Original trade tile background renders deterministically and non-empty.
    let data_dir = game_data_dir(&root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &data_dir).expect("load real UI assets");
    assert!(
        assets.trade_background.is_some(),
        "original trade background tiles compose a texture"
    );
    let mut render_state = shop_state_from_session(&session, &panel);
    sync_shop_state(&session, &mut render_state);
    let render_view = shop_screen_view_from_session(&session, &render_state);
    let first = render_shop_frame(&mut renderer, &assets, &render_view);
    let second = render_shop_frame(&mut renderer, &assets, &render_view);
    assert_eq!(first, second);
    assert_eq!((first.width(), first.height()), (640, 480));
    let non_black = first
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 8 || pixel[1] > 8 || pixel[2] > 8)
        .count();
    assert!(
        non_black > 10_000,
        "trade background frame should be non-empty, got {non_black} non-black pixels"
    );
    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
