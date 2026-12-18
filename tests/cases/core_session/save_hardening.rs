use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::save::{
    AiSave, CharacterRecord, DoorComponent, DoorRecord, DoorState, ImidTable, ItemRecord,
    LastTeleport, MainSave, QuickSaveMetadata, ReleaseBlock, SaveDat, SaveData, SaveError,
    SaveHeader, ScriptFlag, ScriptSave, ShopRecord, SlotRecord, WriteOptions, backup_directory,
    backup_file_path, parse_main_save, quicksave_dir, quicksave_metadata_path, quicksave_paths,
    read_quicksave_bundle, read_quicksave_files, read_quicksave_metadata, read_save_files,
    read_save_slot, save_dat_path, save_folder, slot_paths, validate_menu_slot_metadata,
    write_atomic_with, write_file_with_options, write_quicksave, write_save_files,
    write_save_files_with_options, write_save_with_slot_metadata,
    write_save_with_slot_metadata_with_options,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-hardening-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn data_root(&self) -> PathBuf {
        let data = self.0.join("data");
        fs::create_dir_all(&data).expect("create data dir");
        data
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
    main.last_teleport = LastTeleport::new(0, "ER_JETTY");
    main.release = ReleaseBlock::from_marker("*RELEASE*");

    let mut item0 = ItemRecord::new("sword", "eriv");
    item0.model_index = 80;
    item0.layer = 1;
    item0.children[0] = 1;
    item0.child_count = 25;
    let mut item1 = ItemRecord::new("letter", "new");
    item1.model_index = 96;
    item1.layer = 0xFF;
    item1.children = [-1; 25];
    main.items = vec![item0, item1];
    main.imid = ImidTable::new(2, 2, vec![0, 1, -1, -1]);

    let mut player = CharacterRecord::new("P");
    player.hp = 100;
    player.max_hp = 100;
    player.gold = 7;
    player.inventory_refs[0] = 0;
    player.inventory_refs[1] = 1;
    player.held_refs = [0, -1, -1];
    player.equipment_refs[0] = 0;
    player.sequence_id = 10_000;
    player.actor_tail = vec![1, 0];
    let mut allis = CharacterRecord::new("ALLIS");
    allis.gold = 2;
    allis.sequence_id = 10_001;
    main.characters = vec![player, allis];

    let mut door = DoorRecord::new("dash_1", "ash");
    door.state = DoorState::Closed;
    door.component_slots = 1;
    door.components[0] = DoorComponent {
        id: 321,
        pos_a: [0x6000, 0x400, 0x6800],
        pos_b: [0x2000, 0x400, 0x2800],
        angle_a: 1.5708,
        angle_b: 3.1416,
    };
    door.speed = 0.03;
    door.closed_ratio = 1.0;
    main.doors = vec![door];

    let mut shop = ShopRecord::new("HAMM_SHOP");
    shop.stock_refs[0] = 0;
    shop.stock_refs[1] = 1;
    shop.item_count = 2;
    main.shops = vec![shop];
    main.ad.refs = [0, 1, -1, 0, -1, -1, 1];
    main
}

fn sample_script() -> ScriptSave {
    let mut script = ScriptSave::empty();
    script.header.player_script = "PCstage1".to_owned();
    script.header.set_current_script(Some("eriv.s"));
    script.flags = vec![ScriptFlag::new("gd_start", 0), ScriptFlag::new("hp_P", 100)];
    script.script_files = vec!["common.s".to_owned(), "eriv.s".to_owned()];
    script
}

fn sample_bundle(slot: i32) -> SaveData {
    SaveData::new(slot, sample_main(), sample_script(), AiSave::minimal())
}

fn temp_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn assert_no_temp_files(dir: &Path) {
    let leftovers: Vec<String> = temp_entries(dir)
        .into_iter()
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temporary files left behind: {leftovers:?}"
    );
}

