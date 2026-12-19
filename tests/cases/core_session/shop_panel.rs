use crate::common::Fixture;
use opensoulbringer::inventory::{ItemId, TradeError};
use opensoulbringer::session::{GameSession, SessionConfig};

fn obj_line(id: &str, value: i32, durability: i32, max_stack: u8) -> String {
    let mut tokens = vec!["0".to_owned(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = "1".to_owned();
    tokens[2] = format!("na_{id}");
    tokens[3] = format!("un_{id}");
    tokens[6] = "0".to_owned();
    tokens[7] = id.to_owned();
    tokens[8] = format!("icon_{id}");
    tokens[9] = format!("model_{id}");
    tokens[10] = "dei001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = "1".to_owned();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[40] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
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

fn backpack_item_ids(session: &GameSession, object_id: &str) -> Vec<ItemId> {
    let character = session.character_inventory("P").expect("P inventory");
    character
        .backpack
        .slots()
        .iter()
        .flatten()
        .copied()
        .filter(|&id| {
            session
                .items()
                .get_active(id)
                .ok()
                .and_then(|instance| session.item_db().get(instance.def_ref))
                .is_some_and(|def| def.id == object_id)
        })
        .collect()
}

#[test]
fn shop_panel_records_state_and_updates_existing_shop_factors() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 77);
    let shop_index = session.add_shop("hamm_shop");

    session
        .execute_action(
            "ShopPanel",
            &["HAMM_SHOP", "100", "65", "HAMMER", "BUYSELL"],
        )
        .expect("ShopPanel");

    let panel = session
        .presentation()
        .shop_panel
        .as_ref()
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
    assert_eq!(
        session
            .presentation()
            .ui_panel
            .as_ref()
            .map(|panel| panel.kind.as_str()),
        Some("shoppanel")
    );
    let shop = &session.shops()[shop_index];
    assert_eq!(shop.buy_factor, 1.0);
    assert_eq!(shop.sell_factor, 0.65);

    // A missing shop is tolerated and still records the panel request.
    session
        .execute_action(
            "ShopPanel",
            &["MISSING_SHOP", "80", "40", "KEEPER", "REPAIR"],
        )
        .expect("missing shop tolerated");
}

#[test]
fn session_shop_wrappers_mutate_state_and_report_unknown_targets() {
    let fixture = Fixture::new();
    let items = [
        obj_line("potion", 10, 0, 10),
        obj_line("sword", 100, 100, 1),
        obj_line("ring", 200, 0, 1),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &items);
    let mut session = session(&fixture, 78);
    session
        .execute_action("Stock", &["hamm_shop", "potion", "5"])
        .expect("stock shop");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 100;

    let bought = session
        .shop_buy("P", "HAMM_SHOP", "potion", 2)
        .expect("buy potion");
    assert_eq!(
        (
            bought.quantity,
            bought.unit_price,
            bought.total_price,
            bought.gold_after,
            bought.stock_remaining
        ),
        (2, 10, 20, 80, 3)
    );
    let sold = session
        .shop_sell("P", "hamm_shop", "potion", 1)
        .expect("sell potion");
    assert_eq!(
        (
            sold.quantity,
            sold.unit_price,
            sold.total_price,
            sold.gold_after,
            sold.stock_remaining
        ),
        (1, 6, 6, 86, 4)
    );
    assert_eq!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "potion")
            .expect("count potions"),
        1
    );

    session
        .execute_action("AwardOb", &["P", "sword", "Sword"])
        .expect("award sword");
    session
        .execute_action("AwardOb", &["P", "ring", "Ring"])
        .expect("award ring");
    let sword_id = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), "sword")
        .expect("find sword")
        .expect("sword in backpack");
    session
        .items_mut()
        .get_mut(sword_id)
        .expect("sword item")
        .durability = 50;
    session
        .shop_repair("P", "HAMM_SHOP", "sword")
        .expect("repair sword");
    assert_eq!(
        session
            .items()
            .get_active(sword_id)
            .expect("sword item")
            .durability,
        100
    );
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        61
    );

    let ring_id = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), "ring")
        .expect("find ring")
        .expect("ring in backpack");
    assert!(
        !session
            .items()
            .get_active(ring_id)
            .expect("ring item")
            .is_identified_flag()
    );
    session
        .shop_identify("P", "hamm_shop", "ring")
        .expect("identify ring");
    assert!(
        session
            .items()
            .get_active(ring_id)
            .expect("ring item")
            .is_identified_flag()
    );
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        51
    );

    assert_eq!(
        session.shop_buy("NOBODY", "hamm_shop", "potion", 1),
        Err(TradeError::UnknownCharacter {
            name: "NOBODY".to_owned()
        })
    );
    assert_eq!(
        session.shop_sell("P", "NO_SHOP", "potion", 1),
        Err(TradeError::UnknownShop {
            shop_id: "NO_SHOP".to_owned()
        })
    );
}

