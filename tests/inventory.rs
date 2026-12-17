//! Synthetic tests for the Phase 4.5 inventory and equipment module.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opensoulbringer::inventory::{
    AmmoKind, BUCKET_ARMOR, BUCKET_GENERAL, BUCKET_WEAPON, BodySlotClass, CommandHost,
    CommandOutcome, CommandProcessor, EQUIP_SLOT_ARMS, EQUIP_SLOT_BODY, EQUIP_SLOT_BOOTS,
    EQUIP_SLOT_CLOAK, EQUIP_SLOT_COUNT, EQUIP_SLOT_GLOVES, EQUIP_SLOT_HEAD, EQUIP_SLOT_LEGS,
    EQUIP_SLOT_OFFHAND, EQUIP_SLOT_RING_1, EQUIP_SLOT_RING_2, Equipment, Inventory, InventoryError,
    IobjsTable, ItemCategory, ItemClass, ItemDatabase, ItemFlags, ItemId, ItemPool, MemoryHost,
    ParseAnomaly, Shop, equipment_slots_for_body_slot, gold_add, gold_sub, ring_stat_bonuses,
    scale_durability, tokenize_command_line,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct Spec {
    bucket: u8,
    id: String,
    icon: String,
    model: String,
    name_key: String,
    uname_key: String,
    desc_key: String,
    udesc_key: String,
    class: u16,
    durability: i32,
    weight: i32,
    value: i32,
    max_stack: u8,
    container: bool,
    container_max_weight: u16,
    capacity: u8,
    body_slot: u8,
    armor_subtype: u8,
    ammo_class: u16,
    unknown_t35: u16,
    armor_rating: i32,
    armor_coeff: [f32; 3],
    charges: u16,
    flag_t4: bool,
    flag_t5: bool,
    flag_t12: bool,
    flag_t13: bool,
    flag_t14: bool,
    flag_t15: bool,
    flag_t16: bool,
    subtype: u8,
    flag_t19: bool,
    flag_t20: bool,
    flag_t21: bool,
    flag_t22: bool,
    flag_t23: bool,
    flag_t24: bool,
    flag_t25: bool,
    mask_tokens: Option<Vec<u8>>,
    effects: [String; 3],
    t121: i32,
    t122: i32,
    t126: i32,
    t127: f32,
    t128: f32,
}

impl Spec {
    fn new(bucket: u8, id: &str) -> Self {
        Self {
            bucket,
            id: id.to_owned(),
            icon: format!("icon_{id}"),
            model: format!("model_{id}"),
            name_key: "na0001".to_owned(),
            uname_key: "ude999".to_owned(),
            desc_key: "dei001".to_owned(),
            udesc_key: "ude999".to_owned(),
            class: 0,
            durability: 0,
            weight: 1,
            value: 10,
            max_stack: 1,
            container: false,
            container_max_weight: 1,
            capacity: 25,
            body_slot: 0,
            armor_subtype: 0,
            ammo_class: 0,
            unknown_t35: 0,
            armor_rating: 0,
            armor_coeff: [0.0, 0.0, 0.0],
            charges: 0,
            flag_t4: false,
            flag_t5: false,
            flag_t12: false,
            flag_t13: false,
            flag_t14: false,
            flag_t15: false,
            flag_t16: false,
            subtype: 0,
            flag_t19: false,
            flag_t20: false,
            flag_t21: false,
            flag_t22: false,
            flag_t23: false,
            flag_t24: false,
            flag_t25: false,
            mask_tokens: None,
            effects: [String::new(), String::new(), String::new()],
            t121: 10,
            t122: 0,
            t126: 5,
            t127: 0.0,
            t128: 1.0,
        }
    }

    fn token_vec(&self) -> Vec<String> {
        let mut t: Vec<String> = Vec::with_capacity(130);
        t.push("START".to_owned());
        t.push(self.bucket.to_string());
        t.push(self.name_key.clone());
        t.push(self.uname_key.clone());
        t.push(bool_token(self.flag_t4));
        t.push(bool_token(self.flag_t5));
        t.push(self.class.to_string());
        t.push(self.id.clone());
        t.push(self.icon.clone());
        t.push(self.model.clone());
        t.push(self.desc_key.clone());
        t.push(self.udesc_key.clone());
        t.push(bool_token(self.flag_t12));
        t.push(bool_token(self.flag_t13));
        t.push(bool_token(self.flag_t14));
        t.push(bool_token(self.flag_t15));
        t.push(bool_token(self.flag_t16));
        t.push(self.subtype.to_string());
        t.push(self.durability.to_string());
        t.push(bool_token(self.flag_t19));
        t.push(bool_token(self.flag_t20));
        t.push(bool_token(self.flag_t21));
        t.push(bool_token(self.flag_t22));
        t.push(bool_token(self.flag_t23));
        t.push(bool_token(self.flag_t24));
        t.push(bool_token(self.flag_t25));
        t.push(self.weight.to_string());
        t.push(self.value.to_string());
        t.push(self.max_stack.to_string());
        t.push(bool_token(self.container));
        t.push(self.container_max_weight.to_string());
        t.push(self.capacity.to_string());
        t.push(self.body_slot.to_string());
        t.push(self.armor_subtype.to_string());
        t.push(self.ammo_class.to_string());
        t.push(self.unknown_t35.to_string());
        t.push(self.armor_rating.to_string());
        t.push(format!("{:.4}", self.armor_coeff[0]));
        t.push(format!("{:.4}", self.armor_coeff[1]));
        t.push(format!("{:.4}", self.armor_coeff[2]));
        t.push(self.charges.to_string());
        if let Some(mask_tokens) = &self.mask_tokens {
            assert_eq!(mask_tokens.len(), 80);
            for value in mask_tokens {
                t.push(value.to_string());
            }
        } else {
            for _ in 0..80 {
                t.push("0".to_owned());
            }
        }
        t.push(self.t121.to_string());
        t.push(self.t122.to_string());
        for effect in &self.effects {
            if effect.is_empty() {
                t.push(";".to_owned());
            } else {
                t.push(format!("{effect};"));
            }
        }
        t.push(self.t126.to_string());
        t.push(format!("{:.4}", self.t127));
        t.push(format!("{:.4}", self.t128));
        t.push("END".to_owned());
        t
    }

    fn line(&self) -> String {
        let tokens = self.token_vec();
        assert_eq!(tokens.len(), 130);
        tokens.join(" ")
    }
}

fn bool_token(value: bool) -> String {
    if value { "1" } else { "0" }.to_owned()
}

fn synthetic_db() -> ItemDatabase {
    let mut items = Vec::new();

    let mut gold = Spec::new(BUCKET_GENERAL, "gold");
    gold.icon = "GoldPile".to_owned();
    gold.model = "Bag01".to_owned();
    gold.weight = 0;
    gold.value = 1;
    gold.max_stack = 255;
    items.push(gold);

    let mut arrow = Spec::new(BUCKET_GENERAL, "arrow");
    arrow.icon = "Arrow".to_owned();
    arrow.model = "Arrow01".to_owned();
    arrow.weight = 2;
    arrow.value = 2;
    arrow.max_stack = 5;
    arrow.ammo_class = 3;
    items.push(arrow);

    let mut sword = Spec::new(BUCKET_WEAPON, "sword");
    sword.class = 3;
    sword.durability = 1000;
    sword.weight = 10;
    sword.value = 50;
    sword.icon = "Swrd".to_owned();
    sword.model = "Sword01".to_owned();
    items.push(sword);

    let mut knife = Spec::new(BUCKET_WEAPON, "knife");
    knife.class = 3;
    knife.durability = 2800;
    knife.weight = 5;
    knife.value = 4;
    knife.subtype = 2;
    knife.t126 = 4;
    knife.icon = "Knife".to_owned();
    knife.model = "Knife".to_owned();
    items.push(knife);

    let mut bow = Spec::new(BUCKET_WEAPON, "bow");
    bow.class = 5;
    bow.durability = 2800;
    bow.weight = 10;
    bow.value = 45;
    bow.ammo_class = 1;
    bow.subtype = 5;
    bow.t126 = -1;
    items.push(bow);

    let mut sack = Spec::new(BUCKET_GENERAL, "sack");
    sack.container = true;
    sack.container_max_weight = 500;
    sack.capacity = 25;
    sack.weight = 2;
    sack.value = 5;
    items.push(sack);

    let mut pouch = Spec::new(BUCKET_GENERAL, "pouch");
    pouch.container = true;
    pouch.container_max_weight = 50;
    pouch.capacity = 2;
    pouch.weight = 1;
    pouch.value = 3;
    items.push(pouch);

    let armor_specs = [
        ("cloak", 7u8, 0u8, 5, [0.1, 0.2, 0.3]),
        ("helm", 6, 4, 10, [1.0, 0.6, 0.2]),
        ("offhand", 2, 0, 3, [0.0, 0.0, 0.0]),
        ("armor", 8, 5, 20, [1.0, 0.7, 0.25]),
        ("legs", 9, 6, 4, [0.5, 0.4, 0.3]),
        ("arms", 10, 6, 6, [0.6, 0.5, 0.4]),
        ("gloves", 4, 1, 3, [0.3, 0.2, 0.1]),
        ("boots", 5, 1, 2, [1.0, 0.6, 0.2]),
        ("unused3", 3, 0, 1, [0.0, 0.0, 0.0]),
        ("weirdslot", 11, 0, 1, [0.0, 0.0, 0.0]),
    ];
    for (id, bodyslot, subtype, rating, coeff) in armor_specs {
        let mut spec = Spec::new(BUCKET_ARMOR, id);
        spec.durability = 1200;
        spec.body_slot = bodyslot;
        spec.armor_subtype = subtype;
        spec.armor_rating = rating;
        spec.armor_coeff = coeff;
        spec.weight = 3;
        spec.value = 12;
        items.push(spec);
    }

    for ring in [
        "ring_str",
        "ring_strb",
        "ring_spd",
        "ring_spdb",
        "ring_hlth",
        "ring_hlthb",
        "ring_mind",
        "ring_mindb",
    ] {
        let mut spec = Spec::new(BUCKET_ARMOR, ring);
        spec.body_slot = 1;
        spec.value = 200;
        items.push(spec);
    }

    let mut apple = Spec::new(BUCKET_GENERAL, "apple");
    apple.class = 2;
    apple.durability = 100;
    apple.weight = 1;
    apple.value = 3;
    apple.max_stack = 50;
    apple.unknown_t35 = 256;
    apple.model = "Apple".to_owned();
    items.push(apple);

    let mut wand = Spec::new(BUCKET_GENERAL, "wand");
    wand.class = 1;
    wand.weight = 3;
    wand.value = 2000;
    wand.charges = 5;
    items.push(wand);

    let mut book = Spec::new(BUCKET_GENERAL, "book");
    book.flag_t5 = true;
    book.flag_t19 = true;
    items.push(book);

    let mut effect_item = Spec::new(BUCKET_GENERAL, "effect_item");
    effect_item.effects = ["1,2".to_owned(), "3".to_owned(), String::new()];
    effect_item.t121 = 42;
    effect_item.t122 = -7;
    effect_item.t126 = 9;
    effect_item.t127 = 0.25;
    effect_item.t128 = 1.5;
    items.push(effect_item);

    let mut mask_item = Spec::new(BUCKET_GENERAL, "mask_item");
    let mut mask_tokens = vec![0u8; 80];
    // bit 0: masks 0 and 2 = 1; bit 1: masks 1 and 3 = 1; bit 19: mask 2 = 1.
    mask_tokens[0] = 1;
    mask_tokens[2] = 1;
    mask_tokens[5] = 1;
    mask_tokens[7] = 1;
    mask_tokens[19 * 4 + 2] = 1;
    mask_item.flag_t4 = true;
    mask_item.flag_t12 = true;
    mask_item.flag_t13 = true;
    mask_item.flag_t14 = true;
    mask_item.flag_t15 = false;
    mask_item.flag_t16 = true;
    mask_item.subtype = 3;
    mask_item.mask_tokens = Some(mask_tokens);
    items.push(mask_item);

    let text = items.iter().map(Spec::line).collect::<Vec<_>>().join("\n");
    ItemDatabase::parse_obj_str(&text).expect("synthetic obj.dat parses")
}

