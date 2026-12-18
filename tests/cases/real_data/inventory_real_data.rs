//! Ignored original-data tests for Phase 4.5.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test inventory_real_data -- --ignored --nocapture

use std::fs;
use std::path::PathBuf;

use opensoulbringer::inventory::{
    AmmoKind, BUCKET_ARMOR, BUCKET_GENERAL, BUCKET_WEAPON, BodySlotClass, IobjsTable, ItemCategory,
    ItemClass, ItemDatabase, ItemFlags, ParseAnomaly,
};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn locate_data_file(root: &std::path::Path, name: &str) -> PathBuf {
    let nested = root.join("data").join(name);
    if nested.is_file() {
        return nested;
    }
    let direct = root.join(name);
    if direct.is_file() {
        return direct;
    }
    panic!("{} not found under {}", name, root.display());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn inventory_real_obj_and_iobjs_parse_expected_counts_records_and_line_202() {
    let root = game_root();
    let obj_path = locate_data_file(&root, "obj.dat");
    let iobjs_path = locate_data_file(&root, "iobjs.dat");

    let db = ItemDatabase::parse_obj_file(&obj_path).expect("parse obj.dat");
    let counts = db.bucket_counts();
    assert_eq!(db.total_count(), 310);
    assert_eq!(counts[BUCKET_GENERAL as usize], 206);
    assert_eq!(counts[BUCKET_WEAPON as usize], 46);
    assert_eq!(counts[BUCKET_ARMOR as usize], 58);

    // All 310 object IDs are unique case-insensitively.
    let mut ids = std::collections::HashSet::new();
    for def in db.all_defs() {
        assert!(
            ids.insert(def.id.to_ascii_lowercase()),
            "duplicate {}",
            def.id
        );
    }
    assert_eq!(ids.len(), 310);

    // iobjs.dat model indices.
    let iobjs = IobjsTable::parse_file(&iobjs_path).expect("parse iobjs.dat");
    assert_eq!(iobjs.len(), 122);
    assert_eq!(iobjs.models().first().map(String::as_str), Some("VialR.ob"));
    assert_eq!(iobjs.models().last().map(String::as_str), Some("sack.ob"));
    assert_eq!(iobjs.find_model_index("apple"), Some(49));
    assert_eq!(iobjs.find_model_index("Apple.ob"), Some(49));
    assert_eq!(iobjs.find_model_index("Scroll01"), Some(96));
    assert_eq!(iobjs.find_model_index("Scroll02"), Some(41));
    assert_eq!(iobjs.find_model_index("sack"), Some(121));

    // `ItemDatabase::load` accepts the game root or data directory and attaches
    // model indices.
    let loaded = ItemDatabase::load(&root).expect("load database");
    assert_eq!(loaded.total_count(), 310);
    assert_eq!(loaded.models().len(), 122);
    assert_eq!(loaded.find("apple").unwrap().model_index, Some(49));
    assert_eq!(
        loaded.find("mscroll_firefly").unwrap().model_index,
        Some(41)
    );

    // Line 202 anomaly is recovered and recorded.
    let firefly = db.find("mscroll_firefly").expect("mscroll_firefly");
    assert_eq!(firefly.line_number, 202);
    assert_eq!(firefly.token_count, 129);
    assert_eq!(firefly.raw_tokens.len(), 129);
    assert_eq!(
        firefly.anomaly,
        Some(ParseAnomaly::MissingToken {
            token_index: 28,
            field: "max_stack",
            inserted: "0"
        })
    );
    assert_eq!(firefly.bucket, BUCKET_GENERAL);
    assert_eq!(firefly.category, ItemCategory::General);
    assert_eq!(firefly.id, "mscroll_firefly");
    assert_eq!(firefly.class, ItemClass::PotionScrollBomb);
    assert_eq!(firefly.icon, "scrollblu");
    assert_eq!(firefly.model, "Scroll02");
    assert_eq!(firefly.identified_desc_key, "ad0012");
    assert_eq!(firefly.weight, 1);
    assert_eq!(firefly.value, 4);
    assert_eq!(firefly.max_stack, 0);
    assert_eq!(firefly.container_max_weight, 1);
    assert_eq!(firefly.capacity, 25);
    assert!(!firefly.is_container());
    assert_eq!(firefly.unknown_t121, 10);
    assert_eq!(firefly.unknown_t122, 1);
    assert_eq!(firefly.unknown_t126, 5);
    assert_eq!(firefly.unknown_t127, 0.0);
    assert_eq!(firefly.unknown_t128, 1.0);
    assert_eq!(firefly.effect_lists_raw, ["", "", ""]);

    // Specific retail records.
    let gold = db.find("gold").expect("gold");
    assert_eq!(gold.category, ItemCategory::General);
    assert_eq!(gold.icon, "GoldPile");
    assert_eq!(gold.model, "Bag01");
    assert_eq!(gold.identified_name_key, "na0105");
    assert_eq!(gold.identified_desc_key, "dei099");
    assert_eq!(gold.weight, 0);
    assert_eq!(gold.value, 1);
    assert_eq!(gold.max_stack, 255);
    assert!(gold.is_multiple());
    assert!(!gold.is_container());
    assert_eq!(gold.capacity, 25);
    assert_eq!(gold.unknown_t121, 9);
    assert_eq!(gold.masks, [0, 0, 0, 0]);

    let sack = db.find("sack").expect("sack");
    assert_eq!(sack.icon, "Sack");
    assert_eq!(sack.model, "lsack3");
    assert_eq!(sack.weight, 2);
    assert_eq!(sack.value, 5);
    assert_eq!(sack.max_stack, 1);
    assert!(sack.is_container());
    assert_eq!(sack.container_max_weight, 500);
    assert_eq!(sack.capacity, 25);
    assert_eq!(
        sack.flags.raw() & ItemFlags::CONTAINER,
        ItemFlags::CONTAINER
    );

    let ring_str = db.find("ring_str").expect("ring_str");
    assert_eq!(ring_str.category, ItemCategory::Armor);
    assert_eq!(ring_str.body_slot, BodySlotClass::Ring);
    assert_eq!(ring_str.body_slot.raw(), 1);
    assert_eq!(ring_str.armor_subtype, 0);
    assert_eq!(ring_str.armor_rating, 0);
    assert_eq!(ring_str.value, 200);
    assert_eq!(ring_str.icon, "ringstr");
    assert_eq!(ring_str.model, "Ring02");
    assert_eq!(ring_str.identified_name_key, "na0182");
    assert_eq!(ring_str.identified_desc_key, "de0118");
    assert_eq!(ring_str.unidentified_desc_key, "ude116");

    let knife = db.find("knife").expect("knife");
    assert_eq!(knife.bucket, BUCKET_WEAPON);
    assert_eq!(knife.category, ItemCategory::Weapon);
    assert_eq!(knife.class, ItemClass::MeleeWeapon);
    assert_eq!(knife.durability, 2800);
    assert_eq!(knife.weight, 5);
    assert_eq!(knife.value, 4);
    assert_eq!(knife.max_stack, 1);
    assert_eq!(knife.weapon_subtype(), Some(2));
    assert_eq!(knife.unknown_t126, 4);
    assert_eq!(knife.unknown_t127, 0.05);
    assert_eq!(knife.unknown_t128, 0.17);

    let bow = db.find("bow").expect("bow");
    assert_eq!(bow.class, ItemClass::Bow);
    assert_eq!(bow.ammo_class, 1);
    assert_eq!(bow.ammo_kind(), AmmoKind::Bow);
    assert_eq!(bow.weapon_subtype(), Some(5));
    assert_eq!(bow.durability, 2800);
    assert_eq!(bow.weight, 10);
    assert_eq!(bow.value, 45);
    assert_eq!(bow.unknown_t126, -1);
    assert_eq!(bow.unknown_t128, 0.49);

    let apple = db.find("apple").expect("apple");
    assert_eq!(apple.category, ItemCategory::General);
    assert_eq!(apple.class, ItemClass::FoodHerbMushroom);
    assert_eq!(apple.icon, "Apple");
    assert_eq!(apple.model, "Apple");
    assert_eq!(apple.weight, 1);
    assert_eq!(apple.value, 3);
    assert_eq!(apple.max_stack, 50);
    assert_eq!(apple.unknown_t35, 256);
    assert_eq!(apple.unknown_t121, 5);

    let wand = db.find("wand_fireball").expect("wand_fireball");
    assert_eq!(wand.class, ItemClass::KeyQuestWand);
    assert_eq!(wand.charges, 5);
    assert_eq!(wand.weight, 3);
    assert_eq!(wand.value, 2000);
    assert_eq!(wand.durability, 0);

    let soft_boots = db.find("ar_ltr_ft_soft").expect("ar_ltr_ft_soft");
    assert_eq!(soft_boots.category, ItemCategory::Armor);
    assert_eq!(soft_boots.icon, "lboots");
    assert_eq!(soft_boots.model, "lboot");
    assert_eq!(soft_boots.durability, 1200);
    assert_eq!(soft_boots.weight, 3);
    assert_eq!(soft_boots.value, 12);
    assert_eq!(soft_boots.body_slot, BodySlotClass::Boots);
    assert_eq!(soft_boots.body_slot.raw(), 5);
    assert_eq!(soft_boots.armor_subtype, 1);
    assert_eq!(soft_boots.armor_rating, 2);
    assert_eq!(soft_boots.armor_coeff, [1.0, 0.6, 0.2]);
    assert_eq!(soft_boots.unknown_t121, 1);

    let vambrace = db.find("ar_ltr_am_vamb").expect("ar_ltr_am_vamb");
    assert_eq!(vambrace.body_slot, BodySlotClass::Arms);
    assert_eq!(vambrace.armor_subtype, 6);
    assert_eq!(vambrace.armor_rating, 10);
    assert_eq!(vambrace.armor_coeff, [1.0, 0.7, 0.25]);
    assert_eq!(vambrace.icon, "cbraces");
    assert_eq!(vambrace.model, "larm");

    let merc_helm = db.find("ar_plt_hd_merc").expect("ar_plt_hd_merc");
    assert_eq!(merc_helm.body_slot, BodySlotClass::Head);
    assert_eq!(merc_helm.armor_subtype, 4);
    assert_eq!(merc_helm.armor_rating, 100);
    assert_eq!(merc_helm.armor_coeff, [1.0, 0.7, 0.3]);
    assert_eq!(merc_helm.durability, 8000);
    assert_eq!(merc_helm.weight, 20);
    assert_eq!(merc_helm.value, 200);

    let diingot = db.find("no_such_item");
    assert!(diingot.is_none());
    let diingot = db.find("diingot").expect("diingot");
    assert_eq!(diingot.max_stack, 10);
    assert_eq!(diingot.weight, 5);
    assert_eq!(diingot.value, 16);
    assert_eq!(diingot.unknown_t121, 6);

    // Every object ID is reachable case-insensitively and definition refs match
    // bucket/index positions.
    for def in db.all_defs() {
        assert_eq!(
            db.find(&def.id.to_ascii_uppercase()).unwrap().def_ref(),
            def.def_ref()
        );
        assert_eq!(db.require(def.def_ref()).unwrap().id, def.id);
    }

    // Confirm the retail file really has 310 non-empty lines and line 202 is
    // the only non-130-token line.
    let text = fs::read_to_string(&obj_path).expect("read obj.dat");
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert_eq!(lines.len(), 310);
    let non_standard: Vec<(usize, usize)> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let count = line.split_whitespace().count();
            (count != 130).then_some((index + 1, count))
        })
        .collect();
    assert_eq!(non_standard, vec![(202, 129)]);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn inventory_real_script_awardob_item_ids_resolve() {
    let db = ItemDatabase::load(game_root()).expect("load database");
    let script_ids = [
        "bloodmaster",
        "hammer",
        "bolt",
        "sl_arrow",
        "ap_arrow",
        "ex_arrow",
        "ar_plt_hd_merc",
        "ar_chn_hd_coif",
        "ar_chn_am_slev",
        "ar_ltr_hn_stud",
        "ar_plt_ft_thar",
        "ar_chn_ft_boot",
        "ar_ltr_ft_run",
        "ar_chn_lg_pant",
        "ar_chn_bd_vest",
        "ar_ltr_bd_sala",
        "ar_chn_cl_kngt",
        "ar_ltr_cl_qult",
        "sack",
        "ring_str",
        "ring_hlth",
        "ring_mind",
        "ptn_mana_g",
        "ptn_mana_m",
        "ptn_mana_l",
        "ptn_heal_g",
        "ptn_heal_m",
        "ptn_heal_l",
        "diingot",
        "flute",
        "casket",
        "cpassexcel",
        "hcpass",
        "rapier",
        "longsword",
        "mace",
        "spear",
        "firesword",
        "hexseekstaff",
    ];
    for id in script_ids {
        let def = db
            .find(id)
            .unwrap_or_else(|| panic!("script item ID {id} missing from obj.dat"));
        assert!(!def.id.is_empty());
        assert!(matches!(def.bucket, 1 | 5 | 6));
    }
    assert!(db.find("missing_script_item_id").is_none());
    // Case-insensitive resolution matches scripts using uppercase book IDs.
    assert!(db.find("TRINKETS_BOOK").is_some());
    assert!(db.find("hades_tome").is_some());
    assert_eq!(
        db.find("trinkets_book").unwrap().id.to_ascii_lowercase(),
        "trinkets_book"
    );
}