#[test]
fn atomic_write_leaves_no_temp_files_and_preserves_target_on_failure() {
    let temp = TempDir::new("atomic");
    let dir = temp.path();
    let target = dir.join("s_main.sav");
    write_file_with_options(&target, b"old bytes", &WriteOptions::default()).expect("write old");
    assert_eq!(fs::read(&target).unwrap(), b"old bytes");
    assert_no_temp_files(dir);
    assert!(!backup_directory(&target).exists());

    // Simulated interruption while the temporary file is being written.
    let error = write_atomic_with(&target, &WriteOptions::default(), |file| {
        use std::io::Write;
        file.write_all(b"partial new bytes")?;
        Err(io::Error::other("simulated interruption"))
    })
    .expect_err("simulated write failure must be reported");
    assert!(matches!(error, SaveError::Io { .. }));
    assert_eq!(fs::read(&target).unwrap(), b"old bytes");
    assert_no_temp_files(dir);
    assert!(!backup_directory(&target).exists());

    // Normal atomic write replaces the target and leaves no temp file.
    write_file_with_options(&target, b"new bytes", &WriteOptions::default()).expect("write new");
    assert_eq!(fs::read(&target).unwrap(), b"new bytes");
    assert_no_temp_files(dir);
    assert_eq!(
        fs::read(backup_file_path(&target, 1)).unwrap(),
        b"old bytes"
    );

    // Non-atomic mode is exposed for callers that opt out.
    let plain = WriteOptions::plain();
    assert!(!plain.atomic);
    assert!(!plain.backups);
    write_file_with_options(&target, b"plain bytes", &plain).expect("plain write");
    assert_eq!(fs::read(&target).unwrap(), b"plain bytes");
    assert_no_temp_files(dir);
    assert_eq!(
        fs::read(backup_file_path(&target, 1)).unwrap(),
        b"old bytes",
        "plain mode must not rotate backups"
    );
}

#[test]
fn rolling_backups_rotate_and_retain_three_generations() {
    let temp = TempDir::new("backup-rotate");
    let target = temp.path().join("s_main.sav");
    let options = WriteOptions::default();
    for generation in 0..=4u8 {
        write_file_with_options(&target, &[generation], &options).expect("write generation");
    }
    assert_eq!(fs::read(&target).unwrap(), [4]);
    assert_eq!(fs::read(backup_file_path(&target, 1)).unwrap(), [3]);
    assert_eq!(fs::read(backup_file_path(&target, 2)).unwrap(), [2]);
    assert_eq!(fs::read(backup_file_path(&target, 3)).unwrap(), [1]);
    assert!(!backup_file_path(&target, 4).exists());
    let backup_dir = backup_directory(&target);
    let backups = temp_entries(&backup_dir);
    assert_eq!(backups, ["s_main.sav.1", "s_main.sav.2", "s_main.sav.3"]);

    // Backups can be disabled while keeping atomic writes.
    let no_backups = WriteOptions::default().without_backups();
    write_file_with_options(&target, &[5], &no_backups).expect("write without backups");
    assert_eq!(fs::read(&target).unwrap(), [5]);
    assert_eq!(fs::read(backup_file_path(&target, 1)).unwrap(), [3]);
    assert_eq!(fs::read(backup_file_path(&target, 2)).unwrap(), [2]);
    assert_eq!(fs::read(backup_file_path(&target, 3)).unwrap(), [1]);

    // Lower retention prunes excess generations.
    let two = WriteOptions::default().with_backup_retention(2);
    write_file_with_options(&target, &[6], &two).expect("write with retention 2");
    assert_eq!(fs::read(&target).unwrap(), [6]);
    assert_eq!(fs::read(backup_file_path(&target, 1)).unwrap(), [5]);
    assert_eq!(fs::read(backup_file_path(&target, 2)).unwrap(), [3]);
    assert!(!backup_file_path(&target, 3).exists());
    assert_eq!(
        temp_entries(&backup_directory(&target)),
        ["s_main.sav.1", "s_main.sav.2"]
    );
}