fn new_pool_item(
    db: &ItemDatabase,
    pool: &mut ItemPool,
    object_id: &str,
    name: &str,
    count: u16,
) -> ItemId {
    let id = pool
        .create_from_def_with_count(db, db.resolve_ref(object_id).unwrap(), name, 100, count)
        .unwrap();
    id
}

fn setup_processor<'a>(
    db: &'a ItemDatabase,
    pool: &'a mut ItemPool,
    host: &'a mut MemoryHost,
) -> CommandProcessor<'a> {
    CommandProcessor::new(db, pool, host)
}

#[test]
fn inventory_obj_parser_reads_all_fields_masks_effects_and_anomaly() {
    let db = synthetic_db();
    assert_eq!(db.total_count(), 30);
    assert_eq!(db.defs(BUCKET_GENERAL).len(), 9);
    assert_eq!(db.defs(BUCKET_WEAPON).len(), 3);
    assert_eq!(db.defs(BUCKET_ARMOR).len(), 18);
    assert!(!db.defs(2).iter().next().is_some());

    let knife = db.find("KNIFE").unwrap();
    assert_eq!(knife.id, "knife");
    assert_eq!(knife.bucket, BUCKET_WEAPON);
    assert_eq!(knife.category, ItemCategory::Weapon);
    assert_eq!(knife.class, ItemClass::MeleeWeapon);
    assert_eq!(knife.durability, 2800);
    assert_eq!(knife.weight, 5);
    assert_eq!(knife.value, 4);
    assert_eq!(knife.max_stack, 1);
    assert_eq!(knife.body_slot, BodySlotClass::None);
    assert_eq!(knife.weapon_subtype(), Some(2));
    assert_eq!(knife.unknown_t126, 4);
    assert_eq!(knife.icon, "Knife");
    assert_eq!(knife.model, "Knife");
    assert_eq!(knife.identified_name_key, "na0001");
    assert_eq!(knife.unidentified_name_key, "ude999");
    assert_eq!(knife.identified_desc_key, "dei001");
    assert_eq!(knife.unidentified_desc_key, "ude999");
    assert_eq!(knife.line_number, 4);
    assert_eq!(knife.token_count, 130);
    assert_eq!(knife.raw_tokens.len(), 130);
    assert!(knife.anomaly.is_none());
    assert_eq!(knife.model_index, None);

    let bow = db.find("bow").unwrap();
    assert_eq!(bow.class, ItemClass::Bow);
    assert_eq!(bow.ammo_class, 1);
    assert_eq!(bow.ammo_kind(), AmmoKind::Bow);
    assert_eq!(bow.weapon_subtype(), Some(5));
    assert_eq!(bow.unknown_t126, -1);
    assert_eq!(bow.cursor_sound(), Some(0x1C6));

    let sack = db.find("sack").unwrap();
    assert!(sack.is_container());
    assert!(!sack.is_multiple());
    assert_eq!(sack.container_max_weight, 500);
    assert_eq!(sack.capacity, 25);
    assert_eq!(
        sack.flags.raw() & ItemFlags::CONTAINER,
        ItemFlags::CONTAINER
    );

    let boots = db.find("boots").unwrap();
    assert_eq!(boots.category, ItemCategory::Armor);
    assert_eq!(boots.body_slot, BodySlotClass::Boots);
    assert_eq!(boots.body_slot.raw(), 5);
    assert_eq!(boots.armor_subtype, 1);
    assert_eq!(boots.armor_rating, 2);
    assert_eq!(boots.armor_coeff, [1.0, 0.6, 0.2]);
    assert_eq!(boots.durability, 1200);

    let apple = db.find("apple").unwrap();
    assert_eq!(apple.class, ItemClass::FoodHerbMushroom);
    assert_eq!(apple.unknown_t35, 256);
    assert_eq!(apple.max_stack, 50);
    assert!(apple.is_multiple());
    assert_eq!(apple.cursor_sound(), Some(0x1C1));

    let book = db.find("BOOK").unwrap();
    assert!(book.auto_identified());
    assert!(book.flags.has(ItemFlags::BIT_T19));
    assert_eq!(book.cursor_sound(), None);

    let wand = db.find("wand").unwrap();
    assert_eq!(wand.charges, 5);
    assert_eq!(wand.class, ItemClass::KeyQuestWand);
    assert_eq!(wand.cursor_sound(), Some(0x1C3));

    let effect = db.find("effect_item").unwrap();
    assert_eq!(
        effect.effect_lists_raw,
        ["1,2".to_owned(), "3".to_owned(), String::new()]
    );
    assert_eq!(effect.effect_values, [vec![1, 2], vec![3], vec![]]);
    assert_eq!(effect.effect_counts, [2, 1, 0]);
    assert_eq!(effect.unknown_t121, 42);
    assert_eq!(effect.unknown_t122, -7);
    assert_eq!(effect.unknown_t126, 9);
    assert_eq!(effect.unknown_t127, 0.25);
    assert_eq!(effect.unknown_t128, 1.5);

    let mask_item = db.find("mask_item").unwrap();
    assert_eq!(mask_item.masks[0], 1 << 0);
    assert_eq!(mask_item.masks[1], 1 << 1);
    assert_eq!(mask_item.masks[2], (1 << 0) | (1 << 19));
    assert_eq!(mask_item.masks[3], 1 << 1);
    assert!(mask_item.flags.has(ItemFlags::BIT_T4));
    assert!(mask_item.flags.has(ItemFlags::BIT_T12));
    assert!(mask_item.flags.has(ItemFlags::BIT_T13));
    assert!(mask_item.flags.has(ItemFlags::BIT_T14));
    assert!(!mask_item.flags.has(ItemFlags::BIT_T15));
    assert!(mask_item.flags.has(ItemFlags::BIT_T16));
    assert_eq!(mask_item.weapon_subtype(), Some(3));

    // Known 129-token anomaly: remove token 28 (max stack).
    let mut firefly = Spec::new(BUCKET_GENERAL, "mscroll_firefly");
    firefly.class = 4;
    firefly.weight = 1;
    firefly.value = 4;
    firefly.icon = "scrollblu".to_owned();
    firefly.model = "Scroll02".to_owned();
    let mut tokens = firefly.token_vec();
    tokens.remove(28);
    assert_eq!(tokens.len(), 129);
    let text = tokens.join(" ");
    let anomaly_db = ItemDatabase::parse_obj_str(&text).expect("129-token line parses");
    let parsed = anomaly_db.find("mscroll_firefly").unwrap();
    assert_eq!(parsed.token_count, 129);
    assert_eq!(parsed.raw_tokens.len(), 129);
    assert_eq!(
        parsed.anomaly,
        Some(ParseAnomaly::MissingToken {
            token_index: 28,
            field: "max_stack",
            inserted: "0"
        })
    );
    assert_eq!(parsed.weight, 1);
    assert_eq!(parsed.value, 4);
    assert_eq!(parsed.max_stack, 0);
    assert_eq!(parsed.container_max_weight, 1);
    assert_eq!(parsed.capacity, 25);
    assert_eq!(parsed.unknown_t121, 10);
    assert_eq!(parsed.unknown_t126, 5);
    assert_eq!(parsed.unknown_t127, 0.0);
    assert_eq!(parsed.unknown_t128, 1.0);
}

