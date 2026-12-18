#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::Fixture;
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

fn session_config(fixture: &Fixture, seed: u64) -> SessionConfig {
    SessionConfig::new(&fixture.root)
        .with_seed(seed)
        .without_scripts()
}

fn new_session(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(session_config(fixture, seed)).expect("session")
}

fn spawn_character(
    session: &mut GameSession,
    name: &str,
    profile: &str,
    position: WorldPosition,
    facing: f32,
    hp: i16,
    max_hp: i16,
) {
    let mut spawn = CharacterSpawn::new(name, profile);
    spawn.position = position;
    spawn.facing = facing;
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

fn character_state(session: &GameSession, name: &str) -> (WorldPosition, f32, String, i16, bool) {
    let character = session
        .entities()
        .find_character_by_name(name)
        .unwrap_or_else(|| panic!("missing character {name}"));
    (
        character.position,
        character.facing,
        character.profile.clone(),
        character.hp,
        character.is_alive(),
    )
}

/// Build a synthetic session with a moved player, living/dead NPCs, profile
/// names, player model, and door keys, then save it to `save_dir`.
fn save_rich_session(fixture: &Fixture, save_dir: &Path, seed: u64) -> GameSession {
    let mut session = new_session(fixture, seed);
    session.load_map("demo").expect("load demo");

    // Move the player through the real movement seam and then set an explicit
    // facing angle so the sidecar stores a non-default rotation.
    assert!(session.move_player(0, -128), "move player north");
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.facing = 1.25;
    }
    spawn_character(
        &mut session,
        "ER_BRIG_2",
        "Mbrigand_Wuss",
        WorldPosition::new(333, 444, 77),
        2.25,
        25,
        40,
    );
    spawn_character(
        &mut session,
        "DEAD_GUARD",
        "Mbrigand_Grunt",
        WorldPosition::new(800, 900, 12),
        -0.75,
        0,
        50,
    );
    {
        let door = session
            .entities_mut()
            .door_by_map_name_mut("demo", "d1")
            .expect("door d1");
        door.keys.push("demo_key".to_owned());
        door.keys.push("second_key".to_owned());
    }
    {
        let door = session
            .entities_mut()
            .door_by_map_name_mut("demo", "d2")
            .expect("door d2");
        door.keys.push("all_key".to_owned());
    }
    session
        .execute_action("SetPCModel", &["PC1.BIN"])
        .expect("SetPCModel");
    session.save_to_path(save_dir).expect("save rich session");
    session
}

