//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use crate::common::Fixture;
use opensoulbringer::entity::{
    AiBehaviorMode, Alignment, CharacterSpawn, WalkMode as EntityWalkMode, WorldPosition,
};
use opensoulbringer::save::{
    DoorKeyEntry, LIVE_STATE_FILE_NAME, LiveState, SaveError, WriteOptions, backup_file_path,
    decode_door_keys_payload, encode_door_keys_payload, live_state_path, write_save_files_to_dir,
};
use opensoulbringer::session::{
    GameSession, PendingWaitSnapshot, PlayerAttackOutcome, SessionConfig, SessionError,
};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_untouched_resave_has_no_sidecar_and_is_byte_identical() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    // Use only the three native files so a local sidecar beside the original
    // save does not change the untouched native-bundle resave contract.
    let source_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_live_original_source_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&source_dir);
    fs::create_dir_all(&source_dir).expect("create source dir");
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(save_dir.join(file), source_dir.join(file)).expect("copy original file");
    }
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("session");
    session.load_from_path(&source_dir).expect("load save-1");
    assert_eq!(session.script_errors(), &[]);
    // Original DOORKEY entries are applied to live doors when present.
    if let Ok(dallis) = session.entities().door_by_map_name("eriv", "dallis") {
        assert_eq!(dallis.keys, vec!["allis_key".to_owned()]);
    }

    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_live_original_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("resave original");
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert_eq!(
            fs::read(out_dir.join(file)).expect("resaved file"),
            fs::read(source_dir.join(file)).expect("original file"),
            "{file} must be byte-identical"
        );
    }
    assert!(
        !live_state_path(&out_dir).exists(),
        "untouched original resave must not add s_live.json"
    );
    let mut names: Vec<String> = fs::read_dir(&out_dir)
        .expect("read resave dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["s_ai.sav", "s_main.sav", "s_script.sav"]);
    let _ = fs::remove_dir_all(&out_dir);
    let _ = fs::remove_dir_all(&source_dir);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_slot_compatibility_matrix_round_trips_local_slots() {
    let root = game_root();
    let save_root = root.join("data").join("save");

    fn snapshot_files(dir: &std::path::Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                snapshot_files(&path, files);
            } else if let Ok(bytes) = fs::read(&path) {
                files.push((path, bytes));
            }
        }
    }
    let mut original_before = Vec::new();
    snapshot_files(&save_root, &mut original_before);
    original_before.sort_by(|left, right| left.0.cmp(&right.0));

    let temp_root = std::env::temp_dir().join(format!(
        "opensoulbringer_slot_matrix_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&temp_root);

    let mut checked = 0usize;
    let entries = fs::read_dir(&save_root).expect("read original save root");
    for entry in entries.flatten() {
        let slot_dir = entry.path();
        if !slot_dir.is_dir() {
            continue;
        }
        let has_native = ["s_main.sav", "s_script.sav", "s_ai.sav"]
            .iter()
            .all(|file| slot_dir.join(file).is_file());
        if !has_native {
            continue;
        }
        let slot_name = slot_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("slot")
            .to_owned();
        let mut session =
            GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("matrix session");
        session
            .load_from_path(&slot_dir)
            .unwrap_or_else(|error| panic!("load local slot {slot_name}: {error}"));
        let before = session.game_snapshot();
        let out_dir = temp_root.join(&slot_name);
        session
            .save_to_path(&out_dir)
            .unwrap_or_else(|error| panic!("save local slot {slot_name}: {error}"));
        for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
            assert!(
                out_dir.join(file).is_file(),
                "{slot_name}: missing resaved {file}"
            );
        }
        let mut reloaded =
            GameSession::new(SessionConfig::new(&root).with_seed(9)).expect("matrix reload");
        reloaded
            .load_from_path(&out_dir)
            .unwrap_or_else(|error| panic!("reload local slot {slot_name}: {error}"));
        let after = reloaded.game_snapshot();
        let before_p = before
            .entities
            .characters
            .iter()
            .find(|character| character.script_id.eq_ignore_ascii_case("P"));
        let after_p = after
            .entities
            .characters
            .iter()
            .find(|character| character.script_id.eq_ignore_ascii_case("P"));
        if let (Some(before_p), Some(after_p)) = (before_p, after_p) {
            assert_eq!(
                after_p.position, before_p.position,
                "{slot_name}: player position round trip"
            );
            assert_eq!(
                after_p.facing.to_bits(),
                before_p.facing.to_bits(),
                "{slot_name}: player facing round trip"
            );
            assert_eq!(
                after_p.profile, before_p.profile,
                "{slot_name}: player profile round trip"
            );
        }
        assert_eq!(
            after.flags, before.flags,
            "{slot_name}: script flags round trip"
        );
        assert_eq!(
            after.quest_log, before.quest_log,
            "{slot_name}: quest log round trip"
        );
        assert_eq!(
            after.entities.doors.len(),
            before.entities.doors.len(),
            "{slot_name}: door count round trip"
        );
        checked += 1;
    }
    assert!(
        checked > 0,
        "no populated slots found under {}",
        save_root.display()
    );

    let mut original_after = Vec::new();
    snapshot_files(&save_root, &mut original_after);
    original_after.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(
        original_after, original_before,
        "original save files must not be modified"
    );
    let _ = fs::remove_dir_all(&temp_root);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_moved_characters_and_door_keys_round_trip_with_sidecar() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(5)).expect("session");
    session.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(session.script_errors(), &[]);

    let moved_p = WorldPosition::new(1234, 2345, 99);
    let moved_other = WorldPosition::new(1600, 2700, 12);
    let other_name = session
        .entities()
        .characters()
        .find(|character| !character.script_id.eq_ignore_ascii_case("P"))
        .map(|character| character.script_id.clone())
        .expect("a non-player character in save-1");
    let door_target = if let Ok(door) = session.entities().door_by_map_name("eriv", "dallis") {
        Some((door.map.clone(), door.name.clone(), door.keys.clone()))
    } else {
        session
            .entities()
            .doors()
            .next()
            .map(|door| (door.map.clone(), door.name.clone(), door.keys.clone()))
    };
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.position = moved_p;
        player.facing = 0.625;
        let other = session
            .entities_mut()
            .character_by_name_mut(&other_name)
            .expect("other character");
        other.position = moved_other;
        other.facing = -1.5;
        other.profile = "Mcitizen_AllisHam".to_owned();
    }
    if let Some((door_map, door_name, _)) = &door_target {
        session
            .entities_mut()
            .door_by_map_name_mut(door_map, door_name)
            .expect("door")
            .keys
            .push("extra_key".to_owned());
    }

    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_live_moved_original_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("save moved original");
    assert!(
        live_state_path(&out_dir).is_file(),
        "moved live state writes sidecar"
    );

    let mut reloaded = GameSession::new(SessionConfig::new(&root).with_seed(9)).expect("reload");
    reloaded.load_from_path(&out_dir).expect("load moved save");
    assert_eq!(reloaded.script_errors(), &[]);
    let player = reloaded
        .entities()
        .find_character_by_name("P")
        .expect("P reloaded");
    assert_eq!(player.position, moved_p);
    assert_eq!(player.facing.to_bits(), 0.625f32.to_bits());
    let other = reloaded
        .entities()
        .find_character_by_name(&other_name)
        .expect("other character reloaded");
    assert_eq!(other.position, moved_other);
    assert_eq!(other.facing.to_bits(), (-1.5f32).to_bits());
    assert_eq!(other.profile, "Mcitizen_AllisHam");
    if let Some((door_map, door_name, original_keys)) = door_target {
        let door = reloaded
            .entities()
            .door_by_map_name(&door_map, &door_name)
            .expect("door reloaded");
        let mut expected_keys = original_keys;
        expected_keys.push("extra_key".to_owned());
        assert_eq!(door.keys, expected_keys);
    } else {
        assert_eq!(reloaded.entities().doors().count(), 0);
    }
    let _ = fs::remove_dir_all(&out_dir);
}