#[test]
fn bundle_writes_round_trip_are_byte_identical_and_back_up_previous_files() {
    let temp = TempDir::new("bundle");
    let data_root = temp.data_root();
    let bundle = sample_bundle(-1);
    let paths = write_save_files(&data_root, &bundle).expect("write bundle");
    assert_eq!(paths.slot_dir, data_root.join("save").join("save-1"));
    assert_no_temp_files(&paths.slot_dir);
    assert!(!backup_directory(&paths.main).exists());

    let first_main = fs::read(&paths.main).unwrap();
    let first_script = fs::read(&paths.script).unwrap();
    let first_ai = fs::read(&paths.ai).unwrap();
    let loaded = read_save_files(&data_root, -1).expect("read bundle");
    assert_eq!(loaded, bundle);
    assert_eq!(loaded.main.to_bytes().unwrap(), first_main);
    assert_eq!(loaded.script.to_bytes().unwrap(), first_script);
    assert_eq!(loaded.ai.to_bytes().unwrap(), first_ai);

    // Replacing an existing bundle keeps the prior files as backups.
    write_save_files(&data_root, &bundle).expect("rewrite bundle");
    assert_eq!(fs::read(&paths.main).unwrap(), first_main);
    assert_eq!(fs::read(&paths.script).unwrap(), first_script);
    assert_eq!(fs::read(&paths.ai).unwrap(), first_ai);
    assert_eq!(
        fs::read(backup_file_path(&paths.main, 1)).unwrap(),
        first_main
    );
    assert_eq!(
        fs::read(backup_file_path(&paths.script, 1)).unwrap(),
        first_script
    );
    assert_eq!(fs::read(backup_file_path(&paths.ai, 1)).unwrap(), first_ai);
    assert_no_temp_files(&paths.slot_dir);

    // save.dat itself is backed up when replaced.
    let mut dat = SaveDat::empty();
    dat.update_slot(0, "First", 1, 10).unwrap();
    let dat_path = save_dat_path(&data_root);
    dat.write(&dat_path).expect("write dat");
    let first_dat = fs::read(&dat_path).unwrap();
    dat.update_slot(0, "Second", 2, 20).unwrap();
    dat.write(&dat_path).expect("rewrite dat");
    assert_eq!(fs::read(backup_file_path(&dat_path, 1)).unwrap(), first_dat);
    assert_eq!(dat_path, data_root.join("save.dat"));
}

#[test]
fn write_validation_rejects_bad_save_before_replacing_existing_files() {
    let temp = TempDir::new("validate-overwrite");
    let data_root = temp.data_root();
    let bundle = sample_bundle(-1);
    let paths = write_save_files(&data_root, &bundle).expect("write good");
    let before_main = fs::read(&paths.main).unwrap();
    let before_script = fs::read(&paths.script).unwrap();
    let before_ai = fs::read(&paths.ai).unwrap();

    let mut bad = bundle.clone();
    bad.main.imid.cells[0] = 99;
    let error = write_save_files(&data_root, &bad).expect_err("bad reference must fail");
    assert!(matches!(error, SaveError::Corrupt { .. }));
    assert!(error.to_string().contains("IMID"));
    assert_eq!(fs::read(&paths.main).unwrap(), before_main);
    assert_eq!(fs::read(&paths.script).unwrap(), before_script);
    assert_eq!(fs::read(&paths.ai).unwrap(), before_ai);
    assert_no_temp_files(&paths.slot_dir);
    assert!(!backup_directory(&paths.main).exists());

    // Bad dimensions are rejected by to_bytes and by slot writes.
    let mut bad_dims = sample_main();
    bad_dims.imid = ImidTable::new(4, 4, vec![-1; 2]);
    let error = bad_dims
        .to_bytes()
        .expect_err("bad IMID dimensions must fail");
    assert!(matches!(error, SaveError::Corrupt { .. }));
    assert!(error.to_string().contains("IMID grid"));

    // Corrupt save.dat blocks metadata update before slot files are touched.
    let mut meta = sample_bundle(0);
    write_save_with_slot_metadata(&data_root, &meta, "Hero", 3, 100).expect("write slot 0");
    let slot_paths = slot_paths(&data_root, 0);
    let slot_main = fs::read(&slot_paths.main).unwrap();
    let dat_path = save_dat_path(&data_root);
    fs::write(&dat_path, b"not a save table").expect("corrupt save.dat");
    meta.main.items[0].name = "changed".to_owned();
    let error =
        write_save_with_slot_metadata(&data_root, &meta, "Hero", 3, 200).expect_err("bad dat");
    assert!(matches!(
        error,
        SaveError::Truncated { .. } | SaveError::Corrupt { .. }
    ));
    assert_eq!(
        fs::read(&slot_paths.main).unwrap(),
        slot_main,
        "slot file must stay intact when save.dat validation fails"
    );
}