#[test]
fn live_state_and_door_keys_round_trip_through_generated_save() {
    let fixture = Fixture::new();
    let save_dir = fixture.path("live_save");
    let mut session = save_rich_session(&fixture, &save_dir, 9);

    let sidecar_path = live_state_path(&save_dir);
    assert!(sidecar_path.is_file(), "generated save writes sidecar");
    let sidecar_bytes = fs::read(&sidecar_path).expect("read sidecar");
    let sidecar = LiveState::from_json(&sidecar_bytes).expect("parse sidecar");
    assert_eq!(sidecar.schema_version, 2);
    assert_eq!(sidecar.player_model.as_deref(), Some("PC1.BIN"));
    assert_eq!(sidecar.characters.len(), 3);
    let p_entry = sidecar.character("P").expect("P sidecar entry");
    assert_eq!((p_entry.x, p_entry.y), (182, 154));
    assert_eq!(p_entry.facing.to_bits(), 1.25f32.to_bits());
    assert_eq!(
        sidecar
            .character("ER_BRIG_2")
            .expect("brigand entry")
            .profile,
        "Mbrigand_Wuss"
    );

    // Door keys live in the real `DOORKEY` section of `s_script.sav`.
    let saved_script = fs::read(save_dir.join("s_script.sav")).expect("read saved script");
    let script = opensoulbringer::save::ScriptSave::parse(&saved_script).expect("parse script");
    let door_keys =
        decode_door_keys_payload(&script.opaque.door_keys).expect("decode DOORKEY payload");
    assert!(door_keys.contains(&DoorKeyEntry::new("d1", "demo_key")));
    assert!(door_keys.contains(&DoorKeyEntry::new("d1", "second_key")));
    assert!(door_keys.contains(&DoorKeyEntry::new("d2", "all_key")));

    // Saving the same live state again is deterministic and keeps a hardened
    // backup of the previous sidecar without leaving temporary files.
    session.save_to_path(&save_dir).expect("second save");
    assert_eq!(
        fs::read(&sidecar_path).expect("read sidecar again"),
        sidecar_bytes,
        "sidecar bytes must be deterministic"
    );
    assert_eq!(
        fs::read(backup_file_path(&sidecar_path, 1)).expect("sidecar backup"),
        sidecar_bytes
    );
    for entry in fs::read_dir(&save_dir).expect("read save dir") {
        let name = entry.expect("entry").file_name();
        let name = name.to_string_lossy();
        assert!(
            !name.contains(".tmp-"),
            "atomic write left temporary file {name}"
        );
    }

    let mut reloaded = new_session(&fixture, 99);
    reloaded.load_from_path(&save_dir).expect("load saved slot");
    assert_eq!(reloaded.script_errors(), &[]);

    let (position, facing, profile, hp, alive) = character_state(&reloaded, "P");
    assert_eq!(position, WorldPosition::new(182, 154, position.z));
    assert_eq!(facing.to_bits(), 1.25f32.to_bits());
    assert_eq!(profile, "P");
    assert_eq!((hp, alive), (100, true));
    let (position, facing, profile, hp, alive) = character_state(&reloaded, "ER_BRIG_2");
    assert_eq!(position, WorldPosition::new(333, 444, 77));
    assert_eq!(facing.to_bits(), 2.25f32.to_bits());
    assert_eq!(profile, "Mbrigand_Wuss");
    assert_eq!((hp, alive), (25, true));
    let (position, facing, profile, hp, alive) = character_state(&reloaded, "DEAD_GUARD");
    assert_eq!(position, WorldPosition::new(800, 900, 12));
    assert_eq!(facing.to_bits(), (-0.75f32).to_bits());
    assert_eq!(profile, "Mbrigand_Grunt");
    assert_eq!((hp, alive), (0, false));

    assert_eq!(
        reloaded
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .keys,
        vec!["demo_key".to_owned(), "second_key".to_owned()]
    );
    assert_eq!(
        reloaded
            .entities()
            .door_by_map_name("demo", "d2")
            .expect("d2")
            .keys,
        vec!["all_key".to_owned()]
    );
    assert_eq!(
        reloaded.game_snapshot().scripts.player_model.as_deref(),
        Some("PC1.BIN")
    );

    // Sidecar load is also available through the slot API.
    let slot_dir = fixture.path("data/save/save-1");
    fs::create_dir_all(&slot_dir).expect("slot dir");
    for name in [
        "s_main.sav",
        "s_script.sav",
        "s_ai.sav",
        LIVE_STATE_FILE_NAME,
    ] {
        fs::copy(save_dir.join(name), slot_dir.join(name)).expect("copy slot file");
    }
    let mut slot_loaded = new_session(&fixture, 5);
    slot_loaded
        .load_slot(-1)
        .expect("load slot -1 with sidecar");
    let (position, facing, profile, _, _) = character_state(&slot_loaded, "ER_BRIG_2");
    assert_eq!(position, WorldPosition::new(333, 444, 77));
    assert_eq!(facing.to_bits(), 2.25f32.to_bits());
    assert_eq!(profile, "Mbrigand_Wuss");
}