#[test]
fn inventory_iobjs_parser_and_database_load_attach_model_indices() {
    let iobjs = IobjsTable::parse_text(
        "iobjs.dat",
        "MODELS=3\r\nApple.ob\r\nScroll02.ob\r\nSword01.ob\r\n",
    )
    .unwrap();
    assert_eq!(iobjs.len(), 3);
    assert_eq!(iobjs.models(), &["Apple.ob", "Scroll02.ob", "Sword01.ob"]);
    assert_eq!(iobjs.find_model_index("apple"), Some(0));
    assert_eq!(iobjs.find_model_index("APPLE.OB"), Some(0));
    assert_eq!(iobjs.find_model_index("Scroll02"), Some(1));
    assert_eq!(iobjs.find_model_index("missing"), None);

    assert!(IobjsTable::parse_text("x", "MODELS=2\nApple.ob\n").is_err());
    assert!(IobjsTable::parse_text("x", "WRONG=1\nApple.ob\n").is_err());

    let unique = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!(
        "opensoulbringer_inventory_fixture_{}_{}",
        std::process::id(),
        unique
    ));
    let data_dir: PathBuf = root.join("data");
    fs::create_dir_all(&data_dir).unwrap();
    let mut apple = Spec::new(BUCKET_GENERAL, "apple");
    apple.model = "Apple".to_owned();
    let mut sword = Spec::new(BUCKET_WEAPON, "sword");
    sword.model = "Sword01".to_owned();
    fs::write(
        data_dir.join("obj.dat"),
        format!("{}\r\n{}\r\n", apple.line(), sword.line()),
    )
    .unwrap();
    fs::write(
        data_dir.join("iobjs.dat"),
        "MODELS=2\r\nApple.ob\r\nSword01.ob\r\n",
    )
    .unwrap();

    let db = ItemDatabase::load(&root).unwrap();
    assert_eq!(db.total_count(), 2);
    assert_eq!(db.models().len(), 2);
    assert_eq!(db.find("apple").unwrap().model_index, Some(0));
    assert_eq!(db.find("sword").unwrap().model_index, Some(1));
    assert_eq!(db.bucket_counts()[1], 1);
    assert_eq!(db.bucket_counts()[5], 1);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn inventory_container_stack_merge_split_delete_and_nesting() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut inv = Inventory::new(6);

    let a1 = new_pool_item(&db, &mut pool, "arrow", "arrows", 3);
    let out = inv.add_item(&mut pool, &db, a1).unwrap();
    assert_eq!(out.placed, vec![(a1, 0)]);
    assert!(out.merged.is_empty());
    assert_eq!(pool.get(a1).unwrap().slot_index, 0);

    let a2 = new_pool_item(&db, &mut pool, "arrow", "arrows", 4);
    let out = inv.add_item(&mut pool, &db, a2).unwrap();
    assert_eq!(out.merged, vec![(a1, 2)]);
    assert_eq!(out.placed, vec![(a2, 1)]);
    assert_eq!(pool.get(a1).unwrap().stack_count, 5);
    assert_eq!(pool.get(a2).unwrap().stack_count, 2);
    assert_eq!(pool.get(a2).unwrap().slot_index, 1);

    let a3 = new_pool_item(&db, &mut pool, "arrow", "arrows", 1);
    let out = inv.add_item(&mut pool, &db, a3).unwrap();
    assert!(out.placed.is_empty());
    assert!(out.incoming_deleted);
    assert!(pool.get(a3).unwrap().is_deleted());
    assert_eq!(pool.get(a2).unwrap().stack_count, 3);
    assert!(matches!(
        pool.get_mut(a3),
        Err(InventoryError::DeletedItem { .. })
    ));
    assert!(matches!(
        pool.get_active(a3),
        Err(InventoryError::DeletedItem { .. })
    ));

    // Non-stackable items never merge.
    let s1 = new_pool_item(&db, &mut pool, "sword", "sword1", 1);
    let s2 = new_pool_item(&db, &mut pool, "sword", "sword2", 1);
    inv.add_item(&mut pool, &db, s1).unwrap();
    let out = inv.add_item(&mut pool, &db, s2).unwrap();
    assert_eq!(out.placed, vec![(s2, 3)]);
    assert!(out.merged.is_empty());

    // Overflow splitting into max-stack chunks.
    let mut split_inv = Inventory::new(4);
    let stack = new_pool_item(&db, &mut pool, "arrow", "big", 12);
    let out = split_inv.add_item(&mut pool, &db, stack).unwrap();
    assert_eq!(out.placed.len(), 3);
    assert_eq!(
        out.placed
            .iter()
            .map(|(id, slot)| (pool.get(*id).unwrap().stack_count, *slot))
            .collect::<Vec<_>>(),
        vec![(5, 0), (5, 1), (2, 2)]
    );

    // Configurable capacity rejects overflow before mutating.
    let mut small = Inventory::new(1);
    let base = new_pool_item(&db, &mut pool, "arrow", "base", 5);
    small.add_item(&mut pool, &db, base).unwrap();
    let over = new_pool_item(&db, &mut pool, "arrow", "over", 6);
    let err = small.add_item(&mut pool, &db, over).unwrap_err();
    assert_eq!(err, InventoryError::InventoryFull { capacity: 1 });
    assert_eq!(pool.get(base).unwrap().stack_count, 5);
    assert_eq!(pool.get(over).unwrap().stack_count, 6);
    assert!(!pool.get(over).unwrap().is_deleted());
    assert_eq!(small.len(), 1);

    // Nested container fallback when top-level is full.
    let mut nested_top = Inventory::new(1);
    let sack = new_pool_item(&db, &mut pool, "sack", "bag", 1);
    nested_top.add_item(&mut pool, &db, sack).unwrap();
    let nested_arrow = new_pool_item(&db, &mut pool, "arrow", "nested", 2);
    nested_top.add_item(&mut pool, &db, nested_arrow).unwrap();
    let sack_children = pool.get(sack).unwrap().children.clone();
    assert_eq!(sack_children.slot(0).unwrap(), Some(nested_arrow));
    assert_eq!(pool.get(nested_arrow).unwrap().slot_index, 0);
    assert_eq!(nested_top.count_item(&pool, &db, "arrow").unwrap(), 0);
    assert_eq!(
        nested_top
            .count_item_recursive(&pool, &db, "arrow")
            .unwrap(),
        2
    );
    assert_eq!(
        nested_top
            .find_by_id_recursive(&pool, &db, "arrow")
            .unwrap(),
        Some(nested_arrow)
    );

    // Find/count/remove operations.
    assert_eq!(inv.find_by_id(&pool, &db, "ARROW").unwrap(), Some(a1));
    assert_eq!(inv.count_item(&pool, &db, "arrow").unwrap(), 8);
    assert_eq!(inv.total_weight(&pool, &db).unwrap(), 16 + 20);
    assert!(inv.fits_weight(&pool, &db, 36).unwrap());
    assert!(!inv.fits_weight(&pool, &db, 35).unwrap());
    assert_eq!(inv.remove_item(&mut pool, s1).unwrap(), s1);
    assert_eq!(pool.get(s1).unwrap().slot_index, 0);
    assert_eq!(inv.slot(2).unwrap(), None);
    assert!(matches!(
        inv.remove_at(&mut pool, 99),
        Err(InventoryError::BadSlot { slot: 99, .. })
    ));
    assert!(matches!(
        inv.remove_item(&mut pool, s1),
        Err(InventoryError::ItemNotInInventory { .. })
    ));

    // Split stack and invalid splits.
    let split_inv_slot = inv.slot_of(a1).unwrap();
    assert_eq!(split_inv_slot, 0);
    let new_id = inv.split_stack(&mut pool, &db, a1, 2).unwrap();
    assert_eq!(pool.get(a1).unwrap().stack_count, 3);
    assert_eq!(pool.get(new_id).unwrap().stack_count, 2);
    assert_eq!(
        pool.get(new_id).unwrap().def_ref,
        db.resolve_ref("arrow").unwrap()
    );
    assert_eq!(inv.slot_of(new_id), Some(2));
    assert_eq!(pool.get(new_id).unwrap().slot_index, 2);
    assert!(matches!(
        inv.split_stack(&mut pool, &db, a1, 0),
        Err(InventoryError::InvalidSplit { .. })
    ));
    assert!(matches!(
        inv.split_stack(&mut pool, &db, a1, 3),
        Err(InventoryError::InvalidSplit { .. })
    ));
    let mut full_for_split = Inventory::new(1);
    let s = new_pool_item(&db, &mut pool, "arrow", "s", 4);
    full_for_split.add_item(&mut pool, &db, s).unwrap();
    assert!(matches!(
        full_for_split.split_stack(&mut pool, &db, s, 2),
        Err(InventoryError::InventoryFull { capacity: 1 })
    ));
    assert_eq!(pool.get(s).unwrap().stack_count, 4);

    // Deletion with and without a unit limit, including nested containers.
    let mut del_inv = Inventory::new(4);
    let d1 = new_pool_item(&db, &mut pool, "arrow", "d1", 5);
    let d2 = new_pool_item(&db, &mut pool, "arrow", "d2", 5);
    let sword = new_pool_item(&db, &mut pool, "sword", "keep", 1);
    let bag = new_pool_item(&db, &mut pool, "sack", "bag", 1);
    let child_arrow = new_pool_item(&db, &mut pool, "arrow", "child", 4);
    {
        let mut children =
            std::mem::replace(&mut pool.get_mut(bag).unwrap().children, Inventory::new(0));
        children.add_item(&mut pool, &db, child_arrow).unwrap();
        pool.get_mut(bag).unwrap().children = children;
    }
    del_inv.add_item(&mut pool, &db, d1).unwrap();
    del_inv.add_item(&mut pool, &db, d2).unwrap();
    del_inv.add_item(&mut pool, &db, sword).unwrap();
    del_inv.add_item(&mut pool, &db, bag).unwrap();

    let out = del_inv
        .delete_with_id(&mut pool, &db, "arrow", None)
        .unwrap();
    assert_eq!(out.removed_items, 3);
    assert_eq!(out.units, 14);
    assert_eq!(out.remaining, 0);
    assert!(pool.get(d1).unwrap().is_deleted());
    assert!(pool.get(d2).unwrap().is_deleted());
    assert!(!pool.get(sword).unwrap().is_deleted());
    assert!(!pool.get(bag).unwrap().is_deleted());
    assert!(pool.get(child_arrow).unwrap().is_deleted());

    let partial = new_pool_item(&db, &mut pool, "arrow", "partial", 5);
    let mut partial_inv = Inventory::new(1);
    partial_inv.add_item(&mut pool, &db, partial).unwrap();
    let out = partial_inv
        .delete_with_id(&mut pool, &db, "arrow", Some(3))
        .unwrap();
    assert_eq!(out.removed_items, 0);
    assert_eq!(out.units, 3);
    assert_eq!(out.remaining, 0);
    assert_eq!(pool.get(partial).unwrap().stack_count, 2);
    let out = partial_inv
        .delete_with_id(&mut pool, &db, "arrow", Some(5))
        .unwrap();
    assert_eq!(out.removed_items, 1);
    assert_eq!(out.units, 2);
    assert_eq!(out.remaining, 3);
    assert!(pool.get(partial).unwrap().is_deleted());
}

