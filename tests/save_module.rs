use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::save::{
    AdSection, AiSave, CameraSection, CharacterRecord, DoorComponent, DoorRecord, DoorState,
    EmRecord, EmSection, ImidTable, ItemRecord, L_RECORD_SIZE, LGroup, LRecord, LSection,
    LastTeleport, LinterSection, MAC_RECORDS_A, MAC_RECORDS_B, MAX_SCRIPT_FLAGS, MINE_RECORD_COUNT,
    MacSection, MainSave, MineSection, MiscSection, SAVE_DAT_SLOT_COUNT, SHOP_STOCK_CAPACITY,
    SLOT_EMPTY, SaveDat, SaveData, SaveError, SaveHeader, SavePaths, ScriptFlag, ScriptSave,
    ShopRecord, SlotRecord, main_save_path, read_main_save, read_save_dat, read_save_files,
    save_dat_path, slot_dir, slot_paths, write_save_files, write_save_with_slot_metadata,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-save-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample_main() -> MainSave {
    let mut main = MainSave::empty();
    main.header = SaveHeader::new("eriv", "east.map");
    main.last_teleport = LastTeleport::new(7, "ER_JETTY");
    main.release = opensoulbringer::save::ReleaseBlock::from_marker("*RELEASE*");

    let mut item0 = ItemRecord::new("erh1n3", "eriv");
    item0.x = 123;
    item0.height = 7;
    item0.y = 456;
    item0.pad_06 = 9;
    item0.model_index = 80;
    item0.charges = 2;
    item0.durability = 2800;
    item0.layer = 1;
    item0.placement_index = 198;
    item0.next = -1;
    item0.slot_index = 0;
    item0.flags = 3;
    item0.stack_count = 5;
    item0.children[0] = 1;
    item0.children[1] = 0;
    item0.child_count = 25;
    item0.tail[0] = 0x11;
    item0.tail[14] = 0x22;

    let mut item1 = ItemRecord::new("comoro-letter", "new");
    item1.x = 10;
    item1.y = 20;
    item1.model_index = 96;
    item1.layer = 0xFF;
    item1.placement_index = 0;
    item1.children = [0; 25];
    item1.stack_count = 1;
    main.items = vec![item0, item1];
    main.imid = ImidTable::new(2, 2, vec![0, 1, -1, 2]);

    let mut player = CharacterRecord::new("P");
    player.stats = [9, 9, 9, 9, 9, 9, 9, 9, 9, 9];
    player.hp = 100;
    player.max_hp = 100;
    player.secondary = [100, 100];
    player.ep = 42;
    player.flags = 0x101;
    player.field_3c = 5;
    player.profile_floats[0] = 0.5;
    player.profile_floats[24] = 0.25;
    player.gold = 7;
    player.field_a8 = 0;
    player.field_ac = 0x12C9_4C80;
    player.field_b0 = 0x12B7_0C34;
    player.stale_b4[0] = b'r';
    player.stale_b4[75] = b'g';
    player.inventory_refs[0] = 0;
    player.inventory_refs[1] = 1;
    player.inventory_refs[2] = -1;
    player.inventory_capacity = 25;
    player.stale_165[0] = 0xAA;
    player.held_refs = [1, 0, -1];
    player.equipment_refs[0] = 0;
    player.equipment_refs[18] = -1;
    player.sequence_id = 10_000;
    player.actor_tail = vec![1, 1, 0];
    player.actor_3c = 26_924;
    player.actor_40 = 0;

    let mut allis = CharacterRecord::new("ALLIS");
    allis.stats = [10, 10, 10, 10, 10, 9, 9, 9, 9, 9];
    allis.hp = 40;
    allis.max_hp = 40;
    allis.secondary = [1, 1];
    allis.sequence_id = 10_001;
    main.characters = vec![player, allis];

    let mut door0 = DoorRecord::new("dash_1", "ash");
    door0.state = DoorState::Closed;
    door0.component_slots = 2;
    door0.components[0] = DoorComponent {
        id: 321,
        pos_a: [0x6000, 0x400, 0x6800],
        pos_b: [0x2000, 0x400, 0x2800],
        angle_a: 1.5708,
        angle_b: 3.1416,
    };
    door0.components[1] = DoorComponent {
        id: 296,
        pos_a: [0x6000, 0x400, 0x6800],
        pos_b: [0x6000, 0x400, 0x6800],
        angle_a: 1.5708,
        angle_b: 1.5708,
    };
    door0.door_flags = 1;
    door0.pad_93 = 2;
    door0.speed = 0.03;
    door0.closed_ratio = 1.0;
    door0.reserved_bc = 3;
    door0.tail_pad = [4, 5, 6];

    let mut door1 = DoorRecord::new("dallis", "eriv");
    door1.state = DoorState::Open;
    door1.component_slots = 1;
    door1.components[0] = DoorComponent {
        id: 5,
        pos_a: [0x4000, 0x280, 0x6C00],
        pos_b: [0x4000, 0x280, 0x6800],
        angle_a: 0.0,
        angle_b: 1.0,
    };
    door1.speed = 0.003;
    door1.closed_ratio = 0.0;
    main.doors = vec![door0, door1];

    main.camera = CameraSection {
        triples: [
            [20102.0, 6512.0, 1340.0],
            [20102.0, 6512.0, 1340.0],
            [20102.0, 4464.0, 340.0],
            [20102.0, 4464.0, 340.0],
        ],
        tail: [9u8; 32],
    };

    let mut misc = MiscSection::default();
    misc.prefix = [1, 2, 3, 4, 5, 6];
    misc.field_06 = -1;
    misc.count1 = 2;
    misc.list1 = vec![1, 0, 0, 0, 2, 0, 0, 0];
    misc.clock = 0.01;
    misc.dwords_14 = [1, 2, 3, 4];
    misc.byte_26 = 1;
    misc.byte_27 = 1;
    misc.field_28 = 9;
    misc.count2 = 1;
    misc.list2 = vec![0xAA, 0xBB, 0xCC, 0xDD];
    misc.value_30 = 10_004;
    misc.count3 = 1;
    misc.list3 = vec![0x5A; 0x2AC];
    misc.tail = [1, 2, 3, 4, 5, 6, 7];
    main.misc = misc;

    let mut words = [0i32; 13];
    words[0] = 1;
    words[1] = 1366.0f32.to_bits() as i32;
    words[2] = 2662.0f32.to_bits() as i32;
    words[3] = 581.0f32.to_bits() as i32;
    words[4] = 1466.0f32.to_bits() as i32;
    words[5] = 2762.0f32.to_bits() as i32;
    words[6] = 621.0f32.to_bits() as i32;
    words[10] = 1;
    words[11] = 5;
    words[12] = 25;
    main.em = EmSection {
        records: vec![EmRecord { words }],
    };

    let mut raw0 = [0u8; L_RECORD_SIZE];
    raw0[0] = 0x41;
    raw0[L_RECORD_SIZE - 1] = 0x42;
    let raw1 = [0x55u8; L_RECORD_SIZE];
    main.l = LSection {
        groups: vec![
            LGroup {
                records: vec![LRecord { raw: raw0 }],
            },
            LGroup {
                records: vec![
                    LRecord { raw: raw1 },
                    LRecord {
                        raw: [0u8; L_RECORD_SIZE],
                    },
                ],
            },
        ],
    };

    let mut mac = MacSection::default();
    mac.records_a[0][0] = 0x41;
    mac.records_a[MAC_RECORDS_A - 1][0x207] = 0x42;
    mac.records_b[0][0] = 0x43;
    mac.records_b[MAC_RECORDS_B - 1][0x2AF] = 0x44;
    mac.trailing = [0x1234, 0x5678];
    main.mac = mac;

    let mut mine = MineSection::default();
    mine.records[0][0] = 1;
    mine.records[MINE_RECORD_COUNT - 1][0x17] = 2;
    mine.pairs = vec![(1, 2), (3, 4)];
    mine.final_word = 99;
    main.mine = mine;

    let mut buffer = vec![0u8; 4096];
    buffer[0] = 0xAA;
    buffer[255] = 0xBB;
    main.linter = LinterSection { count: 2, buffer };

    let mut shop0 = ShopRecord::new("HAMM_SHOP");
    shop0.field_20 = 0x7FFF;
    shop0.field_22 = 3;
    shop0.scalar_24 = 0.666_666_7;
    shop0.scalar_28 = 1.0;
    shop0.stock_refs = vec![0; SHOP_STOCK_CAPACITY];
    shop0.stock_refs[0] = 0;
    shop0.stock_refs[1] = 1;
    shop0.stock_refs[2] = -1;
    shop0.item_count = 2;
    shop0.tail_pad = [1, 2, 3, 4, 5, 6, 7, 8];
    let mut shop1 = ShopRecord::new("HEXK_SHOP");
    shop1.stock_refs[0] = 1;
    shop1.item_count = 1;
    main.shops = vec![shop0, shop1];

    main.ad = AdSection {
        refs: [0, 1, -1, 2, -1, -1, 3],
        raw: [5, 0, 6, 0, 7, 0, 8, 1],
    };
    main
}

fn sample_script() -> ScriptSave {
    let mut script = ScriptSave::empty();
    script.header.player_script = "PCstage1".to_owned();
    script.header.timer_deltas = [-1; 7];
    script.header.timer_atoms = [1; 6];
    script.header.set_current_script(Some("eriv.s"));
    script.flags = vec![
        ScriptFlag::new("gd_start", 0),
        ScriptFlag::new("hp_P", 100),
        ScriptFlag::new("xp_TEST", -5),
    ];
    script.script_files = vec!["common.s".to_owned(), "eriv.s".to_owned()];
    script
}

fn sample_bundle(slot: i32) -> SaveData {
    SaveData::new(slot, sample_main(), sample_script(), AiSave::minimal())
}

#[test]
fn save_bundle_round_trips_through_files_and_saves_slot_metadata() {
    let temp = TempDir::new("bundle");
    let data_root = temp.path().join("data");
    fs::create_dir_all(&data_root).expect("create data dir");

    let bundle = sample_bundle(1);
    let paths = write_save_with_slot_metadata(&data_root, &bundle, "Hero", 12, 0x1122_3344)
        .expect("write save with metadata");
    assert_eq!(
        paths.main,
        data_root.join("save").join("save1").join("s_main.sav")
    );
    assert!(paths.main.is_file());
    assert!(paths.script.is_file());
    assert!(paths.ai.is_file());

    let read_back = read_save_files(&data_root, 1).expect("read save files");
    assert_eq!(read_back, bundle);
    assert_eq!(read_back.main.characters[0].name, "P");
    assert_eq!(read_back.main.characters[1].name, "ALLIS");
    assert_eq!(read_back.main.items.len(), 2);
    assert_eq!(read_back.main.doors.len(), 2);
    assert_eq!(read_back.main.characters[0].inventory_refs[0], 0);
    assert_eq!(read_back.main.characters[0].held_refs, [1, 0, -1]);
    assert_eq!(read_back.main.imid.cell(0, 0), Some(0));
    assert_eq!(read_back.main.imid.cell(0, 1), Some(-1));
    assert_eq!(read_back.main.doors[0].components[0].id, 321);
    assert_eq!(
        read_back.main.doors[0].components[0]
            .interpolate_fixed(0.0)
            .0,
        [0x2000, 0x400, 0x2800]
    );
    assert_eq!(read_back.flag("hp_P"), Some(100));
    assert_eq!(read_back.script.script_files, ["common.s", "eriv.s"]);

    let dat_path = save_dat_path(&data_root);
    assert_eq!(dat_path, data_root.join("save.dat"));
    let dat = read_save_dat(&dat_path).expect("read save.dat");
    assert_eq!(dat.slots[1].slot, 1);
    assert_eq!(dat.slots[1].name(), "Hero");
    assert_eq!(dat.slots[1].level, 12);
    assert_eq!(dat.slots[1].timestamp, 0x1122_3344);
    assert_eq!(dat.slots[0], SlotRecord::empty());
    assert_eq!(dat.slots[2], SlotRecord::empty());
    assert_eq!(dat.slots[4], SlotRecord::empty());

    // Writing a negative slot must not touch save.dat.
    let auto = SaveData::new(
        -1,
        bundle.main.clone(),
        bundle.script.clone(),
        AiSave::minimal(),
    );
    let auto_paths = write_save_files(&data_root, &auto).expect("write auto slot");
    assert_eq!(auto_paths.slot_dir, data_root.join("save").join("save-1"));
    let auto_read = SaveData::read_from(&data_root, -1).expect("read auto slot");
    assert_eq!(auto_read, auto);
    let dat_after = SaveDat::read(&dat_path).expect("read save.dat");
    assert_eq!(dat_after, dat);

    // A custom bundle without slot metadata needs no save.dat record.
    let temp_only = SaveData::new(
        -2,
        MainSave::empty(),
        ScriptSave::empty(),
        AiSave::minimal(),
    );
    let written = write_save_files(&data_root, &temp_only).expect("write temp slot");
    assert!(written.slot_dir.ends_with("save-2"));
    assert_eq!(
        SaveData::read_from(&data_root, -2).expect("read temp slot"),
        temp_only
    );
}

#[test]
fn save_p_and_i_and_flags_round_trip_duplicate_and_missing_names() {
    let mut main = MainSave::empty();
    main.imid = ImidTable::new(1, 1, vec![0]);

    let mut first = ItemRecord::new("dup", "");
    first.name_raw[20] = 0xCD;
    first.tag_raw[10] = 0xAB;
    let second = ItemRecord::new("dup", "tag");
    let missing = ItemRecord::new("", "");
    main.items = vec![first, second, missing];

    let mut p1 = CharacterRecord::new("P");
    p1.inventory_refs[0] = 0;
    p1.inventory_refs[1] = -1;
    p1.held_refs = [0, -1, -1];
    p1.actor_tail = vec![1, 0];
    let mut p2 = CharacterRecord::new("P");
    p2.name_raw[20] = 0xEE;
    p2.actor_tail = vec![];
    let mut p3 = CharacterRecord::new("");
    p3.equipment_refs[18] = 2;
    main.characters = vec![p1, p2, p3];

    let bytes = main.to_bytes().expect("serialize main");
    let parsed = MainSave::parse(&bytes).expect("parse main");
    assert_eq!(parsed.items.len(), 3);
    assert_eq!(parsed.items[0].name, "dup");
    assert_eq!(parsed.items[0].tag, "");
    assert_eq!(parsed.items[0].name_raw[20], 0xCD);
    assert_eq!(parsed.items[0].tag_raw[10], 0xAB);
    assert_eq!(parsed.items[1].name, "dup");
    assert_eq!(parsed.items[2].name, "");
    assert_eq!(parsed.characters.len(), 3);
    let names: Vec<&str> = parsed
        .characters
        .iter()
        .map(|character| character.name.as_str())
        .collect();
    assert_eq!(names, ["P", "P", ""]);
    assert_eq!(parsed.characters[0].inventory_refs[1], -1);
    assert_eq!(parsed.characters[1].name_raw[20], 0xEE);
    assert_eq!(parsed.characters[0].actor_tail, vec![1, 0]);
    assert_eq!(parsed.characters[1].actor_tail, Vec::<u32>::new());
    assert_eq!(parsed, main);

    let mut script = ScriptSave::empty();
    script.flags = vec![
        ScriptFlag::new("dup", 1),
        ScriptFlag::new("dup", -2),
        ScriptFlag::new("", 3),
    ];
    let script_bytes = script.to_bytes().expect("serialize script");
    let script_parsed = ScriptSave::parse(&script_bytes).expect("parse script");
    assert_eq!(script_parsed.flags.len(), 3);
    assert_eq!(script_parsed.flags[0], ScriptFlag::new("dup", 1));
    assert_eq!(script_parsed.flags[1], ScriptFlag::new("dup", -2));
    assert_eq!(script_parsed.flags[2], ScriptFlag::new("", 3));
    assert_eq!(script_parsed, script);
    assert_eq!(script_parsed.get_flag("DUP"), Some(1));
}

#[test]
fn save_last_teleport_round_trips_various_name_lengths() {
    for name in ["", "A", "ER_JETTY", &"X".repeat(200)] {
        let mut main = MainSave::empty();
        main.imid = ImidTable::new(1, 1, vec![-1]);
        main.last_teleport = LastTeleport::new(0xDEAD_BEEF, name);
        let bytes = main.to_bytes().expect("serialize lasttele");
        let parsed = MainSave::parse(&bytes).expect("parse lasttele");
        assert_eq!(parsed.last_teleport.name, name);
        assert_eq!(parsed.last_teleport.declared_length, name.len() as u16);
        assert_eq!(parsed.last_teleport.prefix, 0xDEAD_BEEF);
        assert_eq!(parsed, main);
    }

    let mut main = MainSave::empty();
    main.imid = ImidTable::new(1, 1, vec![-1]);
    main.last_teleport = LastTeleport::new(0, "ER");
    let mut bytes = main.to_bytes().expect("serialize");
    let end = bytes
        .windows(13)
        .position(|window| window == b"LASTTELE_END\0")
        .expect("LASTTELE_END");
    // Overwrite the name NUL immediately before LASTTELE_END.
    bytes[end - 1] = b'X';
    assert!(MainSave::parse(&bytes).is_err());
}

#[test]
fn save_main_section_counts_refs_and_sections_round_trip() {
    let main = sample_main();
    let bytes = main.to_bytes().expect("serialize main");
    let parsed = MainSave::parse(&bytes).expect("parse main");
    assert_eq!(parsed, main);
    assert_eq!(parsed.items.len(), 2);
    assert_eq!(parsed.characters.len(), 2);
    assert_eq!(parsed.doors.len(), 2);
    assert_eq!(parsed.shops.len(), 2);
    assert_eq!(parsed.characters[0].inventory_refs[0], 0);
    assert_eq!(parsed.characters[0].inventory_refs[2], -1);
    assert_eq!(parsed.characters[0].held_refs, [1, 0, -1]);
    assert_eq!(parsed.characters[0].equipment_refs[0], 0);
    assert_eq!(parsed.items[0].children[0], 1);
    assert_eq!(parsed.items[0].children[2], -1);
    assert_eq!(parsed.items[0].child_count, 25);
    assert_eq!(parsed.l.groups.len(), 2);
    assert_eq!(parsed.l.groups[0].records.len(), 1);
    assert_eq!(parsed.l.groups[1].records.len(), 2);
    assert_eq!(parsed.em.records[0].table_refs(), [1, 5, 25]);
    assert_eq!(parsed.misc.count1, 2);
    assert_eq!(parsed.misc.list1.len(), 8);
    assert_eq!(parsed.misc.list3.len(), 0x2AC);
    assert_eq!(parsed.mine.pairs, vec![(1, 2), (3, 4)]);
    assert_eq!(parsed.mine.final_word, 99);
    assert_eq!(parsed.linter.count, 2);
    assert_eq!(parsed.shops[0].stock_refs[2], -1);
    assert_eq!(parsed.ad.refs, [0, 1, -1, 2, -1, -1, 3]);
    assert_eq!(parsed.ad.raw, [5, 0, 6, 0, 7, 0, 8, 1]);
    assert_eq!(parsed.ad.words()[0], 0);
    assert_eq!(parsed.ad.words()[1], 5);
    assert_eq!(parsed.ad.words()[14], 1);
}

#[test]
fn save_script_flags_accept_128_entries_and_clear_flags_empty_list() {
    let mut script = ScriptSave::empty();
    script.flags = (0..128)
        .map(|index| ScriptFlag::new(&format!("flag_{index:03}"), index as i16 - 64))
        .collect();
    let bytes = script.to_bytes().expect("serialize 128 flags");
    let parsed = ScriptSave::parse(&bytes).expect("parse 128 flags");
    assert_eq!(parsed.flags.len(), 128);
    assert_eq!(parsed.flags, script.flags);
    assert_eq!(parsed.get_flag("flag_000"), Some(-64));
    assert_eq!(parsed.get_flag("flag_127"), Some(63));

    // ClearFlags-style empty list.
    script.clear_flags();
    assert!(script.flags.is_empty());
    let empty_bytes = script.to_bytes().expect("serialize empty flags");
    let empty_parsed = ScriptSave::parse(&empty_bytes).expect("parse empty flags");
    assert!(empty_parsed.flags.is_empty());
    assert_eq!(empty_parsed, script);
    let flags_marker = b"FLAGS_START\0";
    let pos = empty_bytes
        .windows(flags_marker.len())
        .position(|window| window == flags_marker)
        .expect("FLAGS_START");
    assert_eq!(
        &empty_bytes[pos + flags_marker.len()..pos + flags_marker.len() + 4],
        &0u32.to_le_bytes()
    );

    // Engine CFlags capacity limit.
    let mut too_many = ScriptSave::empty();
    too_many.flags = (0..=MAX_SCRIPT_FLAGS)
        .map(|index| ScriptFlag::new(&format!("f{index}"), 0))
        .collect();
    assert!(matches!(
        too_many.to_bytes(),
        Err(SaveError::Corrupt { .. })
    ));
}

#[test]
fn save_script_header_and_script_files_round_trip() {
    let script = sample_script();
    let bytes = script.to_bytes().expect("serialize script");
    let parsed = ScriptSave::parse(&bytes).expect("parse script");
    assert_eq!(parsed, script);
    assert_eq!(parsed.header.version, 3);
    assert_eq!(parsed.header.player_script, "PCstage1");
    assert_eq!(parsed.header.current_script.as_deref(), Some("eriv.s"));
    assert_eq!(parsed.header.timer_deltas, [-1; 7]);
    assert_eq!(parsed.header.timer_atoms, [1; 6]);
    assert_eq!(parsed.script_files, ["common.s", "eriv.s"]);
    assert_eq!(parsed.opaque, script.opaque);

    // No current script: the flag is zero and no 32-byte field follows.
    let mut no_current = ScriptSave::empty();
    no_current.header.set_current_script(None);
    let bytes = no_current.to_bytes().expect("serialize no current script");
    let parsed = ScriptSave::parse(&bytes).expect("parse no current script");
    assert_eq!(parsed.header.script_flag, 0);
    assert_eq!(parsed.header.current_script, None);
    assert_eq!(parsed, no_current);
}

#[test]
fn save_dat_slots_names_timestamps_and_stale_bytes() {
    let mut dat = SaveDat::empty();
    assert_eq!(dat.slots.len(), SAVE_DAT_SLOT_COUNT);
    assert!(dat.slots.iter().all(SlotRecord::is_empty));
    dat.update_slot(0, "Hero", 12, 0x383E_757B)
        .expect("update slot");
    dat.update_slot(2, "😀x", -3, 0xFFFF_FFFE)
        .expect("update unicode slot");
    dat.slots[3] = SlotRecord::new(3, "oldtest", 1, 0x3845_010D);

    let bytes = dat.to_bytes().expect("serialize save.dat");
    assert_eq!(bytes.len(), 680);
    let parsed = SaveDat::parse(&bytes).expect("parse save.dat");
    assert_eq!(parsed, dat);
    assert_eq!(parsed.slots[0].slot, 0);
    assert_eq!(parsed.slots[0].name(), "Hero");
    assert_eq!(parsed.slots[0].level, 12);
    assert_eq!(parsed.slots[0].timestamp, 0x383E_757B);
    assert_eq!(parsed.slots[1].slot, SLOT_EMPTY);
    assert!(parsed.slots[1].is_empty());
    assert_eq!(parsed.slots[2].name(), "😀x");
    assert_eq!(parsed.slots[2].level, -3);
    assert_eq!(parsed.slots[4].slot, SLOT_EMPTY);

    // Menu set_name updates the prefix and NUL but leaves stale units after it.
    let mut stale = SlotRecord::new(0, "LongName", 1, 10);
    stale.set_name("A");
    assert_eq!(stale.name(), "A");
    assert_eq!(stale.name_raw[0], u16::from(b'A'));
    assert_eq!(stale.name_raw[1], 0);
    assert_eq!(stale.name_raw[2], u16::from(b'n'));
    let stale_bytes = stale.to_bytes().expect("serialize stale");
    let stale_parsed = SaveDat::parse(&{
        let mut full = vec![0u8; 680];
        full[..136].copy_from_slice(&stale_bytes);
        for index in 1..5 {
            let rec = SlotRecord::empty().to_bytes().expect("empty record");
            full[index * 136..(index + 1) * 136].copy_from_slice(&rec);
        }
        full
    })
    .expect("parse stale");
    assert_eq!(stale_parsed.slots[0], stale);

    // Helpers and default behavior on a missing file.
    let temp = TempDir::new("save-dat");
    let missing = temp.path().join("save.dat");
    assert!(matches!(
        SaveDat::read(&missing),
        Err(SaveError::MissingFile { .. })
    ));
    assert_eq!(
        SaveDat::read_or_default(&missing).expect("default"),
        SaveDat::empty()
    );
    let mut table = SaveDat::empty();
    table.update_slot(4, "Old", 2, 77).expect("update");
    table.write(&missing).expect("write save.dat");
    let read = SaveDat::read(&missing).expect("read save.dat");
    assert_eq!(read, table);
    assert_eq!(read.slots[4].name(), "Old");
}

#[test]
fn save_slot_paths_resolve_case_insensitively_and_accept_root_or_data_dir() {
    let temp = TempDir::new("paths");
    let root = temp.path();
    let data = root.join("data");
    let save1 = data.join("save").join("save-1");
    fs::create_dir_all(&save1).expect("create save-1");
    fs::write(save1.join("s_main.sav"), b"main").expect("write main");
    fs::write(data.join("save.dat"), [0u8; 680]).expect("write save.dat");

    let from_root = SavePaths::new(root, -1);
    assert_eq!(from_root.slot_dir, save1);
    assert_eq!(from_root.main, save1.join("s_main.sav"));
    assert_eq!(from_root.script, save1.join("s_script.sav"));
    assert_eq!(from_root.ai, save1.join("s_ai.sav"));
    assert_eq!(save_dat_path(root), data.join("save.dat"));

    let from_data = slot_paths(&data, -1);
    assert_eq!(from_data, from_root);
    assert_eq!(slot_dir(root, -1), save1);
    assert_eq!(main_save_path(root, -1), save1.join("s_main.sav"));
    // Nonexistent slot uses the lowercase shipped layout by default.
    assert_eq!(slot_dir(root, 0), data.join("save").join("save0"));
    assert_eq!(slot_dir(root, -2), data.join("save").join("save-2"));

    // Existing uppercase engine-style spelling is resolved to the real path.
    let temp_upper = TempDir::new("paths-upper");
    let upper_root = temp_upper.path();
    let upper_slot = upper_root.join("SAVE").join("SAVE0");
    fs::create_dir_all(&upper_slot).expect("create SAVE0");
    fs::write(upper_root.join("save.dat"), [0u8; 680]).expect("write upper save.dat");
    let upper = SavePaths::new(upper_root, 0);
    assert_eq!(upper.slot_dir, upper_slot);
    assert_eq!(upper.main, upper_slot.join("s_main.sav"));
}

#[test]
fn save_malformed_main_and_script_inputs_return_errors() {
    let main = sample_main();
    let bytes = main.to_bytes().expect("serialize main");
    for length in [0usize, 1, 5, 11, bytes.len() / 2, bytes.len() - 1] {
        assert!(
            MainSave::parse(&bytes[..length]).is_err(),
            "truncated length {length} must fail"
        );
    }

    let mut bad_header = bytes.clone();
    bad_header[0] = b'X';
    assert!(matches!(
        MainSave::parse(&bad_header),
        Err(SaveError::BadMarker { .. })
    ));

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(
        MainSave::parse(&trailing),
        Err(SaveError::Corrupt { .. })
    ));

    let mut bad_door_state = bytes.clone();
    let db = bad_door_state
        .windows(5)
        .position(|window| window == b"DBODY")
        .expect("DBODY");
    bad_door_state[db + 5 + 0x91] = 9;
    assert!(MainSave::parse(&bad_door_state).is_err());

    let mut huge_p_tail = bytes.clone();
    let pb = huge_p_tail
        .windows(5)
        .position(|window| window == b"PBODY")
        .expect("PBODY");
    huge_p_tail[pb + 5 + 0x1D0..pb + 5 + 0x1D4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(MainSave::parse(&huge_p_tail).is_err());

    let mut bad_float = bytes.clone();
    let cam = bad_float
        .windows(8)
        .position(|window| window == b"CAMSTART")
        .expect("CAMSTART");
    bad_float[cam + 8..cam + 12].copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
    assert!(MainSave::parse(&bad_float).is_err());

    let mut bad_shop_count = bytes.clone();
    let shops = bad_shop_count
        .windows(10)
        .position(|window| window == b"SHOPSSTART")
        .expect("SHOPSSTART");
    bad_shop_count[shops + 10..shops + 14].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(MainSave::parse(&bad_shop_count).is_err());

    let temp = TempDir::new("missing-main");
    assert!(matches!(
        read_main_save(&temp.path().join("nope.sav")),
        Err(SaveError::MissingFile { .. })
    ));

    // s_script.sav errors
    let script_bytes = sample_script().to_bytes().expect("serialize script");
    for length in [
        0usize,
        1,
        17,
        script_bytes.len() / 2,
        script_bytes.len() - 1,
    ] {
        assert!(
            ScriptSave::parse(&script_bytes[..length]).is_err(),
            "truncated script length {length} must fail"
        );
    }
    let mut bad_version = script_bytes.clone();
    bad_version[17..21].copy_from_slice(&4u32.to_le_bytes());
    assert!(matches!(
        ScriptSave::parse(&bad_version),
        Err(SaveError::UnsupportedVersion {
            found: 4,
            expected: 3,
            ..
        })
    ));
    let mut bad_marker = script_bytes.clone();
    bad_marker[0] = b'X';
    assert!(matches!(
        ScriptSave::parse(&bad_marker),
        Err(SaveError::BadMarker { .. })
    ));
    let mut script_trailing = script_bytes.clone();
    script_trailing.push(0);
    assert!(matches!(
        ScriptSave::parse(&script_trailing),
        Err(SaveError::Corrupt { .. })
    ));
    let mut bad_flags = script_bytes.clone();
    let flags_pos = bad_flags
        .windows(12)
        .position(|window| window == b"FLAGS_START\0")
        .expect("FLAGS_START");
    bad_flags[flags_pos + 12..flags_pos + 16].copy_from_slice(&0x0001_0000u32.to_le_bytes());
    assert!(ScriptSave::parse(&bad_flags).is_err());
}

#[test]
fn ai_save_validation_and_save_dat_errors() {
    let ai = AiSave::minimal();
    let bytes = ai.to_bytes().expect("serialize ai");
    let parsed = AiSave::parse(&bytes).expect("parse ai");
    assert_eq!(parsed, ai);
    assert_eq!(parsed.format, 12);
    assert_eq!(parsed.grid_width, 1);
    assert_eq!(parsed.grid_height, 1);
    assert!(parsed.body().is_empty());

    assert!(AiSave::parse(&bytes[..100]).is_err());
    let mut bad_format = bytes.clone();
    bad_format[0..4].copy_from_slice(&13u32.to_le_bytes());
    assert!(matches!(
        AiSave::parse(&bad_format),
        Err(SaveError::UnsupportedVersion { .. })
    ));
    let mut bad_footer = bytes.clone();
    let len = bad_footer.len();
    bad_footer[len - 4..len].copy_from_slice(&1u32.to_le_bytes());
    assert!(matches!(
        AiSave::parse(&bad_footer),
        Err(SaveError::Corrupt { .. })
    ));
    let mut bad_header_end = bytes.clone();
    let header_end = ai.header_end;
    bad_header_end[header_end..header_end + 4].copy_from_slice(&0u32.to_le_bytes());
    assert!(matches!(
        AiSave::parse(&bad_header_end),
        Err(SaveError::Corrupt { .. })
    ));

    // save.dat errors
    let dat = SaveDat::empty().to_bytes().expect("serialize save.dat");
    assert!(matches!(
        SaveDat::parse(&dat[..679]),
        Err(SaveError::Truncated { .. })
    ));
    let mut extra = dat.clone();
    extra.push(0);
    assert!(matches!(
        SaveDat::parse(&extra),
        Err(SaveError::Corrupt { .. })
    ));
    let mut bad_slot = dat.clone();
    bad_slot[0..2].copy_from_slice(&9u16.to_le_bytes());
    assert!(matches!(
        SaveDat::parse(&bad_slot),
        Err(SaveError::Corrupt { .. })
    ));
}