#[test]
fn missing_corrupt_and_invalid_sidecars_have_clear_behavior() {
    let fixture = Fixture::new();
    let save_dir = fixture.path("live_save");
    let _session = save_rich_session(&fixture, &save_dir, 3);

    // Missing sidecar: legacy start-point reconstruction, legacy profile
    // fallback, door keys still from DOORKEY, and resaving that reconstructed
    // state writes no sidecar.
    let no_sidecar_dir = fixture.path("no_sidecar");
    fs::create_dir_all(&no_sidecar_dir).unwrap();
    for name in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(save_dir.join(name), no_sidecar_dir.join(name)).unwrap();
    }
    let mut base = new_session(&fixture, 1);
    base.load_map("demo").expect("load base demo");
    let base_p = base
        .entities()
        .find_character_by_name("P")
        .expect("base P")
        .position;
    let mut legacy = new_session(&fixture, 2);
    legacy
        .load_from_path(&no_sidecar_dir)
        .expect("load without sidecar");
    assert_eq!(legacy.script_errors(), &[]);
    let (position, _, profile, _, _) = character_state(&legacy, "P");
    assert_eq!(
        position, base_p,
        "missing sidecar reconstructs start position"
    );
    assert_eq!(profile, "P");
    let (_, _, npc_profile, _, _) = character_state(&legacy, "ER_BRIG_2");
    assert_eq!(
        npc_profile, "ER_BRIG_2",
        "missing sidecar keeps legacy record-name profile fallback"
    );
    assert_eq!(
        legacy
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .keys,
        vec!["demo_key".to_owned(), "second_key".to_owned()]
    );
    let resaved = fixture.path("reconstructed_resave");
    legacy.save_to_path(&resaved).expect("resave legacy load");
    assert!(
        !live_state_path(&resaved).exists(),
        "untouched reconstructed state must not add a sidecar"
    );

    // Corrupt JSON sidecar: hard error naming s_live.json, session unchanged.
    let corrupt_dir = fixture.path("corrupt_sidecar");
    fs::create_dir_all(&corrupt_dir).unwrap();
    for name in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(save_dir.join(name), corrupt_dir.join(name)).unwrap();
    }
    fs::write(live_state_path(&corrupt_dir), b"{ not json").unwrap();
    let mut target = new_session(&fixture, 10);
    target
        .load_map("demo")
        .expect("load demo before failed load");
    let before = target.game_snapshot().persistent_snapshot();
    let error = target
        .load_from_path(&corrupt_dir)
        .expect_err("corrupt sidecar rejected");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            ..
        })
    ));
    assert!(error.to_string().contains(LIVE_STATE_FILE_NAME));
    assert_eq!(target.game_snapshot().persistent_snapshot(), before);

    // Unsupported schema version sidecar.
    let version_dir = fixture.path("version_sidecar");
    fs::create_dir_all(&version_dir).unwrap();
    for name in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(save_dir.join(name), version_dir.join(name)).unwrap();
    }
    let mut sidecar = LiveState::from_json(&fs::read(live_state_path(&save_dir)).unwrap())
        .expect("valid sidecar");
    sidecar.schema_version = 3;
    fs::write(
        live_state_path(&version_dir),
        serde_json::to_vec(&sidecar).unwrap(),
    )
    .unwrap();
    let error = target
        .load_from_path(&version_dir)
        .expect_err("unsupported sidecar schema");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::UnsupportedVersion {
            file: LIVE_STATE_FILE_NAME,
            found: 3,
            expected: 2,
        })
    ));
    assert_eq!(target.game_snapshot().persistent_snapshot(), before);

    // Sidecar naming a character that is not in s_main.sav is rejected before
    // any session state changes.
    let unknown_dir = fixture.path("unknown_character_sidecar");
    fs::create_dir_all(&unknown_dir).unwrap();
    for name in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::copy(save_dir.join(name), unknown_dir.join(name)).unwrap();
    }
    let mut sidecar = LiveState::from_json(&fs::read(live_state_path(&save_dir)).unwrap())
        .expect("valid sidecar");
    sidecar
        .characters
        .push(opensoulbringer::save::LiveCharacterState {
            name: "GHOST".to_owned(),
            profile: "P".to_owned(),
            x: 1,
            y: 2,
            z: 0,
            facing: 0.0,
            id: None,
            model_index: None,
            visible: true,
            mcap: false,
            ai: None,
        });
    fs::write(
        live_state_path(&unknown_dir),
        serde_json::to_vec(&sidecar).unwrap(),
    )
    .unwrap();
    let error = target
        .load_from_path(&unknown_dir)
        .expect_err("unknown sidecar character");
    assert!(matches!(
        error,
        SessionError::Save(SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            ..
        })
    ));
    assert!(error.to_string().contains("GHOST"));
    assert_eq!(target.game_snapshot().persistent_snapshot(), before);
}

