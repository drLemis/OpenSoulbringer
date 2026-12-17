use std::fs;
use std::path::PathBuf;

use opensoulbringer::save::{DoorState, MainSave, SaveDat, SavePaths, resolve_data_dir};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_round_trips_byte_identically() {
    let root = game_root();
    let data_dir = resolve_data_dir(&root);
    let paths = SavePaths::new(&root, -1);
    assert!(paths.main.exists(), "missing {}", paths.main.display());
    assert!(paths.script.exists(), "missing {}", paths.script.display());
    assert!(paths.ai.exists(), "missing {}", paths.ai.display());

    // s_main.sav
    let main_bytes = fs::read(&paths.main).expect("read s_main.sav");
    let main = MainSave::parse(&main_bytes).expect("parse s_main.sav");

    assert_eq!(main.header.area, "eriv");
    assert_eq!(main.header.world_map, "east.map");
    assert_eq!(main.release.marker(), "*RELEASE*");
    assert_eq!(main.last_teleport.prefix, 0);
    assert_eq!(main.last_teleport.declared_length, 8);
    assert_eq!(main.last_teleport.name, "ER_JETTY");

    assert_eq!(main.items.len(), 199);
    assert_eq!(main.items[0].name, "erh1n3");
    assert_eq!(main.items[0].tag, "eriv");
    assert_eq!(main.items[191].name, "P");
    assert_eq!(main.items[198].name, "comoro-letter");
    assert_eq!(main.items[198].tag, "new");
    assert_eq!(main.items[198].stack_count, 1);
    assert_eq!(main.imid.width, 128);
    assert_eq!(main.imid.height, 128);
    assert_eq!(main.imid.cells.len(), 16_384);
    let occupied: Vec<(usize, i32)> = main
        .imid
        .cells
        .iter()
        .enumerate()
        .filter(|(_, cell)| **cell != -1)
        .map(|(index, cell)| (index, *cell))
        .collect();
    assert_eq!(occupied.len(), 8);
    assert_eq!(occupied[0], (3400, 7));
    assert_eq!(occupied[7], (14793, 5));

    assert_eq!(main.characters.len(), 4);
    let names: Vec<&str> = main
        .characters
        .iter()
        .map(|character| character.name.as_str())
        .collect();
    assert_eq!(names, ["P", "ALLIS", "ER_BRIG_2", "ER_SPIDER_2"]);
    let tail_counts: Vec<u32> = main
        .characters
        .iter()
        .map(|character| character.tail_count())
        .collect();
    assert_eq!(tail_counts, [14, 14, 14, 26]);
    let player = &main.characters[0];
    assert_eq!(player.stats, [9; 10]);
    assert_eq!(player.hp, 100);
    assert_eq!(player.max_hp, 100);
    assert_eq!(player.secondary, [100, 100]);
    assert_eq!(player.gold, 7);
    assert_eq!(player.inventory_refs[0..6], [191, 192, 193, 194, 195, -1]);
    assert_eq!(player.sequence_id, 10_000);
    assert_eq!(player.secondary_name(), "name");
    let brig = &main.characters[2];
    assert_eq!(brig.inventory_refs[0..4], [196, 197, 198, -1]);
    assert_eq!(brig.held_refs, [197, 197, -1]);
    assert_eq!(main.characters[3].actor_tail.len(), 26);
    assert_eq!(main.characters[3].actor_3c, 3430);

    assert_eq!(main.doors.len(), 182);
    let open = main
        .doors
        .iter()
        .filter(|door| door.state == DoorState::Open)
        .count();
    let closed = main
        .doors
        .iter()
        .filter(|door| door.state == DoorState::Closed)
        .count();
    let locked = main
        .doors
        .iter()
        .filter(|door| door.state == DoorState::Locked)
        .count();
    assert_eq!((open, closed, locked), (25, 83, 74));
    assert_eq!(main.doors[0].name, "dash_1");
    assert_eq!(main.doors[0].map, "ash");
    assert_eq!(main.doors[0].component_slots, 2);
    assert_eq!(main.doors[0].components[0].id, 321);
    let guild_door = main
        .doors
        .iter()
        .find(|door| door.name == "guild_door")
        .expect("guild_door");
    assert!((guild_door.speed - 0.003).abs() < 1e-7);
    let (interpolated, _angle) =
        guild_door.components[0].interpolate_fixed(guild_door.closed_ratio);
    assert_eq!(interpolated, guild_door.components[0].pos_a);

    assert_eq!(main.camera.triples[0], [20102.0, 6512.0, 1340.0]);
    assert!((main.misc.clock - 0.01).abs() < 1e-12);
    assert_eq!(main.misc.value_30, 10_004);
    assert_eq!(main.em.records.len(), 1);
    assert_eq!(main.em.records[0].table_refs(), [1, 5, 25]);
    assert_eq!(main.l.groups.len(), 59);
    assert!(main.l.groups.iter().all(|group| group.records.is_empty()));
    assert_eq!(main.mac.records_a.len(), 16);
    assert_eq!(main.mac.records_b.len(), 10);
    assert_eq!(main.mine.records.len(), 7);
    assert_eq!(main.mine.pairs.len(), 110);
    assert_eq!(main.mine.final_word, 1);
    assert_eq!(main.linter.count, 0);
    assert_eq!(main.linter.buffer.len(), 4096);
    assert_eq!(main.shops.len(), 20);
    assert_eq!(main.shops[0].name, "HAMM_SHOP");
    assert_eq!(main.shops[0].item_count, 11);
    assert_eq!(main.shops[0].stock_refs[0], 15);
    assert_eq!(main.shops[19].name, "TM_A_SHOP");
    assert_eq!(main.ad.refs, [193, -1, -1, -1, 193, -1, -1]);
    assert_eq!(main.ad.raw, [3, 0, 0, 0, 1, 0, 0, 1]);

    let main_round_trip = main.to_bytes().expect("serialize s_main.sav");
    assert_eq!(
        main_round_trip, main_bytes,
        "s_main.sav round trip must be byte-identical"
    );

    // s_script.sav
    let script_bytes = fs::read(&paths.script).expect("read s_script.sav");
    let script = opensoulbringer::save::ScriptSave::parse(&script_bytes).expect("parse s_script");
    assert_eq!(script.header.version, 3);
    assert_eq!(script.header.unknown, 0);
    assert_eq!(script.header.player_script, "PCstage1");
    assert_eq!(script.header.script_flag, 1);
    assert_eq!(script.header.current_script.as_deref(), Some("eriv.s"));
    assert_eq!(script.header.timer_atoms, [1; 6]);
    assert_eq!(script.header.timer_deltas, [-892_898_897; 7]);
    assert_eq!(script.flags.len(), 128);
    assert_eq!(script.flags[0].name, "gd_PLACED_ALLIS_AND_PLAYER");
    assert_eq!(script.flags[0].value, 0);
    assert_eq!(script.get_flag("xp_USED_FERRY"), Some(100));
    assert_eq!(
        script.script_files,
        [
            "hcompass.s",
            "xp.s",
            "hexstns.s",
            "common.s",
            "demo.s",
            "shops.s",
            "doors.s",
            "chars.s",
            "macros.s",
            "setup.s",
            "eriv.s"
        ]
    );
    let script_round_trip = script.to_bytes().expect("serialize s_script.sav");
    assert_eq!(
        script_round_trip, script_bytes,
        "s_script.sav round trip must be byte-identical"
    );

    // s_ai.sav
    let ai_bytes = fs::read(&paths.ai).expect("read s_ai.sav");
    let ai = opensoulbringer::save::AiSave::parse(&ai_bytes).expect("parse s_ai");
    assert_eq!(ai_bytes.len(), 256_318);
    assert_eq!(ai.format, 12);
    assert_eq!(ai.field_04, 7);
    assert_eq!(ai.grid_width, 127);
    assert_eq!(ai.grid_height, 127);
    assert_eq!(ai.header_end, 0x300D4);
    assert_eq!(ai.raw, ai_bytes);
    assert_eq!(ai.to_bytes().expect("serialize s_ai.sav"), ai_bytes);

    // data\save.dat
    let dat_path = data_dir.join("save.dat");
    let dat_bytes = fs::read(&dat_path).expect("read save.dat");
    let dat = SaveDat::parse(&dat_bytes).expect("parse save.dat");
    let expected = [
        (0u16, "11", 12i16, 0x383E_757B),
        (1, "12", 12, 0x383E_7C70),
        (2, "13", 12, 0x383E_7DDB),
        (3, "14", 13, 0x383E_AE00),
        (4, "oldtest", 1, 0x3845_010D),
    ];
    for (index, (slot, name, level, timestamp)) in expected.iter().enumerate() {
        let record = &dat.slots[index];
        assert_eq!(record.slot, *slot);
        assert_eq!(record.name(), *name);
        assert_eq!(record.level, *level);
        assert_eq!(record.timestamp, *timestamp);
    }
    // Stale characters after the NUL survive in the raw name buffer.
    assert_eq!(dat.slots[0].name_raw[2], 0);
    assert_eq!(dat.slots[0].name_raw[3], u16::from(b'e'));
    assert_eq!(dat.slots[0].name_raw[4], u16::from(b's'));
    assert_eq!(dat.to_bytes().expect("serialize save.dat"), dat_bytes);

    // Reading via the bundle helper should match direct parses.
    let bundle = opensoulbringer::save::read_save_files(&root, -1).expect("read save bundle");
    assert_eq!(bundle.main, main);
    assert_eq!(bundle.script, script);
    assert_eq!(bundle.ai, ai);
}