#[test]
fn inventory_container_recursive_delete_and_remove_work_through_child_containers() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut inv = Inventory::new(2);
    let bag = new_pool_item(&db, &mut pool, "sack", "bag", 1);
    inv.add_item(&mut pool, &db, bag).unwrap();

    // Put an arrow into the bag using a direct child add via a temporary holder.
    let arrow = new_pool_item(&db, &mut pool, "arrow", "nested", 3);
    let mut bag_inventory =
        std::mem::replace(&mut pool.get_mut(bag).unwrap().children, Inventory::new(0));
    bag_inventory.add_item(&mut pool, &db, arrow).unwrap();
    pool.get_mut(bag).unwrap().children = bag_inventory;

    assert_eq!(inv.count_item_recursive(&pool, &db, "arrow").unwrap(), 3);
    assert_eq!(inv.remove_item_recursive(&mut pool, arrow).unwrap(), arrow);
    assert_eq!(pool.get(arrow).unwrap().slot_index, 0);
    assert_eq!(inv.find_by_id_recursive(&pool, &db, "arrow").unwrap(), None);

    let arrow2 = new_pool_item(&db, &mut pool, "arrow", "nested2", 4);
    let mut bag_inventory =
        std::mem::replace(&mut pool.get_mut(bag).unwrap().children, Inventory::new(0));
    bag_inventory.add_item(&mut pool, &db, arrow2).unwrap();
    pool.get_mut(bag).unwrap().children = bag_inventory;

    let out = inv.delete_with_id(&mut pool, &db, "arrow", None).unwrap();
    assert_eq!(out.removed_items, 1);
    assert_eq!(out.units, 4);
    assert!(pool.get(arrow2).unwrap().is_deleted());

    // Identify recursively through the child container too.
    let arrow3 = new_pool_item(&db, &mut pool, "arrow", "nested3", 1);
    let mut bag_inventory =
        std::mem::replace(&mut pool.get_mut(bag).unwrap().children, Inventory::new(0));
    bag_inventory.add_item(&mut pool, &db, arrow3).unwrap();
    pool.get_mut(bag).unwrap().children = bag_inventory;
    let count = inv.identify_with_id(&mut pool, &db, "arrow").unwrap();
    assert_eq!(count, 1);
    assert!(pool.get(arrow3).unwrap().is_identified_flag());

    let examined = inv
        .mark_examined_by_id(&mut pool, &db, "arrow", true)
        .unwrap();
    assert_eq!(examined, 0);
    let examined_bag = inv
        .mark_examined_by_id(&mut pool, &db, "sack", true)
        .unwrap();
    assert_eq!(examined_bag, 1);
    assert!(pool.get(bag).unwrap().is_examined());
}

#[test]
fn inventory_equipment_mapping_swaps_ring_bonuses_and_combat_lookup() {
    let mapping = [
        ("cloak", EQUIP_SLOT_CLOAK),
        ("helm", EQUIP_SLOT_HEAD),
        ("offhand", EQUIP_SLOT_OFFHAND),
        ("armor", EQUIP_SLOT_BODY),
        ("legs", EQUIP_SLOT_LEGS),
        ("arms", EQUIP_SLOT_ARMS),
        ("gloves", EQUIP_SLOT_GLOVES),
        ("boots", EQUIP_SLOT_BOOTS),
    ];
    for (id, slot) in mapping {
        assert_eq!(
            equipment_slots_for_body_slot(match id {
                "cloak" => 7,
                "helm" => 6,
                "offhand" => 2,
                "armor" => 8,
                "legs" => 9,
                "arms" => 10,
                "gloves" => 4,
                "boots" => 5,
                _ => unreachable!(),
            }),
            &[slot]
        );
        let db = synthetic_db();
        let mut pool = ItemPool::new();
        let item = new_pool_item(&db, &mut pool, id, "eq", 1);
        let mut equipment = Equipment::new();
        let outcome = equipment.equip(&pool, &db, item).unwrap();
        assert_eq!(outcome.slot, slot);
        assert_eq!(outcome.displaced, None);
        assert_eq!(equipment.slot(slot).unwrap(), Some(item));
    }
    assert_eq!(equipment_slots_for_body_slot(1), &[9, 10]);
    assert!(equipment_slots_for_body_slot(0).is_empty());
    assert!(equipment_slots_for_body_slot(3).is_empty());
    assert!(equipment_slots_for_body_slot(11).is_empty());

    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut equipment = Equipment::new();
    let sword = new_pool_item(&db, &mut pool, "sword", "s", 1);
    let unused3 = new_pool_item(&db, &mut pool, "unused3", "u", 1);
    let weird = new_pool_item(&db, &mut pool, "weirdslot", "w", 1);
    assert!(matches!(
        equipment.equip(&pool, &db, sword),
        Err(InventoryError::NotEquippable { body_slot: 0, .. })
    ));
    assert!(matches!(
        equipment.equip(&pool, &db, unused3),
        Err(InventoryError::NotEquippable { body_slot: 3, .. })
    ));
    assert!(matches!(
        equipment.equip(&pool, &db, weird),
        Err(InventoryError::NotEquippable { body_slot: 11, .. })
    ));

    let boots1 = new_pool_item(&db, &mut pool, "boots", "b1", 1);
    let boots2 = new_pool_item(&db, &mut pool, "boots", "b2", 1);
    let first = equipment.equip(&pool, &db, boots1).unwrap();
    assert_eq!(first.slot, EQUIP_SLOT_BOOTS);
    let second = equipment.equip(&pool, &db, boots2).unwrap();
    assert_eq!(second.slot, EQUIP_SLOT_BOOTS);
    assert_eq!(second.displaced, Some(boots1));
    assert_eq!(equipment.slot(EQUIP_SLOT_BOOTS).unwrap(), Some(boots2));
    let same = equipment.equip(&pool, &db, boots2).unwrap();
    assert_eq!(same.displaced, None);

    let ring1 = new_pool_item(&db, &mut pool, "ring_str", "r1", 1);
    let ring2 = new_pool_item(&db, &mut pool, "ring_spd", "r2", 1);
    let ring3 = new_pool_item(&db, &mut pool, "ring_hlth", "r3", 1);
    assert_eq!(
        equipment.equip(&pool, &db, ring1).unwrap().slot,
        EQUIP_SLOT_RING_1
    );
    assert_eq!(
        equipment.equip(&pool, &db, ring2).unwrap().slot,
        EQUIP_SLOT_RING_2
    );
    let swap = equipment.equip(&pool, &db, ring3).unwrap();
    assert_eq!(swap.slot, EQUIP_SLOT_RING_1);
    assert_eq!(swap.displaced, Some(ring1));
    assert_eq!(equipment.slot(EQUIP_SLOT_RING_1).unwrap(), Some(ring3));

    assert_eq!(equipment.unequip(EQUIP_SLOT_RING_1).unwrap(), Some(ring3));
    assert_eq!(equipment.unequip(EQUIP_SLOT_RING_1).unwrap(), None);
    assert!(matches!(
        equipment.unequip(EQUIP_SLOT_COUNT),
        Err(InventoryError::InvalidEquipmentSlot { .. })
    ));
    assert!(equipment.unequip_item(ring2));
    assert!(!equipment.unequip_item(ring2));
    assert_eq!(equipment.slot(EQUIP_SLOT_RING_2).unwrap(), None);

    // Hand pointers and predicate semantics.
    equipment.equip(&pool, &db, boots2).unwrap();
    equipment.make_held(Some(sword));
    assert_eq!(equipment.held(), Some(sword));
    assert!(!equipment.is_equipped(&pool, &db, "sword").unwrap());
    assert!(equipment.is_equipped(&pool, &db, "boots").unwrap());
    equipment.sync_equipped_mirror();
    assert_eq!(equipment.equipped_mirror(), Some(sword));
    assert!(equipment.is_equipped(&pool, &db, "sword").unwrap());
    equipment.clear_equipped_mirror();
    assert!(!equipment.is_equipped(&pool, &db, "sword").unwrap());
    equipment.set_left_hand(Some(ghost_item(99)));
    assert_eq!(equipment.hand_or_left(12), None);
    assert_eq!(equipment.hand_or_left(1), Some(ghost_item(99)));
    equipment.clear_left_hand();
    assert_eq!(equipment.left_hand(), None);
    equipment.set_left_hand(Some(sword));
    assert!(!equipment.is_equipped(&pool, &db, "sword").unwrap());
    equipment.clear_item_references(sword);
    assert_eq!(equipment.left_hand(), None);
    assert_eq!(equipment.held(), None);

    // Armor and ring bonuses.
    let mut gear = Equipment::new();
    let helm = new_pool_item(&db, &mut pool, "helm", "h", 1);
    let armor = new_pool_item(&db, &mut pool, "armor", "a", 1);
    gear.equip(&pool, &db, helm).unwrap();
    gear.equip(&pool, &db, armor).unwrap();
    let bonuses = gear.bonuses(&pool, &db).unwrap();
    assert_eq!(bonuses.armor_rating, 30);
    assert_eq!(bonuses.armor_pieces, 2);
    assert_eq!(bonuses.armor_coefficients, [2.0, 1.3, 0.45]);
    assert_eq!(bonuses.stats.strength, 0);

    let ring_cases = [
        ("ring_str", 5, 0, 0, 0, 0, 0),
        ("ring_strb", 10, 0, 0, 0, 0, 0),
        ("ring_spd", 0, 5, 0, 0, 0, 0),
        ("ring_spdb", 0, 10, 0, 0, 0, 0),
        ("ring_hlth", 0, 0, 5, 0, -50, 0),
        ("ring_hlthb", 0, 0, 10, 0, -100, 0),
        ("ring_mind", 0, 0, 0, 10, 0, -50),
        ("ring_mindb", 0, 0, 0, 5, 0, -50),
    ];
    for (id, strength, speed, health, mind, ui_health, ui_mind) in ring_cases {
        let expected = ring_stat_bonuses(id);
        assert_eq!(expected.strength, strength);
        assert_eq!(expected.speed, speed);
        assert_eq!(expected.health, health);
        assert_eq!(expected.mind, mind);
        assert_eq!(expected.ui_health, ui_health);
        assert_eq!(expected.ui_mind, ui_mind);
        let mut ring_gear = Equipment::new();
        let ring = new_pool_item(&db, &mut pool, id, id, 1);
        ring_gear.equip(&pool, &db, ring).unwrap();
        let bonuses = ring_gear.bonuses(&pool, &db).unwrap();
        assert_eq!(bonuses.stats, expected);
        assert_eq!(bonuses.armor_rating, 0);
        assert_eq!(bonuses.armor_pieces, 0);
    }

    let r_str = new_pool_item(&db, &mut pool, "ring_str", "rs", 1);
    let r_mind = new_pool_item(&db, &mut pool, "ring_mind", "rm", 1);
    let mut two_rings = Equipment::new();
    two_rings.equip(&pool, &db, r_str).unwrap();
    two_rings.equip(&pool, &db, r_mind).unwrap();
    let bonuses = two_rings.bonuses(&pool, &db).unwrap();
    assert_eq!(bonuses.stats.strength, 5);
    assert_eq!(bonuses.stats.mind, 10);
    assert_eq!(bonuses.stats.ui_mind, -50);
    two_rings.unequip(EQUIP_SLOT_RING_1).unwrap();
    let bonuses = two_rings.bonuses(&pool, &db).unwrap();
    assert_eq!(bonuses.stats.strength, 0);
    assert_eq!(bonuses.stats.mind, 10);

    let combat = gear.combat_lookup(&pool, &db).unwrap();
    assert_eq!(combat.armor_rating, 30);
    assert_eq!(combat.held, None);
    assert_eq!(combat.slots[EQUIP_SLOT_HEAD], Some(helm));

    // Identify/examine flag helpers.
    let book_item = new_pool_item(&db, &mut pool, "book", "b", 1);
    let sword_item = new_pool_item(&db, &mut pool, "sword", "s", 1);
    let book_def = db.find("book").unwrap();
    let sword_def = db.find("sword").unwrap();
    assert!(!pool.get(book_item).unwrap().is_identified_flag());
    assert!(
        pool.get(book_item)
            .unwrap()
            .is_identified_effective(book_def, false)
    );
    assert!(
        !pool
            .get(sword_item)
            .unwrap()
            .is_identified_effective(sword_def, false)
    );
    assert!(
        pool.get(sword_item)
            .unwrap()
            .is_identified_effective(sword_def, true)
    );
    let examined_count =
        opensoulbringer::inventory::mark_definition_examined(&mut pool, &db, "sword", true)
            .unwrap();
    assert_eq!(examined_count, 2);
    assert!(pool.get(sword_item).unwrap().is_examined());
    pool.get_mut(sword_item).unwrap().tag = "demo".to_owned();
    assert!(gear.is_examined(&pool, &db, "sword", "demo").unwrap());
}