#[test]
fn quicksave_round_trip_preserves_live_state_without_touching_slots() {
    let fixture = Fixture::new();
    let mut session = new_session(&fixture, 4);
    session.load_map("demo").expect("load demo");
    assert!(session.move_player(0, -128), "move player");
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .facing = 0.5;
    session
        .execute_action("SetPCModel", &["PC1.BIN"])
        .expect("SetPCModel");
    session
        .execute_action("AddControl", &["P", "LookAtFollow", "P"])
        .expect("AddControl LookAtFollow");
    session
        .execute_action("CamCut", &["pos02", "30"])
        .expect("CamCut");
    session
        .execute_action("CueSnow", &["4", "50"])
        .expect("CueSnow");
    session
        .entities_mut()
        .door_by_map_name_mut("demo", "d1")
        .expect("d1")
        .keys
        .push("quick_key".to_owned());
    let paths = session.save_quick().expect("quicksave");
    assert!(live_state_path(&paths.slot_dir).is_file());
    assert!(!fixture.path("data/save/save-3").exists());

    let mut reloaded = new_session(&fixture, 44);
    reloaded.load_quick().expect("quickload");
    let (position, facing, _, _, _) = character_state(&reloaded, "P");
    assert_eq!((position.x, position.y), (182, 154));
    assert_eq!(facing.to_bits(), 0.5f32.to_bits());
    assert_eq!(
        reloaded
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .keys,
        vec!["quick_key".to_owned()]
    );
    let snapshot = reloaded.game_snapshot();
    assert_eq!(
        snapshot.presentation.camera.current_preset.as_deref(),
        Some("pos02")
    );
    assert_eq!(snapshot.presentation.weather.snow, Some((4, 50)));
    assert!(
        snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name.eq_ignore_ascii_case("P"))
            .is_some_and(|actor| !actor.controllers.is_empty()),
        "quickload restores AI controllers"
    );
}

#[test]
fn door_key_payload_codec_round_trips_and_rejects_bad_payloads() {
    let entries = vec![
        DoorKeyEntry::new("dallis", "allis_key"),
        DoorKeyEntry::new("guild_door", "ashs_key"),
    ];
    let payload = encode_door_keys_payload(&entries).expect("encode door keys");
    assert_eq!(
        decode_door_keys_payload(&payload).expect("decode door keys"),
        entries
    );
    assert!(matches!(
        decode_door_keys_payload(&[0, 1, 0]),
        Err(SaveError::Corrupt { .. } | SaveError::Truncated { .. })
    ));
    let mut trailing = payload;
    trailing.push(0);
    assert!(matches!(
        decode_door_keys_payload(&trailing),
        Err(SaveError::Corrupt { .. })
    ));
}

#[test]
fn generated_sidecar_is_ignored_by_plain_bundle_writers() {
    // Library-level `write_save_files_to_dir` stays a pure three-file writer;
    // the sidecar is an engine/session artifact and never enters raw bundles.
    let fixture = Fixture::new();
    let dir = fixture.path("plain_bundle");
    let mut session = new_session(&fixture, 1);
    session.load_map("demo").expect("load demo");
    let save = session.build_save_data(-1).expect("build save");
    write_save_files_to_dir(&dir, &save, &WriteOptions::default()).expect("write bundle");
    assert!(dir.join("s_main.sav").is_file());
    assert!(dir.join("s_script.sav").is_file());
    assert!(dir.join("s_ai.sav").is_file());
    assert!(!live_state_path(&dir).exists());
}

