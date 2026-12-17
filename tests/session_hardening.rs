#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::Path;

use common::Fixture;
use opensoulbringer::save::{
    QUICKSAVE_SLOT, SaveDat, SaveError, WriteOptions, backup_file_path, read_quicksave_metadata,
    save_dat_path,
};
use opensoulbringer::session::{GameSession, SessionConfig, SessionError};

fn session_config(fixture: &Fixture, seed: u64) -> SessionConfig {
    SessionConfig::new(&fixture.root)
        .with_seed(seed)
        .without_scripts()
}

fn new_session(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(session_config(fixture, seed)).expect("session")
}

fn corrupt_first_byte(path: &Path) {
    let mut bytes = fs::read(path).expect("read file to corrupt");
    bytes[0] ^= 0xFF;
    fs::write(path, bytes).expect("write corrupted file");
}

fn copy_slot_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create destination slot");
    for name in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(from.join(name), to.join(name)).expect("copy component");
    }
}

#[test]
fn session_load_slot_guards_and_corrupt_loads_leave_state_unchanged() {
    let fixture = Fixture::new();
    let mut session = new_session(&fixture, 11);
    session.load_map("demo").expect("load demo");
    session.set_flag("gg_guard", 7);
    let before = session.game_snapshot().persistent_snapshot();

    // No save.dat at all.
    let error = session.load_slot(0).expect_err("missing save.dat");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::EmptySlot { slot: 0, .. })
    ));
    assert_eq!(session.game_snapshot().persistent_snapshot(), before);

    // Empty slot folder and empty save.dat table.
    fs::create_dir_all(fixture.path("data/save/save0")).expect("empty save0");
    let error = session.load_slot(0).expect_err("empty row");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::EmptySlot { slot: 0, .. })
    ));
    SaveDat::empty()
        .write(&save_dat_path(&fixture.root))
        .expect("write empty save.dat");
    let error = session.load_slot(0).expect_err("empty row with folder");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::EmptySlot { slot: 0, .. })
    ));
    assert_eq!(session.game_snapshot().persistent_snapshot(), before);

    // Invalid slot numbers.
    let error = session.load_slot(7).expect_err("invalid slot");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::InvalidSlot { slot: 7 })
    ));
    let error = session.save_slot(7).expect_err("invalid slot save");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::InvalidSlot { slot: 7 })
    ));

    // Create a real menu slot and then a slot whose save.dat row exists but
    // whose main component is missing.
    session
        .save_slot_with_metadata(0, "Hero", 3, 123)
        .expect("save slot 0");
    let slot0 = fixture.path("data/save/save0");
    let slot1 = fixture.path("data/save/save1");
    copy_slot_dir(&slot0, &slot1);
    fs::remove_file(slot1.join("s_main.sav")).expect("remove main from copy");
    let mut dat = SaveDat::read(&save_dat_path(&fixture.root)).expect("read dat");
    dat.update_slot(1, "Missing Main", 3, 124).expect("row 1");
    dat.write(&save_dat_path(&fixture.root)).expect("write dat");
    let before_missing = session.game_snapshot().persistent_snapshot();
    let error = session.load_slot(1).expect_err("missing main component");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::MissingComponent {
            slot: 1,
            file: "s_main.sav",
            ..
        })
    ));
    assert!(error.to_string().contains("s_main.sav"));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_missing
    );

    // Fully populated slot duplicated to slot 1, then corrupt each component in
    // turn. Every failed load must report the file/field and leave the session
    // snapshot unchanged.
    copy_slot_dir(&slot0, &slot1);
    let before_corrupt = session.game_snapshot().persistent_snapshot();
    let slot1_paths = session.slot_paths(1);

    let main_good = fs::read(&slot1_paths.main).unwrap();
    corrupt_first_byte(&slot1_paths.main);
    let error = session.load_slot(1).expect_err("corrupt main marker");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::BadMarker {
            file: "s_main.sav",
            ..
        })
    ));
    assert!(error.to_string().contains("s_main.sav"));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    fs::write(&slot1_paths.main, &main_good).unwrap();

    // Truncated main.
    fs::write(&slot1_paths.main, &main_good[..100]).unwrap();
    let error = session.load_slot(1).expect_err("truncated main");
    assert!(matches!(error, SessionError::Save(_)));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    let mut bad_ref = main_good.clone();
    let pbody = bad_ref
        .windows(5)
        .position(|window| window == b"PBODY")
        .expect("PBODY");
    let ref_offset = pbody + 5 + 0x100;
    bad_ref[ref_offset..ref_offset + 4].copy_from_slice(&500i32.to_le_bytes());
    fs::write(&slot1_paths.main, &bad_ref).unwrap();
    let error = session.load_slot(1).expect_err("bad P reference");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::Corrupt { .. })
    ));
    assert!(error.to_string().contains("inventory_refs"));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    fs::write(&slot1_paths.main, &main_good).unwrap();

    // Corrupt script version.
    let script_good = fs::read(&slot1_paths.script).unwrap();
    let mut bad_version = script_good.clone();
    bad_version[17..21].copy_from_slice(&9u32.to_le_bytes());
    fs::write(&slot1_paths.script, &bad_version).unwrap();
    let error = session.load_slot(1).expect_err("bad script version");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::UnsupportedVersion {
            file: "s_script.sav",
            found: 9,
            expected: 3
        })
    ));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    fs::write(&slot1_paths.script, &script_good).unwrap();

    // Truncated script.
    fs::write(&slot1_paths.script, &script_good[..20]).unwrap();
    let error = session.load_slot(1).expect_err("truncated script");
    assert!(matches!(error, SessionError::Save(_)));
    assert!(error.to_string().contains("s_script.sav"));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    fs::write(&slot1_paths.script, &script_good).unwrap();

    // Corrupt AI format constant and truncated AI.
    let ai_good = fs::read(&slot1_paths.ai).unwrap();
    let mut bad_ai = ai_good.clone();
    bad_ai[0..4].copy_from_slice(&13u32.to_le_bytes());
    fs::write(&slot1_paths.ai, &bad_ai).unwrap();
    let error = session.load_slot(1).expect_err("bad AI format");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::UnsupportedVersion {
            file: "s_ai.sav",
            found: 13,
            expected: 12
        })
    ));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    fs::write(&slot1_paths.ai, &ai_good[..50]).unwrap();
    let error = session.load_slot(1).expect_err("truncated AI");
    assert!(matches!(error, SessionError::Save(_)));
    assert!(error.to_string().contains("s_ai.sav"));
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        before_corrupt
    );
    fs::write(&slot1_paths.ai, &ai_good).unwrap();

    // The repaired slot loads and restores the saved flag.
    session.load_slot(1).expect("valid slot loads");
    assert_eq!(session.flag("gg_guard"), Some(7));
}