fn ghost_item(index: u32) -> ItemId {
    ItemId(index)
}

#[test]
fn inventory_character_gold_durability_and_commands() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut host = MemoryHost::new("demo");
    let player = host.add_character("P");
    let _npc = host.add_character("NPC");
    host.add_shop("HAMM_SHOP");
    let _other_shop = host.add_shop("ELRI_SHOP");

    assert_eq!(player, 0);
    assert_eq!(host.player_index(), Some(0));
    assert!(host.is_player(0));

    // Gold helpers directly.
    let mut gold = 7;
    assert_eq!(gold_add(&mut gold, 10), 17);
    assert_eq!(gold_sub(&mut gold, 20), 17u32.wrapping_sub(20));
    assert_eq!(scale_durability(1200, 100), 1200);
    assert_eq!(scale_durability(1200, 50), 600);
    assert_eq!(scale_durability(1200, 90), 1080);
    assert_eq!(scale_durability(0, 100), 0);

    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Gold+ P 100")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::GoldChanged {
            character: 0,
            old: 0,
            new: 100
        }
    );
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Gold- P 30")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::GoldChanged {
            character: 0,
            old: 100,
            new: 70
        }
    );
    let processor = setup_processor(&db, &mut pool, &mut host);
    // Re-borrow through a short-lived processor for predicates.
    drop(processor);
    assert!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("AFFORD-70")
            .unwrap()
    );
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("AFFORD-71")
            .unwrap()
    );
    assert!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("AFFORD-0")
            .unwrap()
    );

    // AwardOb 3-arg form, quoted names, and count loop.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb P sword \"Magic Vambrace\"")
        .unwrap();
    let sword_id = match outcome {
        CommandOutcome::Award {
            character,
            item: Some(item),
            awarded_count,
            gold_gained,
            ..
        } => {
            assert_eq!(character, 0);
            assert_eq!(awarded_count, 1);
            assert_eq!(gold_gained, 0);
            item
        }
        other => panic!("unexpected outcome {other:?}"),
    };
    {
        let sword = pool.get(sword_id).unwrap();
        assert_eq!(sword.name, "Magic Vambrace");
        assert_eq!(sword.tag, "new");
        assert!(sword.flags.is_created());
        assert!(!sword.flags.is_identified());
        assert_eq!(sword.durability, 1000);
        assert_eq!(sword.slot_index, 0);
        assert_eq!(sword.stack_count, 1);
    }

    let tokens = tokenize_command_line("AwardOb P sword \"Magic Vambrace\" 2");
    assert_eq!(tokens, vec!["AwardOb", "P", "sword", "Magic Vambrace", "2"]);
    assert_eq!(host.characters[0].inventory.backpack.len(), 1);

    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command(&tokens)
        .unwrap();
    assert!(matches!(
        outcome,
        CommandOutcome::Award {
            awarded_count: 2,
            ..
        }
    ));
    assert_eq!(host.characters[0].inventory.backpack.len(), 3);

    // Stacking count form fills max-stack chunks (5 + 5 + 2 = 12).
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb P arrow \"Arrows\" 12")
        .unwrap();
    assert!(matches!(
        outcome,
        CommandOutcome::Award {
            awarded_count: 12,
            ..
        }
    ));
    let back = &host.characters[0].inventory.backpack;
    assert_eq!(back.count_item(&pool, &db, "arrow").unwrap(), 12);
    let arrow_ids: Vec<ItemId> = back
        .slots()
        .iter()
        .flatten()
        .copied()
        .filter(|id| pool.get(*id).unwrap().def_ref == db.resolve_ref("arrow").unwrap())
        .collect();
    assert_eq!(
        arrow_ids
            .iter()
            .map(|id| pool.get(*id).unwrap().stack_count)
            .collect::<Vec<_>>(),
        vec![5, 5, 2]
    );

    // Gold awards convert directly and mark the incoming instance deleted.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb P gold \"dosh\" 3")
        .unwrap();
    match outcome {
        CommandOutcome::Award {
            gold_gained,
            item: Some(item),
            ..
        } => {
            assert_eq!(gold_gained, 3);
            assert!(pool.get(item).unwrap().is_deleted());
        }
        other => panic!("unexpected outcome {other:?}"),
    }
    assert_eq!(host.characters[0].inventory.gold, 73);
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb P gold \"dosh\" 2")
        .unwrap();
    assert!(matches!(
        outcome,
        CommandOutcome::Award { gold_gained: 2, .. }
    ));
    assert_eq!(host.characters[0].inventory.gold, 75);
    assert_eq!(
        host.characters[0]
            .inventory
            .backpack
            .count_item(&pool, &db, "gold")
            .unwrap(),
        0
    );

    // Award container child conversion for the player.
    let bag_item = new_pool_item(&db, &mut pool, "sack", "gold-bag", 1);
    let gold_child = new_pool_item(&db, &mut pool, "gold", "gold", 7);
    {
        let mut children = std::mem::replace(
            &mut pool.get_mut(bag_item).unwrap().children,
            Inventory::new(0),
        );
        children.add_item(&mut pool, &db, gold_child).unwrap();
        pool.get_mut(bag_item).unwrap().children = children;
    }
    let old_gold = host.characters[0].inventory.gold;
    let outcome = host.characters[0]
        .inventory
        .award_to_backpack(&mut pool, &db, bag_item, true)
        .unwrap();
    assert_eq!(outcome.gold_gained, 7);
    assert_eq!(host.characters[0].inventory.gold, old_gold + 7);
    assert!(pool.get(gold_child).unwrap().is_deleted());
    assert_eq!(pool.get(bag_item).unwrap().children.slot(0).unwrap(), None);
    assert!(host.characters[0].inventory.backpack.contains(bag_item));

    // Container award in backpack.
    let named_bag = new_pool_item(&db, &mut pool, "sack", "freebag", 1);
    host.characters[0]
        .inventory
        .backpack
        .add_item(&mut pool, &db, named_bag)
        .unwrap();
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardObjToContainerInBackpack apple \"freebie\" 4 P sack \"freebag\"")
        .unwrap();
    assert!(matches!(outcome, CommandOutcome::ContainerAward { .. }));
    let children = pool.get(named_bag).unwrap().children.clone();
    let child_id = children.slot(0).unwrap().unwrap();
    let child = pool.get(child_id).unwrap();
    assert_eq!(child.name, "freebie");
    assert_eq!(child.stack_count, 4);
    assert_eq!(child.slot_index, 0);
    assert_eq!(host.characters[0].inventory.equipment, Equipment::new());

    // Container award in world with condition percent.
    let world_bag = new_pool_item(&db, &mut pool, "sack", "worldbag", 1);
    pool.get_mut(world_bag).unwrap().tag = "demo".to_owned();
    host.add_world_item(world_bag);
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line(
            "AwardObjToContainerInWorld apple \"world apple\" 2 sack \"worldbag\" 50",
        )
        .unwrap();
    assert!(matches!(outcome, CommandOutcome::ContainerAward { .. }));
    let world_child = pool
        .get(world_bag)
        .unwrap()
        .children
        .slot(0)
        .unwrap()
        .unwrap();
    assert_eq!(pool.get(world_child).unwrap().stack_count, 2);
    assert_eq!(pool.get(world_child).unwrap().durability, 50);

    // MakeHeld, GetOutHeldOb anomaly, left-hand commands.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("MakeHeld P sword")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Held {
            character: 0,
            item: Some(sword_id)
        }
    );
    assert_eq!(
        host.characters[0].inventory.equipment.held(),
        Some(sword_id)
    );
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("GetOutHeldOb P")
        .unwrap();
    assert!(matches!(outcome, CommandOutcome::NoOp { .. }));
    assert_eq!(
        host.characters[0].inventory.equipment.held(),
        Some(sword_id)
    );
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("SetObjInLeftHand P sword")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::LeftHand {
            character: 0,
            item: Some(sword_id)
        }
    );
    assert_eq!(
        host.characters[0].inventory.equipment.left_hand(),
        Some(sword_id)
    );
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("SetNoObjInLeftHand P")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::LeftHand {
            character: 0,
            item: None
        }
    );
    assert_eq!(host.characters[0].inventory.equipment.left_hand(), None);

    // Identify and IdentifyObject.
    let ring = new_pool_item(&db, &mut pool, "ring_str", "r", 1);
    host.characters[0]
        .inventory
        .backpack
        .add_item(&mut pool, &db, ring)
        .unwrap();
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Identify ring_str")
        .unwrap();
    assert_eq!(outcome, CommandOutcome::Identified { count: 1 });
    assert!(pool.get(ring).unwrap().is_identified_flag());

    let world_apple = new_pool_item(&db, &mut pool, "apple", "apple", 1);
    pool.get_mut(world_apple).unwrap().tag = "demo".to_owned();
    pool.get_mut(world_apple).unwrap().set_identified(false);
    host.add_world_item(world_apple);
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("IdentifyObject apple")
        .unwrap();
    assert_eq!(outcome, CommandOutcome::Identified { count: 1 });
    assert!(pool.get(world_apple).unwrap().is_identified_flag());

    // Durability damage scaling.
    let boots = new_pool_item(&db, &mut pool, "boots", "b", 1);
    host.characters[0]
        .inventory
        .backpack
        .add_item(&mut pool, &db, boots)
        .unwrap();
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DamageItemInBackpackWithID P boots 50")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Damaged {
            item: boots,
            durability: 600
        }
    );
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DamageItemInBackpackWithID P boots 10")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Damaged {
            item: boots,
            durability: 60
        }
    );
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DamageItemInBackpackWithID P wand 10")
        .unwrap();
    assert!(matches!(outcome, CommandOutcome::NoOp { .. }));

    // Equip predicates (slot and mirror only).
    let mut equipment = Equipment::new();
    let equip_boots = new_pool_item(&db, &mut pool, "boots", "eq-boots", 1);
    let equip_sword = new_pool_item(&db, &mut pool, "sword", "eq-sword", 1);
    equipment.equip(&pool, &db, equip_boots).unwrap();
    equipment.make_held(Some(equip_sword));
    host.characters[0].inventory.equipment = equipment;
    assert!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEQUIPED-P-boots")
            .unwrap()
    );
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEQUIPED-P-sword")
            .unwrap()
    );
    host.characters[0]
        .inventory
        .equipment
        .sync_equipped_mirror();
    assert!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEQUIPED-P-sword")
            .unwrap()
    );
    host.characters[0]
        .inventory
        .equipment
        .clear_equipped_mirror();
    host.characters[0]
        .inventory
        .equipment
        .set_left_hand(Some(equip_sword));
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEQUIPED-P-sword")
            .unwrap()
    );
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEQUIPED-UNKNOWN-boots")
            .unwrap()
    );

    // Examine flag predicate checks the pool name/tag and bit 0x08.
    let examined_item = new_pool_item(&db, &mut pool, "apple", "demo", 1);
    pool.get_mut(examined_item).unwrap().set_examined(true);
    assert!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEXAMINED-apple")
            .unwrap()
    );
    pool.get_mut(examined_item).unwrap().name = "other".to_owned();
    pool.get_mut(examined_item).unwrap().tag = "other".to_owned();
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISEXAMINED-apple")
            .unwrap()
    );

    // LooseOb removes from backpack, clears references, and sends to the host.
    let loose = new_pool_item(&db, &mut pool, "knife", "loose", 1);
    host.characters[0]
        .inventory
        .backpack
        .add_item(&mut pool, &db, loose)
        .unwrap();
    host.characters[0]
        .inventory
        .equipment
        .make_held(Some(loose));
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("LooseOb P knife")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Loose {
            character: 0,
            item: loose
        }
    );
    assert!(!host.characters[0].inventory.backpack.contains(loose));
    assert_eq!(host.characters[0].inventory.equipment.held(), None);
    assert!(host.world_items.contains(&loose));
    assert_eq!(pool.get(loose).unwrap().tag, "demo");

    // DeleteObjectsInBackpackWithID count and whole-stack forms, case variants.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb NPC arrow \"del\" 5")
        .unwrap();
    assert!(matches!(
        outcome,
        CommandOutcome::Award {
            awarded_count: 5,
            ..
        }
    ));
    let del_a = host.characters[1]
        .inventory
        .backpack
        .find_by_id(&pool, &db, "arrow")
        .unwrap()
        .unwrap();
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DeleteObjectsInBackPackWithID NPC arrow 3")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Deleted {
            removed_items: 0,
            units: 3,
            remaining: 0
        }
    );
    assert_eq!(pool.get(del_a).unwrap().stack_count, 2);
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DeleteObjectsinBackpackWithID NPC arrow")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Deleted {
            removed_items: 1,
            units: 2,
            remaining: 0
        }
    );
    assert!(pool.get(del_a).unwrap().is_deleted());
    let _ = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb NPC sword \"s1\"")
        .unwrap();
    let _ = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("AwardOb NPC sword \"s2\"")
        .unwrap();
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DeleteObjectInBackpackWithIDAndDebstr NPC sword debug")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::Deleted {
            removed_items: 2,
            units: 2,
            remaining: 0
        }
    );

    // World deletion marks deleted and rewrites name.
    let world_del = new_pool_item(&db, &mut pool, "apple", "to-delete", 1);
    pool.get_mut(world_del).unwrap().tag = "demo".to_owned();
    host.add_world_item(world_del);
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DeleteObjectsInWorldWithID apple")
        .unwrap();
    assert_eq!(outcome, CommandOutcome::WorldDeleted { count: 2 });
    assert!(pool.get(world_del).unwrap().is_deleted());
    assert!(pool.get(world_apple).unwrap().is_deleted());
    assert_eq!(pool.get(world_del).unwrap().name, "Someone");
    let no_match = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DeleteObjectInWorldWithIDAndDebstr apple debug")
        .unwrap();
    assert_eq!(no_match, CommandOutcome::WorldDeleted { count: 0 });

    // Charge use is the only verified item-use behavior.
    let wand = new_pool_item(&db, &mut pool, "wand", "w", 1);
    host.characters[0]
        .inventory
        .backpack
        .add_item(&mut pool, &db, wand)
        .unwrap();
    assert_eq!(pool.get(wand).unwrap().charges, 5);
    let consumed = host.characters[0]
        .inventory
        .consume_backpack_charge(&mut pool, &db, "wand")
        .unwrap();
    assert_eq!(consumed, Some(true));
    assert_eq!(pool.get(wand).unwrap().charges, 4);
    pool.get_mut(wand).unwrap().charges = 0;
    let consumed = host.characters[0]
        .inventory
        .consume_backpack_charge(&mut pool, &db, "wand")
        .unwrap();
    assert_eq!(consumed, Some(false));
}