#[test]
fn generated_save_restores_ai_combat_presentation_and_character_state() {
    let fixture = Fixture::new();
    let mut session = new_session(&fixture, 17);
    session.load_map("demo").expect("load demo");
    assert!(session.move_player(0, -128), "move player");

    session
        .execute_action("AddCharacter", &["ER_BRIG_2", "Mbrigand_Wuss"])
        .expect("AddCharacter");
    session
        .execute_action("PlaceC", &["ER_BRIG_2", "DM_start"])
        .expect("PlaceC");
    let npc_id = session
        .entities()
        .find_character_by_name("ER_BRIG_2")
        .expect("NPC")
        .id;
    let player_id = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id;
    let player_position = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .position;
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.facing = 0.0;
    }
    {
        let npc = session
            .entities_mut()
            .character_by_name_mut("ER_BRIG_2")
            .expect("NPC");
        npc.position = WorldPosition::new(
            player_position.x.saturating_add(40),
            player_position.y,
            player_position.z,
        );
        npc.facing = 2.25;
        npc.hp = 500;
        npc.max_hp = 500;
        npc.model_index = Some(9);
        npc.visible = false;
        npc.mcap = true;
    }

    // Install an active combat attack slot on the player and damage the NPC.
    let attack = session.player_attack("ER_BRIG_2");
    assert!(
        matches!(attack, PlayerAttackOutcome::Hit { .. }),
        "player attack should hit the NPC: {attack:?}"
    );
    // Install a MoveTo controller and a scheduled LookAt controller on the NPC.
    session
        .execute_action("MoveC", &["ER_BRIG_2", "DM_start", "run"])
        .expect("MoveC");
    session
        .execute_action("AddControl", &["ER_BRIG_2", "LookAt", "P"])
        .expect("AddControl LookAt");
    {
        let npc = session
            .entities_mut()
            .character_by_name_mut("ER_BRIG_2")
            .expect("NPC");
        npc.ai.frozen = true;
        npc.ai.can_be_hit = false;
        npc.ai.locked = true;
        npc.ai.walk_mode = EntityWalkMode::Run;
        npc.ai.behavior = AiBehaviorMode::Scripted;
        npc.ai.animation = Some("Sleep".to_owned());
        npc.ai.alignment = Some(Alignment::Bad);
        npc.ai.target = Some(player_id);
        npc.ai.movement_target = Some(WorldPosition::new(150, 250, 10));
    }
    // Presentation/camera, weather, fade, UI toggles, and script metadata.
    session
        .execute_action("CamCut", &["pos01", "90"])
        .expect("CamCut");
    session
        .execute_action("CueSnow", &["4", "50"])
        .expect("CueSnow");
    session.execute_action("Fade", &["100", "3"]).expect("Fade");
    session.execute_action("PhotoOn", &[]).expect("PhotoOn");
    session
        .execute_action("ChangeProfileToIdentified", &["Mbrigand_Wuss"])
        .expect("ChangeProfileToIdentified");
    // A pending clock wait.
    session.execute_action("Wait", &["1000"]).expect("Wait");

    let save_dir = fixture.path("extended_live_save");
    session
        .save_to_path(&save_dir)
        .expect("save extended state");

    let sidecar_bytes = fs::read(live_state_path(&save_dir)).expect("sidecar");
    let sidecar = LiveState::from_json(&sidecar_bytes).expect("parse sidecar");
    assert_eq!(sidecar.schema_version, 2);
    assert_eq!(sidecar.characters.len(), 2);
    assert_eq!(sidecar.next_character_id, Some(3));
    let ai = sidecar.ai.as_ref().expect("AI sidecar state");
    assert_eq!(ai.actors.len(), 2);
    let npc_actor = ai
        .actors
        .iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case("ER_BRIG_2"))
        .expect("NPC actor");
    assert_eq!(npc_actor.controllers.len(), 2);
    assert!(matches!(
        npc_actor.controllers[0].kind,
        opensoulbringer::save::live_state::LiveControllerKind::MoveTo { .. }
    ));
    assert!(matches!(
        npc_actor.controllers[1].kind,
        opensoulbringer::save::live_state::LiveControllerKind::LookAt { .. }
    ));
    assert!(
        sidecar
            .combat
            .as_ref()
            .is_some_and(|combat| combat.slots.len() == 1)
    );
    assert!(sidecar.pending_wait.is_some());
    assert!(sidecar.presentation.is_some());
    assert!(
        sidecar
            .script_meta
            .as_ref()
            .is_some_and(|meta| meta.profile_flags.contains_key("mbrigand_wuss"))
    );

    let before = session.game_snapshot();
    let before_npc = before
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "ER_BRIG_2")
        .expect("before NPC");
    assert_eq!(before_npc.ai.animation.as_deref(), Some("Sleep"));
    assert_eq!(before.ai.actors.len(), 2);
    assert!(!before.ai.actors[1].controllers.is_empty());
    assert_eq!(before.combat.actors.len(), 1);

    let mut reloaded = new_session(&fixture, 99);
    reloaded
        .load_from_path(&save_dir)
        .expect("load extended state");
    assert_eq!(reloaded.script_errors(), &[]);

    let after = reloaded.game_snapshot();
    let after_npc = after
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "ER_BRIG_2")
        .expect("after NPC");
    assert_eq!(after_npc.id, npc_id, "character numeric ID survives reload");
    assert_eq!(after_npc.position, before_npc.position);
    assert_eq!(after_npc.facing.to_bits(), before_npc.facing.to_bits());
    assert_eq!(after_npc.profile, "Mbrigand_Wuss");
    assert_eq!(after_npc.model_index, Some(9));
    assert!(!after_npc.visible);
    assert!(after_npc.mcap);
    assert_eq!(after_npc.ai, before_npc.ai, "character AI hooks survive");
    assert_eq!(
        after
            .entities
            .characters
            .iter()
            .find(|character| character.script_id == "P")
            .expect("after P")
            .id,
        player_id
    );

    assert_eq!(
        after.ai.next_actor_id, before.ai.next_actor_id,
        "next_actor_id survives"
    );
    assert_eq!(after.ai.rng_state, before.ai.rng_state, "AI RNG survives");
    assert_eq!(
        after.ai.actors, before.ai.actors,
        "AI actors/controllers survive"
    );
    let npc_stack = after
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name.eq_ignore_ascii_case("ER_BRIG_2"))
        .expect("after NPC actor")
        .controllers
        .clone();
    assert!(matches!(
        npc_stack[0].kind,
        opensoulbringer::ai::ControllerKind::MoveTo(_)
    ));
    assert!(matches!(
        npc_stack[1].kind,
        opensoulbringer::ai::ControllerKind::LookAt(_)
    ));
    assert_eq!(
        after.combat.actors, before.combat.actors,
        "combat slots survive"
    );
    assert_eq!(
        after.ai_combat.combat_rng_state, before.ai_combat.combat_rng_state,
        "combat RNG survives"
    );
    assert_eq!(
        after.presentation, before.presentation,
        "camera/presentation state survives"
    );
    assert_eq!(
        after.scripts.pending_wait, before.scripts.pending_wait,
        "pending wait survives"
    );
    assert_eq!(
        after.script_meta.profile_flags,
        before.script_meta.profile_flags
    );
    assert_eq!(
        after.inventory, before.inventory,
        "inventory/equipment survives"
    );
    assert_eq!(after.quest_log, before.quest_log);
    assert_eq!(after.flags, before.flags);
}

