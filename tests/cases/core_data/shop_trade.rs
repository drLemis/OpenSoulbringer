//! Synthetic tests for deterministic shop repair and identify transactions.

use opensoulbringer::inventory::{
    BUCKET_GENERAL, BUCKET_WEAPON, CharacterInventory, Equipment, ItemDatabase, ItemId, ItemPool,
    Shop, TradeError, identify, identify_item, list_identifiable, list_repairable, repair,
    repair_item, sell,
};

fn obj_line(
    id: &str,
    bucket: u8,
    durability: i32,
    value: i32,
    max_stack: u8,
    container: bool,
) -> String {
    let mut tokens = vec!["0".to_owned(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = "na0001".to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[7] = id.to_owned();
    tokens[8] = format!("icon_{id}");
    tokens[9] = format!("model_{id}");
    tokens[10] = "dei001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = "1".to_owned();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[29] = if container { "1" } else { "0" }.to_owned();
    tokens[30] = if container { "500" } else { "1" }.to_owned();
    tokens[31] = if container { "25" } else { "0" }.to_owned();
    tokens[37] = "0.0000".to_owned();
    tokens[38] = "0.0000".to_owned();
    tokens[39] = "0.0000".to_owned();
    tokens[121] = "10".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0000".to_owned();
    tokens[128] = "1.0000".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn synthetic_db() -> ItemDatabase {
    let text = [
        obj_line("sword", BUCKET_WEAPON, 1000, 50, 1, false),
        obj_line("ring", BUCKET_GENERAL, 0, 200, 1, false),
        obj_line("sack", BUCKET_GENERAL, 0, 5, 1, true),
    ]
    .join("\n");
    ItemDatabase::parse_obj_str(&text).expect("synthetic obj.dat parses")
}

fn new_item(db: &ItemDatabase, pool: &mut ItemPool, object_id: &str, condition: u8) -> ItemId {
    pool.create_from_def(db, db.resolve_ref(object_id).unwrap(), object_id, condition)
        .unwrap()
}

#[test]
fn shop_trade_repair_list_and_apply_updates_durability_and_gold() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    character.gold = 20;
    let sword = new_item(&db, &mut pool, "sword", 50);
    character.backpack.add_item(&mut pool, &db, sword).unwrap();
    let shop = Shop::new("HAMM_SHOP");

    let entries = list_repairable(&character, &shop, &pool, &db, character.gold);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].slot_index, 0);
    assert_eq!(entries[0].pool_index, sword.index());
    assert_eq!(entries[0].object_id, "sword");
    assert_eq!(entries[0].display_name, "na0001");
    assert_eq!(entries[0].durability, 500);
    assert_eq!(entries[0].max_durability, 1000);
    assert_eq!(entries[0].unit_price, 12);
    assert!(entries[0].affordable);
    assert!(!list_repairable(&character, &shop, &pool, &db, 5)[0].affordable);

    let outcome = repair(&mut character, &shop, &mut pool, &db, "sword").unwrap();
    assert_eq!(outcome.object_id, "sword");
    assert_eq!(outcome.unit_price, 12);
    assert_eq!(outcome.gold_before, 20);
    assert_eq!(outcome.gold_after, 8);
    assert_eq!(outcome.durability_before, 500);
    assert_eq!(outcome.durability_after, 1000);
    assert_eq!(character.gold, 8);
    assert_eq!(pool.get(sword).unwrap().durability, 1000);
    assert!(list_repairable(&character, &shop, &pool, &db, character.gold).is_empty());
    assert_eq!(
        repair(&mut character, &shop, &mut pool, &db, "sword"),
        Err(TradeError::NotRepairable {
            object_id: "sword".to_owned()
        })
    );
    assert_eq!(
        repair(&mut character, &shop, &mut pool, &db, "missing"),
        Err(TradeError::UnknownItem {
            object_id: "missing".to_owned()
        })
    );
    assert_eq!(character.gold, 8);
    assert_eq!(pool.get(sword).unwrap().durability, 1000);

    // A second damaged same-type entry is repaired after the first is full.
    character.gold = 20;
    let sword2 = new_item(&db, &mut pool, "sword", 25);
    character.backpack.add_item(&mut pool, &db, sword2).unwrap();
    let entries = list_repairable(&character, &shop, &pool, &db, character.gold);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].slot_index, 1);
    assert_eq!(entries[0].pool_index, sword2.index());
    assert_eq!(entries[0].durability, 250);
    assert_eq!(entries[0].unit_price, 18);
    assert!(entries[0].affordable);
    let outcome = repair(&mut character, &shop, &mut pool, &db, "sword").unwrap();
    assert_eq!(outcome.gold_before, 20);
    assert_eq!(outcome.gold_after, 2);
    assert_eq!(outcome.durability_before, 250);
    assert_eq!(outcome.durability_after, 1000);
    assert_eq!(pool.get(sword).unwrap().durability, 1000);
    assert_eq!(pool.get(sword2).unwrap().durability, 1000);

    // CRUC_SHOP repairs are free and therefore always affordable.
    let free_shop = Shop::new("CRUC_SHOP");
    let mut free_character = CharacterInventory::new();
    let free_sword = new_item(&db, &mut pool, "sword", 25);
    free_character
        .backpack
        .add_item(&mut pool, &db, free_sword)
        .unwrap();
    let entries = list_repairable(&free_character, &free_shop, &pool, &db, 0);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].unit_price, 0);
    assert!(entries[0].affordable);
    let outcome = repair(&mut free_character, &free_shop, &mut pool, &db, "sword").unwrap();
    assert_eq!(outcome.unit_price, 0);
    assert_eq!(outcome.gold_before, 0);
    assert_eq!(outcome.gold_after, 0);
    assert_eq!(outcome.durability_after, 1000);
    assert_eq!(pool.get(free_sword).unwrap().durability, 1000);
}