#[test]
fn corrupt_and_truncated_components_are_rejected() {
    let temp = TempDir::new("corrupt");
    let data_root = temp.data_root();
    let bundle = sample_bundle(-1);
    let paths = write_save_files(&data_root, &bundle).expect("write good");
    let good_main = fs::read(&paths.main).unwrap();
    let good_script = fs::read(&paths.script).unwrap();
    let good_ai = fs::read(&paths.ai).unwrap();

    // Truncated main.
    fs::write(&paths.main, &good_main[..good_main.len() / 2]).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("truncated main");
    assert!(matches!(
        error,
        SaveError::Truncated { .. } | SaveError::Corrupt { .. }
    ));
    fs::write(&paths.main, &good_main).unwrap();

    // Bad marker in main.
    let mut bad_marker = good_main.clone();
    bad_marker[0] = b'X';
    fs::write(&paths.main, &bad_marker).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("bad marker");
    assert!(matches!(
        error,
        SaveError::BadMarker {
            file: "s_main.sav",
            ..
        }
    ));
    fs::write(&paths.main, &good_main).unwrap();

    // Out-of-range P inventory reference.
    let mut bad_ref = good_main.clone();
    let pbody = bad_ref
        .windows(5)
        .position(|window| window == b"PBODY")
        .expect("PBODY");
    let ref_offset = pbody + 5 + 0x100;
    bad_ref[ref_offset..ref_offset + 4].copy_from_slice(&999i32.to_le_bytes());
    fs::write(&paths.main, &bad_ref).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("bad P ref");
    assert!(matches!(error, SaveError::Corrupt { .. }));
    assert!(error.to_string().contains("inventory_refs"));
    fs::write(&paths.main, &good_main).unwrap();

    // Out-of-range IMID cell.
    let mut bad_imid = good_main.clone();
    let imid = bad_imid
        .windows(4)
        .position(|window| window == b"IMID")
        .expect("IMID");
    bad_imid[imid + 4..imid + 8].copy_from_slice(&77i32.to_le_bytes());
    fs::write(&paths.main, &bad_imid).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("bad IMID ref");
    assert!(matches!(error, SaveError::Corrupt { .. }));
    assert!(error.to_string().contains("IMID"));
    fs::write(&paths.main, &good_main).unwrap();

    // Invalid I/P/D counts.
    for (marker, context) in [
        (&b"ISTART"[..], "I count"),
        (&b"PSTART"[..], "P count"),
        (&b"DSTART"[..], "D count"),
    ] {
        let mut bad_count = good_main.clone();
        let pos = bad_count
            .windows(marker.len())
            .position(|window| window == marker)
            .expect(context);
        bad_count[pos + marker.len()..pos + marker.len() + 4]
            .copy_from_slice(&u32::MAX.to_le_bytes());
        fs::write(&paths.main, &bad_count).unwrap();
        let error = read_save_files(&data_root, -1).expect_err(context);
        assert!(
            matches!(
                error,
                SaveError::Truncated { .. } | SaveError::Corrupt { .. }
            ),
            "{context}: {error}"
        );
        fs::write(&paths.main, &good_main).unwrap();
    }

    // Zero-cell IMID grid is invalid.
    let imid = good_main.windows(4).position(|w| w == b"IMID").unwrap();
    let iend = good_main
        .windows(10)
        .enumerate()
        .find(|(index, w)| *index > imid && *w == b"IENDPSTART")
        .map(|(index, _)| index)
        .expect("IENDPSTART");
    let mut no_imid = good_main.clone();
    no_imid.drain(imid + 4..iend);
    let error = parse_main_save(&no_imid).expect_err("empty IMID");
    assert!(matches!(error, SaveError::Corrupt { .. }));
    assert!(error.to_string().contains("IMID grid"));

    // Truncated script and bad version.
    fs::write(&paths.script, &good_script[..good_script.len() - 1]).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("truncated script");
    assert!(error.to_string().contains("s_script.sav"));
    let mut bad_version = good_script.clone();
    bad_version[17..21].copy_from_slice(&9u32.to_le_bytes());
    fs::write(&paths.script, &bad_version).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("bad script version");
    assert!(matches!(
        error,
        SaveError::UnsupportedVersion {
            file: "s_script.sav",
            found: 9,
            expected: 3
        }
    ));
    fs::write(&paths.script, &good_script).unwrap();

    // Truncated AI and bad format word.
    fs::write(&paths.ai, &good_ai[..good_ai.len() - 1]).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("truncated ai");
    assert!(error.to_string().contains("s_ai.sav"));
    let mut bad_format = good_ai.clone();
    bad_format[0..4].copy_from_slice(&13u32.to_le_bytes());
    fs::write(&paths.ai, &bad_format).unwrap();
    let error = read_save_files(&data_root, -1).expect_err("bad ai format");
    assert!(matches!(
        error,
        SaveError::UnsupportedVersion {
            file: "s_ai.sav",
            found: 13,
            expected: 12
        }
    ));
    fs::write(&paths.ai, &good_ai).unwrap();

    assert_eq!(read_save_files(&data_root, -1).unwrap(), bundle);
}