#[test]
fn pending_script_job_cursor_and_clock_wait_round_trip() {
    let fixture = Fixture::new();
    fixture.write_text(
        "data/script/demo.s",
        r#"VIG PendingWait ONESEC
    Wait 1000
    Set gg_after_wait 1
END
"#,
    );
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(3)).expect("session");
    session.load_map("demo").expect("load demo");
    assert!(session.run_vig_now("PendingWait").expect("run vig"));
    let before = session.game_snapshot();
    assert_eq!(before.scripts.pending_job.as_deref(), Some("demo.s"));
    assert_eq!(before.scripts.pending_block.as_deref(), Some("pendingwait"));
    assert_eq!(
        before.scripts.pending_wait,
        Some(PendingWaitSnapshot::Clock { deadline_ms: 1500 })
    );

    let save_dir = fixture.path("pending_job_save");
    session.save_to_path(&save_dir).expect("save pending job");
    let sidecar = LiveState::from_json(&fs::read(live_state_path(&save_dir)).unwrap())
        .expect("parse sidecar");
    assert!(sidecar.pending_job.is_some());

    let mut reloaded =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(3)).expect("reload session");
    reloaded
        .load_from_path(&save_dir)
        .expect("load pending job");
    let after = reloaded.game_snapshot();
    assert_eq!(after.scripts.pending_job.as_deref(), Some("demo.s"));
    assert_eq!(after.scripts.pending_block.as_deref(), Some("pendingwait"));
    assert_eq!(
        after.scripts.pending_wait, before.scripts.pending_wait,
        "clock wait is restored relative to the saved tick"
    );
    assert_eq!(reloaded.flag("gg_after_wait"), None);

    reloaded.advance_ticks(15);
    assert_eq!(
        reloaded.flag("gg_after_wait"),
        Some(1),
        "restored cursor resumes after the restored wait"
    );
    assert!(reloaded.game_snapshot().scripts.pending_job.is_none());
}