#[test]
fn inventory_shop_stock_restock_delstock_and_predicates() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut host = MemoryHost::new("demo");
    host.add_character("P");
    host.add_shop("HAMM_SHOP");
    let shop_index = 0usize;
    assert_eq!(host.shops[shop_index].id, "HAMM_SHOP");
    assert_eq!(host.shops[shop_index].stock_count(), 0);

    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Stock HAMM_SHOP sword 2")
        .unwrap();
    let stock_id = match outcome {
        CommandOutcome::Stocked { shop, item } => {
            assert_eq!(shop, "HAMM_SHOP");
            let inst = pool.get(item).unwrap();
            assert_eq!(inst.name, "err");
            assert_eq!(inst.tag, "new");
            assert_eq!(inst.stack_count, 2);
            assert!(inst.flags.is_identified());
            item
        }
        other => panic!("unexpected outcome {other:?}"),
    };
    assert_eq!(host.shops[0].stock(), &[stock_id]);
    assert_eq!(host.shops[0].stock_count(), 1);
    assert_eq!(
        host.shops[0].stock_pool_indices(),
        vec![stock_id.index() as i32]
    );
    assert_eq!(host.shops[0].base_value(&db, "sword").unwrap(), 50);
    assert_eq!(host.shops[0].price_factors(), (2.0 / 3.0, 1.0));
    assert!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISINSHOP-HAMM_SHOP-sword")
            .unwrap()
    );
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISINSHOP-HAMM_SHOP-apple")
            .unwrap()
    );
    assert!(
        !setup_processor(&db, &mut pool, &mut host)
            .handle_predicate("ISINSHOP-MISSING-sword")
            .unwrap()
    );

    // A second Stock call creates another entry, never merges.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Stock HAMM_SHOP sword 1")
        .unwrap();
    let second_stock = match outcome {
        CommandOutcome::Stocked { item, .. } => item,
        other => panic!("unexpected outcome {other:?}"),
    };
    assert_ne!(second_stock, stock_id);
    assert_eq!(host.shops[0].stock_count(), 2);
    assert_eq!(
        host.shops[0].stock_count_for_def(&pool, db.resolve_ref("sword").unwrap()),
        2
    );

    // DelStock removes one entry in first-match order and leaves the pool item.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DelStock HAMM_SHOP sword")
        .unwrap();
    assert_eq!(
        outcome,
        CommandOutcome::DelStocked {
            shop: "HAMM_SHOP".to_owned(),
            removed: Some(stock_id)
        }
    );
    assert_eq!(host.shops[0].stock(), &[second_stock]);
    assert!(pool.get(stock_id).unwrap().is_active());

    // Clear remaining stock then check Restock entry count semantics.
    let _ = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("DelStock HAMM_SHOP sword")
        .unwrap();
    assert_eq!(host.shops[0].stock_count(), 0);
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Restock HAMM_SHOP sword 3")
        .unwrap();
    let restocked = match outcome {
        CommandOutcome::Restocked {
            item: Some(item), ..
        } => item,
        other => panic!("unexpected outcome {other:?}"),
    };
    assert_eq!(pool.get(restocked).unwrap().stack_count, 3);
    // Literal Restock rule: existing entry count = 1, target = 3 creates a new
    // entry with count target - existing = 2.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Restock HAMM_SHOP sword 3")
        .unwrap();
    let second = match outcome {
        CommandOutcome::Restocked {
            item: Some(item), ..
        } => item,
        other => panic!("unexpected outcome {other:?}"),
    };
    assert_eq!(pool.get(second).unwrap().stack_count, 2);
    assert_eq!(host.shops[0].stock_count(), 2);
    // Existing entry count = 2, target = 4 -> new entry with count 2.
    let outcome = setup_processor(&db, &mut pool, &mut host)
        .handle_command_line("Restock HAMM_SHOP sword 4")
        .unwrap();
    let third = match outcome {
        CommandOutcome::Restocked {
            item: Some(item), ..
        } => item,
        other => panic!("unexpected outcome {other:?}"),
    };
    assert_eq!(pool.get(third).unwrap().stack_count, 2);
    assert_eq!(host.shops[0].stock_count(), 3);
    let first = host.shops[0].stock()[0];
    assert_eq!(pool.get(first).unwrap().stack_count, 3);
    assert_eq!(pool.get(second).unwrap().stack_count, 2);
    assert_eq!(pool.get(third).unwrap().stack_count, 2);

    // Shop restore and save-facing indices.
    let mut restored = Shop::with_fields("TEST", 0x00FF, 0x1B, 0.5, 2.0);
    restored.restore_stock(vec![stock_id.index() as i32, -1, -1]);
    assert_eq!(restored.stock(), &[stock_id]);
    assert_eq!(restored.stock_pool_indices(), vec![stock_id.index() as i32]);
    assert_eq!(restored.price_factors(), (0.5, 2.0));

    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_command_line("Stock MISSING sword 1"),
        Err(InventoryError::UnknownShop { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_command_line("Stock HAMM_SHOP missing 1"),
        Err(InventoryError::UnknownDefinition { .. })
    ));
}