#[test]
fn empty_slot_missing_component_and_metadata_guards_return_clear_errors() {
    let temp = TempDir::new("empty");
    let data_root = temp.data_root();
    let save_root = save_folder(&data_root);
    fs::create_dir_all(save_root.join("save0")).expect("empty save0");
    let error = read_save_files(&data_root, 0).expect_err("empty dir");
    assert!(matches!(error, SaveError::EmptySlot { slot: 0, .. }));
    assert!(error.to_string().contains("slot 0"));

    let error = read_save_files(&data_root, 1).expect_err("missing dir");
    assert!(matches!(error, SaveError::EmptySlot { slot: 1, .. }));

    // Folder with unrelated files is still an empty slot.
    let save2 = save_root.join("save2");
    fs::create_dir_all(&save2).unwrap();
    fs::write(save2.join("readme.txt"), b"junk").unwrap();
    let error = read_save_files(&data_root, 2).expect_err("junk dir");
    assert!(matches!(error, SaveError::EmptySlot { slot: 2, .. }));

    // Missing s_main.sav while another component exists.
    let bundle = sample_bundle(-1);
    let good_paths = write_save_files(&data_root, &bundle).expect("write -1");
    let save3 = save_root.join("save3");
    fs::create_dir_all(&save3).unwrap();
    fs::copy(&good_paths.script, save3.join("s_script.sav")).unwrap();
    let error = read_save_files(&data_root, 3).expect_err("missing main");
    assert!(matches!(
        error,
        SaveError::MissingComponent {
            slot: 3,
            file: "s_main.sav",
            ..
        }
    ));
    fs::copy(&good_paths.main, save3.join("s_main.sav")).unwrap();
    let error = read_save_files(&data_root, 3).expect_err("missing ai");
    assert!(matches!(
        error,
        SaveError::MissingComponent {
            slot: 3,
            file: "s_ai.sav",
            ..
        }
    ));

    // Menu slot guard: missing save.dat row and missing save.dat.
    fs::copy(&good_paths.main, save2.join("s_main.sav")).unwrap();
    fs::copy(&good_paths.script, save2.join("s_script.sav")).unwrap();
    fs::copy(&good_paths.ai, save2.join("s_ai.sav")).unwrap();
    let error = read_save_slot(&data_root, 2).expect_err("missing save.dat");
    assert!(matches!(error, SaveError::EmptySlot { slot: 2, .. }));

    SaveDat::empty().write(&save_dat_path(&data_root)).unwrap();
    let error = read_save_slot(&data_root, 2).expect_err("empty save.dat row");
    assert!(matches!(error, SaveError::EmptySlot { slot: 2, .. }));
    assert!(matches!(
        validate_menu_slot_metadata(&data_root, 2),
        Err(SaveError::EmptySlot { slot: 2, .. })
    ));

    let mut dat = SaveDat::empty();
    dat.update_slot(2, "Hero", 4, 42).unwrap();
    dat.write(&save_dat_path(&data_root)).unwrap();
    validate_menu_slot_metadata(&data_root, 2).expect("populated row");
    let loaded = read_save_slot(&data_root, 2).expect("load guarded slot");
    assert_eq!(loaded.slot, 2);
    assert_eq!(loaded.main, bundle.main);

    // Mismatched validity field in the row is a corrupt metadata error.
    let mut bad_dat = dat.clone();
    bad_dat.slots[2].slot = 3;
    bad_dat.write(&save_dat_path(&data_root)).unwrap();
    let error = validate_menu_slot_metadata(&data_root, 2).expect_err("mismatched row");
    assert!(matches!(
        error,
        SaveError::Corrupt {
            file: "save.dat",
            ..
        }
    ));

    // Invalid slot numbers are rejected.
    assert!(matches!(
        read_save_slot(&data_root, 7),
        Err(SaveError::InvalidSlot { slot: 7 })
    ));
    assert!(matches!(
        read_save_slot(&data_root, -3),
        Err(SaveError::InvalidSlot { slot: -3 })
    ));
}