#[test]
fn shop_trade_repair_excludes_equipped_and_insufficient_gold_leaves_state() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    character.gold = 10;
    let sword = new_item(&db, &mut pool, "sword", 50);
    character.backpack.add_item(&mut pool, &db, sword).unwrap();
    let shop = Shop::new("HAMM_SHOP");

    for placement in 0..4 {
        let mut equipment = Equipment::new();
        match placement {
            0 => equipment.make_held(Some(sword)),
            1 => equipment.equipped_mirror = Some(sword),
            2 => equipment.set_left_hand(Some(sword)),
            _ => equipment.slots[0] = Some(sword),
        }
        character.equipment = equipment;
        assert!(list_repairable(&character, &shop, &pool, &db, character.gold).is_empty());
        assert_eq!(
            repair(&mut character, &shop, &mut pool, &db, "sword"),
            Err(TradeError::EquippedNotRepairable {
                object_id: "sword".to_owned()
            })
        );
        assert_eq!(character.gold, 10);
        assert_eq!(pool.get(sword).unwrap().durability, 500);
    }

    character.equipment = Equipment::new();
    character.gold = 1;
    let entries = list_repairable(&character, &shop, &pool, &db, character.gold);
    assert_eq!(entries.len(), 1);
    assert!(!entries[0].affordable);
    assert_eq!(
        repair(&mut character, &shop, &mut pool, &db, "sword"),
        Err(TradeError::InsufficientGold { price: 12, gold: 1 })
    );
    assert_eq!(character.gold, 1);
    assert_eq!(pool.get(sword).unwrap().durability, 500);
    assert_eq!(
        repair(&mut character, &shop, &mut pool, &db, "ring"),
        Err(TradeError::NotInBackpack {
            object_id: "ring".to_owned()
        })
    );
}