#[test]
fn inventory_snapshots_are_deterministic_and_pool_slots_reuse_deleted_slots() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut inv = Inventory::backpack();

    let sword = new_pool_item(&db, &mut pool, "sword", "s", 1);
    let a1 = new_pool_item(&db, &mut pool, "arrow", "a1", 5);
    let a2 = new_pool_item(&db, &mut pool, "arrow", "a2", 5);
    inv.add_item(&mut pool, &db, sword).unwrap();
    inv.add_item(&mut pool, &db, a1).unwrap();
    inv.add_item(&mut pool, &db, a2).unwrap();

    let snap1 = inv.snapshot(&pool, &db).unwrap();
    let snap2 = inv.snapshot(&pool, &db).unwrap();
    assert_eq!(snap1, snap2);
    assert_eq!(snap1.capacity, 25);
    assert_eq!(snap1.slots.len(), 25);
    assert_eq!(snap1.slots[0].as_ref().unwrap().object_id, "sword");
    assert_eq!(snap1.slots[1].as_ref().unwrap().object_id, "arrow");

    let pool_snap1 = pool.snapshot(&db).unwrap();
    let pool_snap2 = pool.snapshot(&db).unwrap();
    assert_eq!(pool_snap1, pool_snap2);
    assert_eq!(pool_snap1.slots.len(), 3);
    assert_eq!(pool_snap1.slots[0].as_ref().unwrap().stack_count, 1);
    assert_eq!(pool_snap1.slots[1].as_ref().unwrap().stack_count, 5);

    // Run the same operations on a fresh pair and compare snapshots.
    let run = || {
        let mut pool = ItemPool::new();
        let mut inv = Inventory::new(4);
        let s = new_pool_item(&db, &mut pool, "sword", "s", 1);
        let a = new_pool_item(&db, &mut pool, "arrow", "a", 7);
        inv.add_item(&mut pool, &db, s).unwrap();
        inv.add_item(&mut pool, &db, a).unwrap();
        inv.delete_with_id(&mut pool, &db, "arrow", Some(2))
            .unwrap();
        (
            inv.snapshot(&pool, &db).unwrap(),
            pool.snapshot(&db).unwrap(),
        )
    };
    assert_eq!(run(), run());

    // Deleted slot reuse keeps indices stable and high-water mark unchanged.
    assert_eq!(sword, ItemId(0));
    pool.mark_deleted(sword).unwrap();
    assert_eq!(pool.len(), 3);
    let replacement = new_pool_item(&db, &mut pool, "apple", "replacement", 1);
    assert_eq!(replacement, ItemId(0));
    assert_eq!(pool.len(), 3);
    assert_eq!(pool.get(replacement).unwrap().name, "replacement");
    assert!(pool.get(replacement).unwrap().is_active());
    assert_eq!(ItemId::from_save_index(-1), None);
    assert_eq!(ItemId::from_save_index(4), Some(ItemId(4)));
    assert_eq!(ItemId(4).save_index(), 4);

    // Extended raw save fields survive snapshot/restore.
    let raw_item = new_pool_item(&db, &mut pool, "book", "raw", 1);
    {
        let inst = pool.get_mut(raw_item).unwrap();
        inst.world_x = 0x1234;
        inst.world_z = 0x5678;
        inst.world_y = 0x9ABC;
        inst.padding_06 = 7;
        inst.cell_next = Some(ItemId(2));
        inst.raw_tail = [0xAA; 15];
        inst.model_index = Some(42);
        inst.flags = opensoulbringer::inventory::ItemInstanceFlags::from_raw(0x0B);
    }
    let snap = pool
        .get(raw_item)
        .unwrap()
        .snapshot(Some(raw_item.index()), &db)
        .unwrap();
    assert_eq!(snap.raw_u32_00_check(), 0x5678_1234);
    assert_eq!(snap.world_y, 0x9ABC);
    assert_eq!(snap.raw_tail, [0xAA; 15]);
    assert_eq!(snap.flags_raw, 0x0B);
    assert!(snap.identified);
    assert!(snap.examined);
    assert_eq!(snap.cell_next, Some(ItemId(2)));
}

trait SnapshotRawCheck {
    fn raw_u32_00_check(&self) -> u32;
}

impl SnapshotRawCheck for opensoulbringer::inventory::ItemSnapshot {
    fn raw_u32_00_check(&self) -> u32 {
        (self.world_x as u32) | ((self.world_z as u32) << 16)
    }
}