#[test]
fn take_shop_panel_request_returns_once_and_clears_active() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 79);
    assert!(session.take_shop_panel_request().is_none());

    session
        .execute_action(
            "ShopPanel",
            &["HAMM_SHOP", "100", "65", "HAMMER", "BUYSELL"],
        )
        .expect("ShopPanel");
    let request = session
        .take_shop_panel_request()
        .expect("first active request");
    assert_eq!(request.shop, "HAMM_SHOP");
    assert_eq!(request.keeper, "HAMMER");
    assert_eq!(request.mode, "BUYSELL");
    assert_eq!(request.request_count, 1);
    assert!(request.active);
    assert!(
        !session
            .presentation()
            .shop_panel
            .as_ref()
            .expect("panel state remains")
            .active
    );
    assert!(session.take_shop_panel_request().is_none());

    session
        .execute_action("ShopPanel", &["HAMM_SHOP", "100", "65", "HAMMER", "REPAIR"])
        .expect("ShopPanel again");
    let request = session
        .take_shop_panel_request()
        .expect("second active request");
    assert_eq!(request.mode, "REPAIR");
    assert_eq!(request.request_count, 2);
    assert!(session.take_shop_panel_request().is_none());

    session.load_map("demo").expect("reset map");
    session
        .execute_action(
            "ShopPanel",
            &["HAMM_SHOP", "100", "65", "HAMMER", "IDENTIFY"],
        )
        .expect("ShopPanel after map reset");
    let request = session
        .take_shop_panel_request()
        .expect("request after map reset");
    assert_eq!(request.request_count, 1);
    assert_eq!(request.mode, "IDENTIFY");
}

#[test]
fn session_shop_item_wrappers_target_exact_instances() {
    let fixture = Fixture::new();
    let items = [obj_line("sword", 100, 100, 1), obj_line("ring", 200, 0, 1)].join("\n");
    fixture.write_text("data/obj.dat", &items);
    let mut session = session(&fixture, 80);
    session.add_shop("HAMM_SHOP");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 100;

    session
        .execute_action("AwardOb", &["P", "sword", "Sword1"])
        .expect("award sword1");
    session
        .execute_action("AwardOb", &["P", "sword", "Sword2"])
        .expect("award sword2");
    let swords = backpack_item_ids(&session, "sword");
    assert_eq!(swords.len(), 2);
    session
        .items_mut()
        .get_mut(swords[0])
        .expect("sword1 active")
        .durability = 50;
    session
        .items_mut()
        .get_mut(swords[1])
        .expect("sword2 active")
        .durability = 20;

    let repaired = session
        .shop_repair_item("P", "HAMM_SHOP", swords[1])
        .expect("repair second sword");
    assert_eq!(repaired.durability_before, 20);
    assert_eq!(repaired.durability_after, 100);
    assert_eq!(repaired.unit_price, 40);
    assert_eq!(
        session
            .items()
            .get_active(swords[0])
            .expect("sword1 active")
            .durability,
        50
    );
    assert_eq!(
        session
            .items()
            .get_active(swords[1])
            .expect("sword2 active")
            .durability,
        100
    );
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        60
    );

    session
        .execute_action("AwardOb", &["P", "ring", "Ring1"])
        .expect("award ring1");
    session
        .execute_action("AwardOb", &["P", "ring", "Ring2"])
        .expect("award ring2");
    let rings = backpack_item_ids(&session, "ring");
    assert_eq!(rings.len(), 2);
    let identified = session
        .shop_identify_item("P", "hamm_shop", rings[1])
        .expect("identify second ring");
    assert_eq!(identified.unit_price, 10);
    assert!(
        !session
            .items()
            .get_active(rings[0])
            .expect("ring1 active")
            .is_identified_flag()
    );
    assert!(
        session
            .items()
            .get_active(rings[1])
            .expect("ring2 active")
            .is_identified_flag()
    );
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        50
    );
}