#[test]
fn shop_trade_identify_list_and_apply_targets_one_instance() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    character.gold = 25;
    let ring1 = new_item(&db, &mut pool, "ring", 100);
    let ring2 = new_item(&db, &mut pool, "ring", 100);
    character.backpack.add_item(&mut pool, &db, ring1).unwrap();
    character.backpack.add_item(&mut pool, &db, ring2).unwrap();
    let shop = Shop::new("HAMM_SHOP");

    let entries = list_identifiable(&character, &shop, &pool, &db, character.gold);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].slot_index, 0);
    assert_eq!(entries[0].pool_index, ring1.index());
    assert_eq!(entries[0].object_id, "ring");
    assert_eq!(entries[0].display_name, "na0001");
    assert_eq!(entries[0].count, 1);
    assert_eq!(entries[0].unit_price, 10);
    assert!(entries[0].affordable);
    assert_eq!(entries[1].slot_index, 1);
    assert_eq!(entries[1].pool_index, ring2.index());
    assert!(!list_identifiable(&character, &shop, &pool, &db, 9)[0].affordable);

    let outcome = identify(&mut character, &shop, &mut pool, &db, "ring").unwrap();
    assert_eq!(outcome.object_id, "ring");
    assert_eq!(outcome.unit_price, 10);
    assert_eq!(outcome.gold_before, 25);
    assert_eq!(outcome.gold_after, 15);
    assert!(pool.get(ring1).unwrap().is_identified_flag());
    assert!(!pool.get(ring2).unwrap().is_identified_flag());

    let remaining = list_identifiable(&character, &shop, &pool, &db, character.gold);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].slot_index, 1);
    assert_eq!(remaining[0].pool_index, ring2.index());
    // The second identify skips the already identified ring1 and targets ring2.
    let outcome = identify(&mut character, &shop, &mut pool, &db, "ring").unwrap();
    assert_eq!(outcome.gold_before, 15);
    assert_eq!(outcome.gold_after, 5);
    assert!(pool.get(ring1).unwrap().is_identified_flag());
    assert!(pool.get(ring2).unwrap().is_identified_flag());
    assert!(list_identifiable(&character, &shop, &pool, &db, character.gold).is_empty());
    assert_eq!(
        identify(&mut character, &shop, &mut pool, &db, "ring"),
        Err(TradeError::NotIdentifiable {
            object_id: "ring".to_owned()
        })
    );
    assert_eq!(character.gold, 5);
}

#[test]
fn shop_trade_identify_rejects_container_and_insufficient_gold_leaves_state() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    character.gold = 3;
    let sack = new_item(&db, &mut pool, "sack", 100);
    let sword = new_item(&db, &mut pool, "sword", 100);
    let ring = new_item(&db, &mut pool, "ring", 100);
    character.backpack.add_item(&mut pool, &db, sack).unwrap();
    character.backpack.add_item(&mut pool, &db, sword).unwrap();
    character.backpack.add_item(&mut pool, &db, ring).unwrap();
    pool.get_mut(sword).unwrap().set_identified(true);
    let shop = Shop::new("HAMM_SHOP");

    let entries = list_identifiable(&character, &shop, &pool, &db, 100);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].object_id, "ring");
    assert!(entries[0].affordable);

    assert_eq!(
        identify(&mut character, &shop, &mut pool, &db, "sack"),
        Err(TradeError::NotIdentifiable {
            object_id: "sack".to_owned()
        })
    );
    assert_eq!(
        identify(&mut character, &shop, &mut pool, &db, "sword"),
        Err(TradeError::NotIdentifiable {
            object_id: "sword".to_owned()
        })
    );
    assert_eq!(
        identify(&mut character, &shop, &mut pool, &db, "ring"),
        Err(TradeError::InsufficientGold { price: 10, gold: 3 })
    );
    assert!(!pool.get(ring).unwrap().is_identified_flag());
    assert!(!pool.get(sack).unwrap().is_identified_flag());
    assert_eq!(character.gold, 3);

    let mut empty = CharacterInventory::new();
    assert_eq!(
        identify(&mut empty, &shop, &mut pool, &db, "sword"),
        Err(TradeError::NotInBackpack {
            object_id: "sword".to_owned()
        })
    );
    assert_eq!(
        identify(&mut empty, &shop, &mut pool, &db, "missing"),
        Err(TradeError::UnknownItem {
            object_id: "missing".to_owned()
        })
    );
}