#[test]
fn legacy_schema_one_sidecar_still_loads_and_upgrades() {
    let fixture = Fixture::new();
    let save_dir = fixture.path("legacy_input");
    let _session = save_rich_session(&fixture, &save_dir, 5);
    // Build a schema 1 document containing only the original fields.
    let legacy = serde_json::json!({
        "schema_version": 1,
        "player_model": "PC1.BIN",
        "characters": [
            {"name": "P", "profile": "P", "x": 182, "y": 154, "z": 0, "facing": 1.25},
            {"name": "ER_BRIG_2", "profile": "Mbrigand_Wuss", "x": 333, "y": 444, "z": 77, "facing": 2.25},
            {"name": "DEAD_GUARD", "profile": "Mbrigand_Grunt", "x": 800, "y": 900, "z": 12, "facing": -0.75}
        ]
    });
    fs::write(
        live_state_path(&save_dir),
        serde_json::to_vec_pretty(&legacy).unwrap(),
    )
    .unwrap();
    let mut reloaded = new_session(&fixture, 44);
    reloaded
        .load_from_path(&save_dir)
        .expect("load legacy sidecar");
    let (position, facing, profile, _, _) = character_state(&reloaded, "ER_BRIG_2");
    assert_eq!(position, WorldPosition::new(333, 444, 77));
    assert_eq!(facing.to_bits(), 2.25f32.to_bits());
    assert_eq!(profile, "Mbrigand_Wuss");
    let upgraded = fixture.path("legacy_resave");
    reloaded.save_to_path(&upgraded).expect("resave legacy");
    let sidecar =
        LiveState::from_json(&fs::read(live_state_path(&upgraded)).unwrap()).expect("upgraded");
    assert_eq!(sidecar.schema_version, 2);
    assert!(sidecar.ai.is_some());
}

#[test]
fn invalid_extended_sidecar_state_fails_without_mutating_session() {
    let fixture = Fixture::new();
    let save_dir = fixture.path("invalid_extended");
    let _session = save_rich_session(&fixture, &save_dir, 2);
    let base: serde_json::Value =
        serde_json::from_slice(&fs::read(live_state_path(&save_dir)).unwrap()).unwrap();

    let mut target = new_session(&fixture, 12);
    target.load_map("demo").expect("load demo");
    let before = target.game_snapshot().persistent_snapshot();

    let cases: Vec<(&str, Box<dyn Fn(&mut serde_json::Value)>)> = vec![
        (
            "AI target missing",
            Box::new(|value| {
                value["ai"]["actors"][0]["target"] = serde_json::json!(999);
            }),
        ),
        (
            "duplicate character ID",
            Box::new(|value| {
                value["characters"][1]["id"] = value["characters"][0]["id"].clone();
            }),
        ),
        (
            "invalid combat slot",
            Box::new(|value| {
                value["combat"] = serde_json::json!({
                    "rng_state": 1,
                    "slots": [{
                        "actor": 1,
                        "command": "melee_attack",
                        "window_ms": 0.0,
                        "cooldown_ms": 2500.0,
                        "phase": "active",
                        "elapsed_ms": 0.0,
                        "window_remaining_ms": 0.0,
                        "cooldown_remaining_ms": 0.0
                    }]
                });
            }),
        ),
    ];
    for (name, mutate) in cases {
        let mut value = base.clone();
        mutate(&mut value);
        let bad_dir = fixture.path(&format!("bad_sidecar_{}", name.replace(' ', "_")));
        fs::create_dir_all(&bad_dir).unwrap();
        for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
            fs::copy(save_dir.join(file), bad_dir.join(file)).unwrap();
        }
        fs::write(
            live_state_path(&bad_dir),
            serde_json::to_vec_pretty(&value).unwrap(),
        )
        .unwrap();
        let error = target
            .load_from_path(&bad_dir)
            .expect_err("invalid extended sidecar rejected");
        assert!(
            matches!(
                error,
                SessionError::Save(SaveError::Corrupt {
                    file: LIVE_STATE_FILE_NAME,
                    ..
                })
            ),
            "{name}: {error}"
        );
        assert_eq!(
            target.game_snapshot().persistent_snapshot(),
            before,
            "{name} must not mutate the live session"
        );
    }
}