#[test]
fn inventory_error_cases_are_clear_and_non_panicking() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut inv = Inventory::new(1);

    assert!(matches!(
        db.resolve("does_not_exist"),
        Err(InventoryError::UnknownDefinition { .. })
    ));
    assert!(matches!(
        pool.get_mut(ItemId(99)),
        Err(InventoryError::UnknownItem { .. })
    ));
    assert!(matches!(
        pool.get_active(ItemId(99)),
        Err(InventoryError::UnknownItem { .. })
    ));
    assert!(matches!(
        inv.add_item(&mut pool, &db, ItemId(99)),
        Err(InventoryError::UnknownItem { .. })
    ));
    assert!(matches!(
        inv.remove_at(&mut pool, 5),
        Err(InventoryError::BadSlot { .. })
    ));
    assert!(matches!(inv.slot(5), Err(InventoryError::BadSlot { .. })));

    let a = new_pool_item(&db, &mut pool, "sword", "a", 1);
    let b = new_pool_item(&db, &mut pool, "sword", "b", 1);
    inv.add_item(&mut pool, &db, a).unwrap();
    assert!(matches!(
        inv.add_item(&mut pool, &db, b),
        Err(InventoryError::InventoryFull { capacity: 1 })
    ));
    assert_eq!(pool.get(b).unwrap().stack_count, 1);

    // Malformed obj.dat forms.
    assert!(ItemDatabase::parse_obj_str("").is_ok());
    let mut line = Spec::new(BUCKET_GENERAL, "x").token_vec();
    line.pop();
    line.pop();
    assert!(ItemDatabase::parse_obj_str(&line.join(" ")).is_err());

    let mut bad_number = Spec::new(BUCKET_GENERAL, "x").token_vec();
    bad_number[27] = "not_a_number".to_owned();
    assert!(ItemDatabase::parse_obj_str(&bad_number.join(" ")).is_err());

    let mut bad_float = Spec::new(BUCKET_GENERAL, "x").token_vec();
    bad_float[37] = "NaN".to_owned();
    assert!(ItemDatabase::parse_obj_str(&bad_float.join(" ")).is_err());

    let mut bad_start = Spec::new(BUCKET_GENERAL, "x").token_vec();
    bad_start[0] = "NOPE".to_owned();
    assert!(ItemDatabase::parse_obj_str(&bad_start.join(" ")).is_err());

    let mut bad_type = Spec::new(2, "x").token_vec();
    bad_type[1] = "2".to_owned();
    assert!(matches!(
        ItemDatabase::parse_obj_str(&bad_type.join(" ")),
        Err(InventoryError::UnsupportedItemType { .. })
    ));

    let mut bad_semi = Spec::new(BUCKET_GENERAL, "x").token_vec();
    bad_semi[123] = "0".to_owned();
    assert!(ItemDatabase::parse_obj_str(&bad_semi.join(" ")).is_err());

    let duplicate = format!(
        "{}\n{}",
        Spec::line(&Spec::new(BUCKET_GENERAL, "Dup")),
        Spec::line(&Spec::new(BUCKET_GENERAL, "dup"))
    );
    assert!(matches!(
        ItemDatabase::parse_obj_str(&duplicate),
        Err(InventoryError::DuplicateDefinition { .. })
    ));

    // Command errors.
    let mut host = MemoryHost::new("demo");
    host.add_character("P");
    host.add_shop("S");
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_command_line("Gold+ MISSING 1"),
        Err(InventoryError::UnknownCharacter { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_command_line("AwardOb P missing \"x\""),
        Err(InventoryError::UnknownDefinition { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_command_line("UnknownCommand x"),
        Err(InventoryError::UnsupportedCommand { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_predicate("UNKNOWN-P"),
        Err(InventoryError::UnsupportedPredicate { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_predicate("AFFORD-abc"),
        Err(InventoryError::InvalidArgument { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host).handle_command_line("AwardOb P sword"),
        Err(InventoryError::InvalidArgument { .. })
    ));
    assert!(matches!(
        setup_processor(&db, &mut pool, &mut host)
            .handle_command_line("AwardObjToContainerInBackpack apple \"x\" 1 P sack \"missing\""),
        Err(InventoryError::ContainerNotFound { .. })
    ));
}

#[test]
fn inventory_shop_pricing_formulas_durability_factors_and_clamps() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let sword = new_pool_item(&db, &mut pool, "sword", "s", 1);
    let knife = new_pool_item(&db, &mut pool, "knife", "k", 1);
    let boots = new_pool_item(&db, &mut pool, "boots", "b", 1);
    let sack = new_pool_item(&db, &mut pool, "sack", "bag", 1);
    let ring = new_pool_item(&db, &mut pool, "ring_str", "r", 1);

    let shop = Shop::new("HAMM_SHOP");
    assert_eq!(shop.price_factors().0, 2.0 / 3.0);
    assert_eq!(shop.price_factors().1, 1.0);
    assert!(!shop.free_repair());

    // Sell to shop (+0x24): floor(V/2) * (floor(d/D)+1) * F.
    pool.get_mut(sword).unwrap().durability = 1000;
    assert_eq!(shop.sell_price_for_item(&pool, &db, sword).unwrap(), 33);
    pool.get_mut(sword).unwrap().durability = 500;
    assert_eq!(shop.sell_price_for_item(&pool, &db, sword).unwrap(), 16);
    pool.get_mut(sword).unwrap().durability = 2000;
    assert_eq!(shop.sell_price_for_item(&pool, &db, sword).unwrap(), 50);
    // D == 0 ignores durability ratio: P = V * F.
    assert_eq!(shop.sell_price_for_item(&pool, &db, ring).unwrap(), 133);
    // Minimum clamp to 1.0 before truncation.
    pool.get_mut(knife).unwrap().durability = 0;
    assert_eq!(shop.sell_price_for_item(&pool, &db, knife).unwrap(), 1);

    // Buy from shop (+0x28): P = V * F with min clamp.
    assert_eq!(shop.buy_price(&db, "sword").unwrap(), 50);
    assert_eq!(shop.buy_price(&db, "ring_str").unwrap(), 200);
    let low_buy = Shop::with_fields("LOW_BUY", 0, 0, 2.0 / 3.0, 0.01);
    assert_eq!(low_buy.buy_price(&db, "sword").unwrap(), 1);
    let low_sell = Shop::with_fields("LOW_SELL", 0, 0, 0.01, 1.0);
    assert_eq!(low_sell.sell_price_for_item(&pool, &db, knife).unwrap(), 1);

    // Zero factor returns 0 (no minimum clamp) for sell/buy/repair.
    let zero = Shop::with_fields("ZERO", 0, 0, 0.0, 0.0);
    assert_eq!(zero.sell_price_for_item(&pool, &db, sword).unwrap(), 0);
    assert_eq!(zero.buy_price(&db, "sword").unwrap(), 0);
    assert_eq!(zero.repair_price_for_item(&pool, &db, boots).unwrap(), 0);

    // Repair (+0x28): P = V * 0.5 * F * ((D - d) / D), clamp min 1.0.
    pool.get_mut(boots).unwrap().durability = 600;
    assert_eq!(shop.repair_price_for_item(&pool, &db, boots).unwrap(), 3);
    pool.get_mut(boots).unwrap().durability = 1200;
    assert_eq!(shop.repair_price_for_item(&pool, &db, boots).unwrap(), 1);
    pool.get_mut(boots).unwrap().durability = 0;
    assert_eq!(shop.repair_price_for_item(&pool, &db, boots).unwrap(), 6);

    // CRUC_SHOP gives free repairs regardless of damage.
    let cruc = Shop::new("CRUC_SHOP");
    assert!(cruc.free_repair());
    pool.get_mut(boots).unwrap().durability = 600;
    assert_eq!(cruc.repair_price_for_item(&pool, &db, boots).unwrap(), 0);
    pool.get_mut(boots).unwrap().durability = 0;
    assert_eq!(cruc.repair_price_for_item(&pool, &db, boots).unwrap(), 0);

    // Identify: non-container V * 0.05 clamped to 1.0; containers return 0.
    assert_eq!(shop.identify_price_for_id(&db, "sword").unwrap(), 2);
    assert_eq!(shop.identify_price_for_id(&db, "knife").unwrap(), 1);
    assert_eq!(shop.identify_price_for_id(&db, "ring_str").unwrap(), 10);
    assert_eq!(shop.identify_price_for_id(&db, "sack").unwrap(), 0);
    assert_eq!(zero.identify_price_for_id(&db, "sword").unwrap(), 2);
    let _ = sack;
}

#[test]
fn inventory_container_weight_is_not_enforced() {
    let mut heavy = Spec::new(BUCKET_GENERAL, "heavy");
    heavy.weight = 100;
    let mut pouch = Spec::new(BUCKET_GENERAL, "pouch");
    pouch.container = true;
    pouch.container_max_weight = 50;
    pouch.capacity = 25;
    let db = ItemDatabase::parse_obj_str(&format!("{}\n{}", heavy.line(), pouch.line()))
        .expect("custom db parses");
    let pouch_def = db.find("pouch").expect("pouch");
    assert_eq!(pouch_def.container_max_weight, 50);

    let mut pool = ItemPool::new();
    let mut inv = Inventory::new(1);
    let pouch_id = new_pool_item(&db, &mut pool, "pouch", "bag", 1);
    inv.add_item(&mut pool, &db, pouch_id).unwrap();
    let first = new_pool_item(&db, &mut pool, "heavy", "anvil1", 1);
    inv.add_item(&mut pool, &db, first).unwrap();
    let second = new_pool_item(&db, &mut pool, "heavy", "anvil2", 1);
    // The nested container rejects nothing on weight: total weight 200 exceeds
    // the definition's container_max_weight 50.
    inv.add_item(&mut pool, &db, second).unwrap();
    assert_eq!(inv.count_item_recursive(&pool, &db, "heavy").unwrap(), 2);
    let children = pool.get(pouch_id).unwrap().children.clone();
    assert_eq!(children.len(), 2);
    assert_eq!(children.total_weight(&pool, &db).unwrap(), 200);
    assert!(!children.fits_weight(&pool, &db, 50).unwrap());
}

#[test]
fn inventory_item_use_action_mapping_matches_actions_dat_table() {
    use opensoulbringer::inventory::{
        ITEM_USE_ACTION_COUNT, ITEM_USE_OBJECT_IDS, action_id_for_object_id, item_use_spec,
        item_use_spec_for_object_id,
    };
    assert_eq!(ITEM_USE_ACTION_COUNT, 82);
    assert_eq!(ITEM_USE_OBJECT_IDS.len(), 82);
    for id in 0..82u8 {
        let spec = item_use_spec(id).expect("action exists");
        assert_eq!(spec.action_id, id);
        assert_eq!(spec.object_id, ITEM_USE_OBJECT_IDS[id as usize]);
    }
    assert_eq!(action_id_for_object_id("apple"), Some(0));
    assert_eq!(action_id_for_object_id("PTN_HEAL_F"), Some(9));
    assert_eq!(action_id_for_object_id("flute"), Some(60));
    assert_eq!(action_id_for_object_id("missing"), None);
    assert_eq!(item_use_spec_for_object_id("apple"), item_use_spec(0));

    let apple = item_use_spec(0).unwrap();
    assert_eq!(apple.hp_restore, 20);
    assert_eq!(apple.consume_units, 1);
    let ham = item_use_spec(4).unwrap();
    assert_eq!(ham.hp_restore, 100);
    let heal_f = item_use_spec(9).unwrap();
    assert_eq!(heal_f.hp_restore, 2250);
    assert_eq!(heal_f.timed_heal_effects, 4);
    assert_eq!(heal_f.timed_strength, 0.5);
    let mana_f = item_use_spec(13).unwrap();
    assert_eq!(mana_f.mana_restore, 2500);
    assert_eq!(mana_f.timed_mana_effects, 4);
    let haste = item_use_spec(14).unwrap();
    assert_eq!(haste.status_name, Some("haste"));
    assert_eq!(haste.status_duration_seconds, 1000.0);
    assert_eq!(haste.consume_units, 1);
    let poison = item_use_spec(18).unwrap();
    assert_eq!(poison.timed_status_effects, 2);
    assert_eq!(poison.poison_strength, Some(50.0));
    assert_eq!(item_use_spec(22).unwrap().bomb, Some("hurt_bomb"));
    assert_eq!(item_use_spec(25).unwrap().bomb, Some("skeleton_bomb"));
    assert_eq!(item_use_spec(31).unwrap().cures_affliction, true);
    assert_eq!(item_use_spec(36).unwrap().key_door, None);
    assert_eq!(item_use_spec(43).unwrap().key_door, None);
    assert_eq!(item_use_spec(32).unwrap().key_door, Some("nf_tdoor"));
    assert_eq!(item_use_spec(32).unwrap().consume_units, 0);
    let scroll = item_use_spec(45).unwrap();
    assert_eq!(scroll.spell, Some("banish"));
    assert_eq!(scroll.timed_status_effects, 1);
    assert_eq!(scroll.consume_units, 1);
    let wand = item_use_spec(55).unwrap();
    assert_eq!(wand.spell, Some("fireball"));
    assert!(wand.consume_wand_charge);
    assert_eq!(wand.consume_units, 0);
    assert_eq!(item_use_spec(60).unwrap().message, Some("BFLUTE1"));
    assert_eq!(item_use_spec(60).unwrap().consume_units, 0);
    let bheal = item_use_spec(68).unwrap();
    assert_eq!(bheal.hp_restore, 200);
    assert_eq!(bheal.timed_heal_effects, 3);
    assert_eq!(bheal.consume_units, 2);
    let acid = item_use_spec(76).unwrap();
    assert_eq!(acid.acid_damage, 50);
    assert_eq!(acid.consume_units, 1);
    let no_callback = item_use_spec(78).unwrap();
    assert_eq!(no_callback.consume_units, 0);
    assert_eq!(no_callback.hp_restore, 0);
}

#[test]
fn inventory_item_use_consumes_stack_or_wand_charge() {
    let db = synthetic_db();
    let mut pool = ItemPool::new();
    let mut inventory = opensoulbringer::inventory::CharacterInventory::new();

    let apples = pool
        .create_from_def_with_count(&db, db.resolve_ref("apple").unwrap(), "apples", 100, 3)
        .unwrap();
    inventory.backpack.add_item(&mut pool, &db, apples).unwrap();

    let outcome = inventory
        .use_backpack_item(&mut pool, &db, "apple")
        .unwrap()
        .expect("apple use");
    assert!(outcome.applied);
    assert_eq!(outcome.spec.action_id, 0);
    assert_eq!(outcome.spec.hp_restore, 20);
    assert_eq!(outcome.consumed_units, 1);
    assert!(!outcome.charge_consumed);
    assert_eq!(pool.get(apples).unwrap().stack_count, 2);

    let outcome = inventory
        .use_backpack_item(&mut pool, &db, "APPLE")
        .unwrap()
        .expect("case-insensitive second use");
    assert_eq!(outcome.consumed_units, 1);
    assert_eq!(pool.get(apples).unwrap().stack_count, 1);

    let outcome = inventory
        .use_backpack_item(&mut pool, &db, "apple")
        .unwrap()
        .expect("last apple");
    assert!(outcome.applied);
    assert_eq!(outcome.consumed_units, 1);
    assert!(pool.get(apples).unwrap().is_deleted());
    assert!(!inventory.backpack.contains(apples));
    assert_eq!(
        inventory.backpack.find_by_id(&pool, &db, "apple").unwrap(),
        None
    );
    assert_eq!(
        inventory
            .use_backpack_item(&mut pool, &db, "apple")
            .unwrap(),
        None
    );
    assert_eq!(
        inventory
            .use_backpack_item(&mut pool, &db, "not_an_item")
            .unwrap(),
        None
    );

    // Wand consumes one charge, keeps the stack unit, and an empty wand does
    // not apply the effect.
    let mut wand_spec = Spec::new(BUCKET_GENERAL, "wand_fireball");
    wand_spec.class = 1;
    wand_spec.charges = 5;
    wand_spec.value = 2000;
    let wand_db = ItemDatabase::parse_obj_str(&Spec::line(&wand_spec)).unwrap();
    let mut wand_pool = ItemPool::new();
    let mut wand_inventory = opensoulbringer::inventory::CharacterInventory::new();
    let wand = new_pool_item(&wand_db, &mut wand_pool, "wand_fireball", "wand", 1);
    wand_inventory
        .backpack
        .add_item(&mut wand_pool, &wand_db, wand)
        .unwrap();
    let outcome = wand_inventory
        .use_backpack_item(&mut wand_pool, &wand_db, "wand_fireball")
        .unwrap()
        .expect("wand use");
    assert!(outcome.applied);
    assert!(outcome.charge_consumed);
    assert_eq!(outcome.consumed_units, 0);
    assert_eq!(outcome.spec.spell, Some("fireball"));
    assert_eq!(wand_pool.get(wand).unwrap().charges, 4);
    assert!(wand_inventory.backpack.contains(wand));
    wand_pool.get_mut(wand).unwrap().charges = 0;
    let outcome = wand_inventory
        .use_backpack_item(&mut wand_pool, &wand_db, "wand_fireball")
        .unwrap()
        .expect("empty wand use");
    assert!(!outcome.applied);
    assert!(!outcome.charge_consumed);
    assert!(wand_inventory.backpack.contains(wand));
}