#[test]
fn shop_trade_item_functions_target_exact_duplicate_instance() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    character.gold = 50;
    let sword1 = new_item(&db, &mut pool, "sword", 50);
    let sword2 = new_item(&db, &mut pool, "sword", 25);
    character.backpack.add_item(&mut pool, &db, sword1).unwrap();
    character.backpack.add_item(&mut pool, &db, sword2).unwrap();
    let shop = Shop::new("HAMM_SHOP");

    // Target the second damaged sword while the first sword stays damaged.
    let outcome = repair_item(&mut character, &shop, &mut pool, &db, sword2).unwrap();
    assert_eq!(outcome.object_id, "sword");
    assert_eq!(outcome.durability_before, 250);
    assert_eq!(outcome.durability_after, 1000);
    assert_eq!(outcome.unit_price, 18);
    assert_eq!(outcome.gold_before, 50);
    assert_eq!(outcome.gold_after, 32);
    assert_eq!(pool.get(sword1).unwrap().durability, 500);
    assert_eq!(pool.get(sword2).unwrap().durability, 1000);

    // Object-id repair still selects the first eligible instance.
    let outcome = repair(&mut character, &shop, &mut pool, &db, "sword").unwrap();
    assert_eq!(outcome.unit_price, 12);
    assert_eq!(character.gold, 20);
    assert_eq!(pool.get(sword1).unwrap().durability, 1000);
    assert_eq!(pool.get(sword2).unwrap().durability, 1000);

    // Target the second unidentified ring while the first stays unidentified.
    let ring1 = new_item(&db, &mut pool, "ring", 100);
    let ring2 = new_item(&db, &mut pool, "ring", 100);
    character.backpack.add_item(&mut pool, &db, ring1).unwrap();
    character.backpack.add_item(&mut pool, &db, ring2).unwrap();
    let outcome = identify_item(&mut character, &shop, &mut pool, &db, ring2).unwrap();
    assert_eq!(outcome.object_id, "ring");
    assert_eq!(outcome.unit_price, 10);
    assert_eq!(character.gold, 10);
    assert!(!pool.get(ring1).unwrap().is_identified_flag());
    assert!(pool.get(ring2).unwrap().is_identified_flag());

    // A matching item that is not in the backpack is rejected by instance.
    let ring3 = new_item(&db, &mut pool, "ring", 100);
    assert_eq!(
        identify_item(&mut character, &shop, &mut pool, &db, ring3),
        Err(TradeError::NotInBackpack {
            object_id: "ring".to_owned()
        })
    );
    assert!(!pool.get(ring3).unwrap().is_identified_flag());

    // Equipment references reject exact-instance repair and identify.
    character.equipment.make_held(Some(sword1));
    assert_eq!(
        repair_item(&mut character, &shop, &mut pool, &db, sword1),
        Err(TradeError::EquippedNotRepairable {
            object_id: "sword".to_owned()
        })
    );
    character.equipment = Equipment::new();
    character.equipment.slots[0] = Some(ring1);
    assert!(
        !list_identifiable(&character, &shop, &pool, &db, character.gold)
            .iter()
            .any(|entry| entry.pool_index == ring1.index())
    );
    assert_eq!(
        identify_item(&mut character, &shop, &mut pool, &db, ring1),
        Err(TradeError::EquippedNotRepairable {
            object_id: "ring".to_owned()
        })
    );
    assert!(!pool.get(ring1).unwrap().is_identified_flag());
    assert_eq!(character.gold, 10);
}

#[test]
fn shop_trade_repair_uses_clamped_max_durability() {
    let text = obj_line("artifact", BUCKET_WEAPON, 70_000, 100, 1, false);
    let db = ItemDatabase::parse_obj_str(&text).expect("clamped durability db parses");
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    character.gold = 100;
    let artifact = new_item(&db, &mut pool, "artifact", 100);
    assert_eq!(pool.get(artifact).unwrap().durability, u16::MAX);
    character
        .backpack
        .add_item(&mut pool, &db, artifact)
        .unwrap();
    let shop = Shop::new("HAMM_SHOP");

    assert!(list_repairable(&character, &shop, &pool, &db, character.gold).is_empty());
    let expected = Err(TradeError::NotRepairable {
        object_id: "artifact".to_owned(),
    });
    assert_eq!(
        repair_item(&mut character, &shop, &mut pool, &db, artifact),
        expected
    );
    assert_eq!(
        repair(&mut character, &shop, &mut pool, &db, "artifact"),
        Err(TradeError::NotRepairable {
            object_id: "artifact".to_owned()
        })
    );
    assert_eq!(character.gold, 100);
    assert_eq!(pool.get(artifact).unwrap().durability, u16::MAX);
}