#[test]
fn session_quicksave_round_trip_and_slot_isolation() {
    let fixture = Fixture::new();
    // Original-style save.dat rows that quicksave must not touch. Write the
    // table before session creation so the session snapshot sees it.
    let dat_path = save_dat_path(&fixture.root);
    let mut dat = SaveDat::empty();
    dat.update_slot(0, "Original Row", 8, 999).unwrap();
    dat.write(&dat_path).unwrap();
    let dat_before = fs::read(&dat_path).unwrap();

    let mut session = new_session(&fixture, 123);
    session.load_map("demo").expect("load demo");
    session.set_flag("gg_quick", 42);
    session.advance_ticks(5);

    // Original-style auto slot that quicksave must not touch.
    session.save_slot(-1).expect("save auto slot");
    let auto = session.slot_paths(-1);
    let auto_main = fs::read(&auto.main).unwrap();
    let auto_script = fs::read(&auto.script).unwrap();
    let auto_ai = fs::read(&auto.ai).unwrap();

    let before = session.game_snapshot().persistent_snapshot();
    let tick_before = session.tick_count();
    let paths = session.save_quick().expect("quicksave");
    assert_eq!(paths.slot, QUICKSAVE_SLOT);
    assert!(paths.slot_dir.ends_with("save-quick"));
    assert!(paths.main.is_file());
    assert!(paths.script.is_file());
    assert!(paths.ai.is_file());
    assert!(!fixture.path("data/save/save-3").exists());
    assert_eq!(session.quicksave_paths().slot_dir, paths.slot_dir);

    let metadata = read_quicksave_metadata(&fixture.root).expect("quicksave metadata");
    assert_eq!(metadata.area, "demo");
    assert_eq!(metadata.map, "demo.map");
    assert_eq!(metadata.tick, tick_before);
    assert_eq!(metadata.seed, 123);
    assert_eq!(metadata.app_version, env!("CARGO_PKG_VERSION"));
    assert!(metadata.timestamp > 0);

    // Original files and save.dat are byte-identical.
    assert_eq!(fs::read(&auto.main).unwrap(), auto_main);
    assert_eq!(fs::read(&auto.script).unwrap(), auto_script);
    assert_eq!(fs::read(&auto.ai).unwrap(), auto_ai);
    assert_eq!(fs::read(&dat_path).unwrap(), dat_before);

    let mut reloaded = new_session(&fixture, 999);
    reloaded.load_quick().expect("load quicksave");
    assert_eq!(reloaded.flag("gg_quick"), Some(42));
    assert_eq!(
        reloaded.game_snapshot().persistent_snapshot(),
        before,
        "quicksave round trip persistent snapshot"
    );

    // Overwrite the quicksave and confirm backup plus latest reload.
    session.set_flag("gg_quick", 99);
    let before_second = session.game_snapshot().persistent_snapshot();
    session.save_quick().expect("second quicksave");
    assert!(backup_file_path(&paths.main, 1).is_file());
    assert!(backup_file_path(&paths.script, 1).is_file());
    assert!(backup_file_path(&paths.ai, 1).is_file());
    let mut reloaded2 = new_session(&fixture, 5);
    reloaded2.load_quick().expect("load second quicksave");
    assert_eq!(reloaded2.flag("gg_quick"), Some(99));
    assert_eq!(
        reloaded2.game_snapshot().persistent_snapshot(),
        before_second
    );

    // Corrupt metadata rejects load_quick before mutating the session.
    fs::write(
        opensoulbringer::save::quicksave_metadata_path(&fixture.root),
        b"{bad json",
    )
    .unwrap();
    let before_failed = reloaded2.game_snapshot().persistent_snapshot();
    let error = reloaded2.load_quick().expect_err("corrupt metadata");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::Corrupt {
            file: "quicksave.json",
            ..
        })
    ));
    assert_eq!(
        reloaded2.game_snapshot().persistent_snapshot(),
        before_failed
    );

    // Missing quicksave reports an empty slot.
    let empty_fixture = Fixture::new();
    let mut empty = new_session(&empty_fixture, 1);
    let error = empty.load_quick().expect_err("missing quicksave");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::EmptySlot {
            slot: QUICKSAVE_SLOT,
            ..
        })
    ));
}