// ---------------------------------------------------------------------------
// Replay determinism with the sidecar present
// ---------------------------------------------------------------------------

fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn replay_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    let mut palette = vec![0u8; 768];
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    fixture.write("data/RPG.PAL", &palette);
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);
    fixture.write_text(
        "data/script/demo.s",
        r#"
SETUP
    AddCharacter P P
    Set gg_setup 1
END

VIG TimedPulse ONESEC && !gg_timed
    Add gg_timed
END
"#,
    );
    fixture.write_text("data/lang.dat", "english e\r\n");
    fixture.write(
        "data/lang/english/E_Stage1.uni",
        &utf16le_bom("e_as0001 - Ash Vo: \"Hello\"\r\ne_tx0001 \"Yes\"\r\n"),
    );
    fixture
}

fn run_replay(fixture: &Fixture, extra: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command.env_remove("SOULBRINGER_GAME_DIR");
    command.env_remove("OPENSOULBRINGER_CONFIG");
    command.env_remove("OPENSOULBRINGER_ENGINE");
    command
        .arg("replay")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root);
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("run opensoulbringer replay")
}

#[test]
fn replay_checkpoints_remain_deterministic_with_live_sidecar_save() {
    let fixture = replay_fixture();
    let inputs = fixture.path("inputs.txt");
    fixture.write_text("inputs.txt", "tick 0 post_message iPing\nwait 3\n");
    let out_a = fixture.path("replay_a");
    let out_b = fixture.path("replay_b");
    let save_a = fixture.path("replay_save_a");
    let save_b = fixture.path("replay_save_b");
    let run = |out: &PathBuf, save: &PathBuf| {
        let output = run_replay(
            &fixture,
            &[
                "--map",
                "demo",
                "--seed",
                "42",
                "--ticks",
                "6",
                "--checkpoint-ticks",
                "0,6",
                "--frames-dir",
                out.to_str().unwrap(),
                "--inputs",
                inputs.to_str().unwrap(),
                "--save-on-exit",
                save.to_str().unwrap(),
                "--quiet",
            ],
        );
        assert!(
            output.status.success(),
            "replay failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&out_a, &save_a);
    run(&out_b, &save_b);

    for tick in [0u64, 6] {
        let name = format!("checkpoint_{tick}.json");
        assert_eq!(
            fs::read(out_a.join(&name)).expect("checkpoint A"),
            fs::read(out_b.join(&name)).expect("checkpoint B"),
            "{name} must stay byte-identical"
        );
    }
    assert_eq!(
        fs::read(out_a.join("meta.json")).expect("meta A"),
        fs::read(out_b.join("meta.json")).expect("meta B"),
        "meta.json must stay byte-identical"
    );
    assert_eq!(
        live_state_path(&save_a).exists(),
        live_state_path(&save_b).exists(),
        "sidecar presence must be deterministic"
    );
    assert_eq!(
        fs::read(live_state_path(&save_a)).expect("sidecar A"),
        fs::read(live_state_path(&save_b)).expect("sidecar B"),
        "sidecar bytes must be deterministic"
    );
}

// ---------------------------------------------------------------------------
// Ignored original-data tests
// ---------------------------------------------------------------------------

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