#[test]
fn shop_trade_sell_clears_equipment_references_for_sold_items() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut character = CharacterInventory::new();
    let sword = new_item(&db, &mut pool, "sword", 100);
    let ring = new_item(&db, &mut pool, "ring", 100);
    character.backpack.add_item(&mut pool, &db, sword).unwrap();
    character.backpack.add_item(&mut pool, &db, ring).unwrap();
    character.equipment.make_held(Some(sword));
    character.equipment.sync_equipped_mirror();
    character.equipment.slots[0] = Some(ring);
    let mut shop = Shop::new("HAMM_SHOP");

    let sword_sale = sell(&mut character, &mut shop, &mut pool, &db, "sword", 1).unwrap();
    assert!(sword_sale.total_price > 0);
    assert_eq!(character.gold, sword_sale.total_price);
    assert_eq!(shop.stock_count(), 1);
    assert!(!character.backpack.contains(sword));
    assert_eq!(character.equipment.held, None);
    assert_eq!(character.equipment.equipped_mirror, None);

    let ring_sale = sell(&mut character, &mut shop, &mut pool, &db, "ring", 1).unwrap();
    assert!(ring_sale.total_price > 0);
    assert_eq!(
        character.gold,
        sword_sale.total_price + ring_sale.total_price
    );
    assert_eq!(shop.stock_count(), 2);
    assert!(!character.backpack.contains(ring));
    assert!(
        !character
            .equipment
            .slots
            .iter()
            .any(|slot| *slot == Some(ring))
    );
    assert_eq!(character.equipment.left_hand, None);

    // Selling one same-definition ring clears its left-hand reference while
    // leaving an unrelated equipped same-definition ring referenced.
    let ring_sold_in_hand = new_item(&db, &mut pool, "ring", 100);
    let ring_kept_equipped = new_item(&db, &mut pool, "ring", 100);
    character
        .backpack
        .add_item(&mut pool, &db, ring_sold_in_hand)
        .unwrap();
    character
        .backpack
        .add_item(&mut pool, &db, ring_kept_equipped)
        .unwrap();
    character.equipment.set_left_hand(Some(ring_sold_in_hand));
    character.equipment.slots[1] = Some(ring_kept_equipped);
    let hand_sale = sell(&mut character, &mut shop, &mut pool, &db, "ring", 1).unwrap();
    assert!(hand_sale.total_price > 0);
    assert_eq!(
        character.gold,
        sword_sale.total_price + ring_sale.total_price + hand_sale.total_price
    );
    assert_eq!(shop.stock_count(), 3);
    assert!(!character.backpack.contains(ring_sold_in_hand));
    assert_eq!(character.equipment.left_hand, None);
    assert!(character.backpack.contains(ring_kept_equipped));
    assert_eq!(character.equipment.slots[1], Some(ring_kept_equipped));
    assert!(pool.is_active(ring_kept_equipped));
}

#[test]
fn shop_trade_error_display_strings_match_contract() {
    assert_eq!(
        TradeError::UnknownShop {
            shop_id: "X".to_owned()
        }
        .to_string(),
        "unknown shop: X"
    );
    assert_eq!(
        TradeError::UnknownCharacter {
            name: "Y".to_owned()
        }
        .to_string(),
        "unknown character: Y"
    );
    assert_eq!(
        TradeError::NotRepairable {
            object_id: "sword".to_owned()
        }
        .to_string(),
        "sword is not damaged"
    );
    assert_eq!(
        TradeError::EquippedNotRepairable {
            object_id: "sword".to_owned()
        }
        .to_string(),
        "remove worn or held sword before repair"
    );
    assert_eq!(
        TradeError::NotIdentifiable {
            object_id: "ring".to_owned()
        }
        .to_string(),
        "ring cannot be identified"
    );
}