#[test]
fn session_save_to_path_and_slot_options_default_to_hardened_writes() {
    let fixture = Fixture::new();
    let mut session = new_session(&fixture, 5);
    session.load_map("demo").expect("load demo");
    session.set_flag("gg_opt", 3);

    let out_dir = fixture.path("manual_hardened");
    session.save_to_path(&out_dir).expect("first save");
    let first_main = fs::read(out_dir.join("s_main.sav")).unwrap();
    session.save_to_path(&out_dir).expect("second save");
    assert_eq!(fs::read(out_dir.join("s_main.sav")).unwrap(), first_main);
    assert_eq!(
        fs::read(backup_file_path(&out_dir.join("s_main.sav"), 1)).unwrap(),
        first_main
    );

    // Opt-out options are honored at the session seam.
    let no_backups = WriteOptions::default().without_backups();
    let paths = session
        .save_slot_with_options(0, &no_backups)
        .expect("save slot plain backups");
    assert!(paths.main.is_file());
    let first = fs::read(&paths.main).unwrap();
    session
        .save_slot_with_options(0, &no_backups)
        .expect("save slot plain backups again");
    assert_eq!(fs::read(&paths.main).unwrap(), first);
    assert!(!opensoulbringer::save::backup_directory(&paths.main).exists());

    // Another session can load the metadata-free auto slot with default policy.
    session
        .save_slot_with_options(-1, &WriteOptions::default())
        .expect("save auto slot");
    let mut loaded = new_session(&fixture, 6);
    loaded.load_slot(-1).expect("load auto slot");
    assert_eq!(loaded.flag("gg_opt"), Some(3));

    // Loading through a directory that contains only a truncated main file is
    // rejected with a clear save error.
    let bad_dir = fixture.path("bad_manual");
    fs::create_dir_all(&bad_dir).unwrap();
    fs::write(bad_dir.join("s_main.sav"), b"HEADERSTART").unwrap();
    let error = loaded.load_from_path(&bad_dir).expect_err("incomplete dir");
    assert!(matches!(error, SessionError::Save(_)));
}