#[test]
fn quicksave_uses_dedicated_directory_and_sidecar_without_touching_originals() {
    let temp = TempDir::new("quicksave");
    let data_root = temp.data_root();

    // Original-style slot and save.dat bytes that quicksave must not change.
    let original = sample_bundle(-1);
    let original_paths = write_save_files(&data_root, &original).expect("write auto slot");
    let original_main = fs::read(&original_paths.main).unwrap();
    let original_script = fs::read(&original_paths.script).unwrap();
    let original_ai = fs::read(&original_paths.ai).unwrap();
    let dat_path = save_dat_path(&data_root);
    let mut dat = SaveDat::empty();
    dat.update_slot(0, "Row Zero", 5, 55).unwrap();
    dat.write(&dat_path).unwrap();
    let original_dat = fs::read(&dat_path).unwrap();

    let bundle = sample_bundle(i32::MIN);
    let metadata = QuickSaveMetadata::new(1_700_000_000, "eriv", "east.map", 1234, 99, "0.1.0");
    let paths = write_quicksave(&data_root, &bundle, &metadata).expect("write quicksave");
    assert_eq!(paths.slot, opensoulbringer::save::QUICKSAVE_SLOT);
    assert_eq!(paths.slot_dir, quicksave_dir(&data_root));
    assert!(paths.slot_dir.ends_with("save-quick"));
    assert!(paths.main.is_file());
    assert!(paths.script.is_file());
    assert!(paths.ai.is_file());
    assert!(!save_folder(&data_root).join("save-3").exists());
    assert!(quicksave_metadata_path(&data_root).is_file());
    assert_eq!(quicksave_paths(&data_root).slot_dir, paths.slot_dir);
    assert_eq!(read_quicksave_metadata(&data_root).unwrap(), metadata);

    // Original slot files and save.dat are untouched.
    assert_eq!(fs::read(&original_paths.main).unwrap(), original_main);
    assert_eq!(fs::read(&original_paths.script).unwrap(), original_script);
    assert_eq!(fs::read(&original_paths.ai).unwrap(), original_ai);
    assert_eq!(fs::read(&dat_path).unwrap(), original_dat);

    let loaded = read_quicksave_files(&data_root).expect("read quicksave");
    assert_eq!(loaded.slot, opensoulbringer::save::QUICKSAVE_SLOT);
    assert_eq!(loaded.main, bundle.main);
    let bundle_read = read_quicksave_bundle(&data_root).expect("read bundle");
    assert_eq!(bundle_read.save, loaded);
    assert_eq!(bundle_read.metadata, Some(metadata.clone()));
    let first_quicksave_main = fs::read(&paths.main).unwrap();

    // Overwriting the quicksave rotates backups inside save-quick/backup.
    let mut changed = bundle.clone();
    changed.main.characters[0].gold = 42;
    let metadata2 = QuickSaveMetadata::new(1_700_000_100, "eriv", "east.map", 1250, 99, "0.1.0");
    write_quicksave(&data_root, &changed, &metadata2).expect("rewrite quicksave");
    assert_eq!(
        fs::read(backup_file_path(&paths.main, 1)).unwrap(),
        first_quicksave_main
    );
    let prior_quicksave = read_quicksave_files(&data_root).expect("read updated");
    assert_eq!(prior_quicksave.main.characters[0].gold, 42);
    assert_eq!(read_quicksave_metadata(&data_root).unwrap(), metadata2);
    // The original slot and save.dat still have their original bytes.
    assert_eq!(fs::read(&original_paths.main).unwrap(), original_main);
    assert_eq!(fs::read(&dat_path).unwrap(), original_dat);

    // Corrupt sidecar metadata is rejected.
    fs::write(quicksave_metadata_path(&data_root), b"{not json").unwrap();
    let error = read_quicksave_bundle(&data_root).expect_err("corrupt metadata");
    assert!(matches!(
        error,
        SaveError::Corrupt {
            file: "quicksave.json",
            ..
        }
    ));
    // A copied native bundle without sidecar still loads.
    fs::remove_file(quicksave_metadata_path(&data_root)).unwrap();
    let bundle_without_meta = read_quicksave_bundle(&data_root).expect("no metadata");
    assert!(bundle_without_meta.metadata.is_none());
    assert_eq!(bundle_without_meta.save.main.characters[0].gold, 42);

    // Corrupt quicksave component is rejected before any load.
    fs::write(&paths.main, b"broken").unwrap();
    let error = read_quicksave_bundle(&data_root).expect_err("corrupt quicksave main");
    assert!(matches!(
        error,
        SaveError::Truncated {
            file: "s_main.sav",
            ..
        } | SaveError::BadMarker {
            file: "s_main.sav",
            ..
        }
    ));
    assert!(error.to_string().contains("s_main.sav"));

    // Duplicate metadata validity checks for direct writes through options.
    let custom_paths =
        write_save_files_with_options(&data_root, &sample_bundle(0), &WriteOptions::default())
            .expect("write explicit slot");
    assert_eq!(custom_paths.slot_dir, save_folder(&data_root).join("save0"));
    let mut dat_after = SaveDat::read(&dat_path).unwrap();
    dat_after.slots[0] = SlotRecord::new(0, "Row Zero", 5, 55);
    dat_after.write(&dat_path).unwrap();
    write_save_with_slot_metadata_with_options(
        &data_root,
        &sample_bundle(0),
        "Row Zero 2",
        6,
        66,
        &WriteOptions::default(),
    )
    .expect("metadata write with options");
    let dat_after = SaveDat::read(&dat_path).unwrap();
    assert_eq!(dat_after.slots[0].slot, 0);
    assert_eq!(dat_after.slots[0].name(), "Row Zero 2");
}
