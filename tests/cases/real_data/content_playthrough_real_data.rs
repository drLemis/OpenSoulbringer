//! Phase 7 P7.3 ignored original-data content audit and deterministic
//! playthrough segment tests.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test content_playthrough_real_data -- --ignored --nocapture --test-threads=1

use opensoulbringer::config::sha256_hex;
use opensoulbringer::session::{GameSession, GameSnapshot, SessionConfig};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

/// Drive a pending script job with deterministic speech/menu input.
/// Returns the number of ticks spent and whether the job completed.
fn drive_job(session: &mut GameSession, max_ticks: usize) -> (usize, bool) {
    let mut ticks = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() && ticks < max_ticks {
        if session.dialogue().is_speaking() {
            session.skip_speech();
        }
        if session.dialogue().menu_active() {
            let _ = session.choose_row(0);
        }
        session.tick();
        ticks += 1;
    }
    let completed = session.game_snapshot().scripts.pending_job.is_none();
    (ticks, completed)
}

/// Drive a pending script job, picking the listed declared choice indexes for
/// successive menus and declared choice 0 after the list is exhausted.
fn drive_job_declared_choices(
    session: &mut GameSession,
    declared_choices: &[u8],
    max_ticks: usize,
) -> (usize, bool, Vec<u8>) {
    let mut ticks = 0usize;
    let mut menus = Vec::new();
    while session.game_snapshot().scripts.pending_job.is_some() && ticks < max_ticks {
        if session.dialogue().is_speaking() {
            session.skip_speech();
        }
        if session.dialogue().menu_active() {
            let wanted = declared_choices.get(menus.len()).copied().unwrap_or(0);
            menus.push(wanted);
            session.choose_declared(wanted).unwrap_or_else(|error| {
                panic!(
                    "declared choice {wanted} failed at tick {}: {error}",
                    session.tick_count()
                )
            });
        }
        session.tick();
        ticks += 1;
    }
    let completed = session.game_snapshot().scripts.pending_job.is_none();
    (ticks, completed, menus)
}

fn write_discrete_state(snapshot: &GameSnapshot, out: &mut String, include_volatile: bool) {
    writeln!(
        out,
        "map_id={:?}",
        snapshot.map.as_ref().map(|map| map.map_id.as_str())
    )
    .unwrap();
    writeln!(
        out,
        "map_file={:?}",
        snapshot.map.as_ref().map(|map| map.map_file.as_str())
    )
    .unwrap();
    writeln!(out, "flags={:?}", snapshot.flags).unwrap();
    for entry in snapshot.quest_log.entries() {
        writeln!(
            out,
            "quest id={:?} title={:?} body={:?} field_a={} field_b={}",
            entry.id, entry.title, entry.body, entry.field_a, entry.field_b
        )
        .unwrap();
    }
    for character in &snapshot.entities.characters {
        let volatile = if include_volatile {
            format!(
                " profile={:?} pos=({},{},{}) facing_bits={:08x}",
                character.profile,
                character.position.x,
                character.position.y,
                character.position.z,
                character.facing.to_bits()
            )
        } else {
            String::new()
        };
        let identity = if include_volatile {
            format!("id={} ", character.id.0)
        } else {
            String::new()
        };
        writeln!(
            out,
            "character {identity}script_id={:?}{} hp={} max_hp={} secondary={:?} ep={} level={} gold={} flags={} alive={} visible={} serial={}",
            character.script_id,
            volatile,
            character.hp,
            character.max_hp,
            character.secondary,
            character.ep,
            character.level,
            character.gold,
            character.flags,
            character.alive,
            character.visible,
            character.serial_id
        )
        .unwrap();
    }
    writeln!(
        out,
        "item_pool slots={} active={} error={:?}",
        snapshot.inventory.item_pool.slots.len(),
        snapshot
            .inventory
            .item_pool
            .slots
            .iter()
            .filter(|slot| slot.is_some())
            .count(),
        snapshot.inventory.item_pool_error
    )
    .unwrap();
    for item in snapshot.inventory.item_pool.slots.iter().flatten() {
        writeln!(
            out,
            "item pool_index={:?} object_id={:?} name={:?} tag={:?} stack={} charges={} durability={} flags={} identified={} examined={} children={:?}",
            item.pool_index,
            item.object_id,
            item.name,
            item.tag,
            item.stack_count,
            item.charges,
            item.durability,
            item.flags_raw,
            item.identified,
            item.examined,
            item.children
        )
        .unwrap();
    }
    for character in &snapshot.inventory.characters {
        let backpack_used = character
            .backpack
            .slots
            .iter()
            .filter(|slot| slot.is_some())
            .count();
        writeln!(
            out,
            "inventory character={:?} gold={} backpack_capacity={} backpack_used={} held={:?} mirror={:?} left_hand={:?} equipment_slots={:?}",
            character.name,
            character.gold,
            character.backpack.capacity,
            backpack_used,
            character.equipment.held,
            character.equipment.equipped_mirror,
            character.equipment.left_hand,
            character.equipment.slots
        )
        .unwrap();
    }
    for door in &snapshot.entities.doors {
        writeln!(
            out,
            "door name={:?} map={:?} state={:?} flags={} speed_bits={:08x} ratio_bits={:08x} components={}",
            door.name,
            door.map,
            door.state,
            door.flags,
            door.speed.to_bits(),
            door.closed_ratio.to_bits(),
            door.component_count
        )
        .unwrap();
    }
}

fn canonical_state(session: &GameSession) -> String {
    let snapshot = session.game_snapshot();
    let mut out = String::new();
    writeln!(out, "tick={}", snapshot.tick).unwrap();
    writeln!(out, "rng_state={}", snapshot.rng_state).unwrap();
    writeln!(out, "last_random={}", snapshot.last_random).unwrap();
    write_discrete_state(&snapshot, &mut out, true);
    writeln!(
        out,
        "dialogue speaking={} menu_active={} line={:?} widescreen={} queue={:?}",
        snapshot.dialogue.speaking,
        snapshot.dialogue.menu_active,
        snapshot
            .dialogue
            .current_line
            .as_ref()
            .map(|line| line.id.as_str()),
        snapshot.dialogue.widescreen,
        snapshot.dialogue.message_queue
    )
    .unwrap();
    writeln!(
        out,
        "scripts errors={} pending_job={:?} pending_block={:?}",
        snapshot.scripts.error_count, snapshot.scripts.pending_job, snapshot.scripts.pending_block
    )
    .unwrap();
    let persistent = snapshot.persistent_snapshot();
    let persistent_sha = sha256_hex(format!("{persistent:?}").as_bytes());
    writeln!(out, "persistent_snapshot_sha256={persistent_sha}").unwrap();
    out
}

fn reload_equivalence_state(session: &GameSession) -> String {
    let snapshot = session.game_snapshot();
    let mut out = String::new();
    write_discrete_state(&snapshot, &mut out, false);
    out
}

fn run_eriv_arrival_segment(root: &Path, seed: u64) -> String {
    let mut session =
        GameSession::new(SessionConfig::new(root).with_seed(seed)).expect("segment session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    session.tick();
    assert!(session.flag("gd_PLAYED_INTRO").is_some());
    assert_eq!(session.presentation().fade.level, 100);

    let (ticks, completed) = drive_job(&mut session, 900);
    assert!(completed, "ferry job did not complete within 900 ticks");
    assert_eq!(session.script_errors(), &[]);
    assert!(session.flag("gd_ALLIS_LOCKED_DOOR").is_some());
    assert_eq!(
        session
            .quest_log()
            .entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ql001", "ql002"]
    );
    for id in ["ql001", "ql002"] {
        let entry = session.quest_log().get(id).expect("active eriv quest");
        assert_eq!((entry.field_a, entry.field_b), (1, 0));
        assert!(!entry.is_completed());
    }
    assert_eq!(session.quest_log().active_count(), 2);
    assert_eq!(session.quest_log().completed_count(), 0);

    session.advance_ticks(100);
    assert_eq!(session.script_errors(), &[]);
    let canonical = canonical_state(&session);
    eprintln!(
        "SEGMENT 1 eriv arrival: ferry_ticks={ticks} total_ticks={} canonical_bytes={} sha256={}",
        session.tick_count(),
        canonical.len(),
        sha256_hex(canonical.as_bytes())
    );
    canonical
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_arrival_segment_is_deterministic() {
    let root = game_root();
    let first = run_eriv_arrival_segment(&root, 7);
    let second = run_eriv_arrival_segment(&root, 7);
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "eriv arrival canonical state must be byte-identical across fresh sessions"
    );
    assert!(first.contains("persistent_snapshot_sha256="));
}

fn backpack_item_id(
    session: &GameSession,
    character: &str,
    object_id: &str,
) -> Option<opensoulbringer::inventory::ItemId> {
    session
        .character_inventory(character)?
        .backpack
        .find_by_id(session.items(), session.item_db(), object_id)
        .ok()
        .flatten()
}

fn temp_save_dir(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "opensoulbringer_content_playthrough_{label}_{}",
        std::process::id()
    ))
}

fn run_eriv_talk_item_save_segment(root: &Path, seed: u64, label: &str) -> String {
    let mut session =
        GameSession::new(SessionConfig::new(root).with_seed(seed)).expect("segment session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    session.tick();
    let (ferry_ticks, completed) = drive_job(&mut session, 900);
    assert!(completed, "ferry job did not complete");
    assert_eq!(session.script_errors(), &[]);
    assert!(session.quest_log().get("ql001").is_some());
    assert!(session.quest_log().get("ql002").is_some());

    // Gift dialogue path: kill the brigand and interact with ALLIS.
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill brigand");
    session.post_message("iALLIS").expect("post iALLIS");
    session.tick();
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "TalkToAllis dialogue did not start"
    );
    let (talk_ticks, completed) = drive_job(&mut session, 300);
    assert!(completed, "TalkToAllis gift flow did not complete");
    assert_eq!(session.script_errors(), &[]);
    let completed_ql001 = session
        .quest_log()
        .get("ql001")
        .expect("ql001 remains in the log after QLRemove");
    assert!(completed_ql001.is_completed());
    assert_eq!(completed_ql001.field_a, 0);
    assert_eq!(completed_ql001.field_b, 0);
    assert_eq!(completed_ql001.title, "qlt001");
    assert_eq!(completed_ql001.body, "qlb001");
    let active_ql002 = session
        .quest_log()
        .get("ql002")
        .expect("ql002 remains active after TalkToAllis");
    assert!(!active_ql002.is_completed());
    assert_eq!((active_ql002.field_a, active_ql002.field_b), (1, 0));
    assert_eq!(session.quest_log().active_count(), 1);
    assert_eq!(session.quest_log().completed_count(), 1);
    assert!(session.flag("gt_ALLIS_GIVEN_RUNE_OF_KNIVES").is_some());

    // Item use: award a real apple and a real armor piece, heal HP, then equip.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.max_hp = 100;
        player.set_hp(40);
    }
    session
        .execute_action("AwardOb", &["P", "apple", "apple", "2"])
        .expect("award apple");
    let apple = backpack_item_id(&session, "P", "apple").expect("apple in P backpack");
    let apple_before = session
        .items()
        .get_active(apple)
        .expect("apple active before use")
        .stack_count;
    assert!(
        apple_before >= 2,
        "expected awarded apple stack, got {apple_before}"
    );
    let use_outcome = session
        .use_item("P", "apple")
        .expect("use apple")
        .expect("apple has item-use spec");
    assert_eq!(use_outcome.spec.action_id, 0);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("player")
            .hp,
        60
    );
    assert_eq!(
        session
            .items()
            .get_active(apple)
            .expect("apple still active")
            .stack_count,
        apple_before - 1
    );
    session
        .execute_action("AwardOb", &["P", "ar_plt_hd_merc", "Merc Helm"])
        .expect("award merc helm");
    let helm = backpack_item_id(&session, "P", "ar_plt_hd_merc").expect("merc helm in P backpack");
    let equip = session.equip_item("P", helm).expect("equip merc helm");
    let inventory = session.character_inventory("P").expect("P inventory");
    assert_eq!(inventory.equipment.slots[equip.slot], Some(helm));

    let save_dir = temp_save_dir(label);
    let _ = fs::remove_dir_all(&save_dir);
    session.take_pending_events();
    session.reset_dialogue_transient();
    let before_reload_state = reload_equivalence_state(&session);
    let before_canonical = canonical_state(&session);
    session.save_to_path(&save_dir).expect("save segment");
    let save_hashes: Vec<String> = ["s_main.sav", "s_script.sav", "s_ai.sav"]
        .iter()
        .map(|file| {
            let bytes = fs::read(save_dir.join(file))
                .unwrap_or_else(|err| panic!("read saved {file} in {}: {err}", save_dir.display()));
            format!("{file}={}", sha256_hex(&bytes))
        })
        .collect();

    let mut reloaded =
        GameSession::new(SessionConfig::new(root).with_seed(seed + 100)).expect("reload session");
    reloaded
        .load_from_path(&save_dir)
        .expect("load saved segment");
    assert_eq!(reloaded.script_errors(), &[]);
    let after_reload_state = reload_equivalence_state(&reloaded);
    assert_eq!(
        before_reload_state, after_reload_state,
        "saved segment persisted discrete state must reload equivalently"
    );
    let after_canonical = canonical_state(&reloaded);
    let _ = fs::remove_dir_all(&save_dir);

    let combined = format!(
        "BEFORE\n{before_canonical}AFTER_RELOAD\n{after_canonical}SAVE_FILES {save_hashes:?}\n"
    );
    eprintln!(
        "SEGMENT 2 eriv talk/item/save: ferry_ticks={ferry_ticks} talk_ticks={talk_ticks} canonical_bytes={} sha256={} save_files={save_hashes:?}",
        combined.len(),
        sha256_hex(combined.as_bytes())
    );
    combined
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_talk_item_save_segment_is_deterministic() {
    let root = game_root();
    let first = run_eriv_talk_item_save_segment(&root, 11, "seg2_a");
    let second = run_eriv_talk_item_save_segment(&root, 11, "seg2_b");
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "eriv talk/item/save reload canonical state must be byte-identical across fresh runs"
    );
}

fn place_player_on_character(session: &mut GameSession, target: &str) {
    let target_position = session
        .entities()
        .find_character_by_name(target)
        .unwrap_or_else(|| panic!("target character {target}"))
        .position;
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P")
        .position = target_position;
}

fn run_quest_chain_segment(root: &Path, seed: u64, label: &str) -> String {
    let mut session =
        GameSession::new(SessionConfig::new(root).with_seed(seed)).expect("chain session");
    // Normal new-game startup runs InitialSetup from eriv SETUP; this fresh
    // session jumps directly to nforest, so run the same global initialization
    // once before loading the map.
    session
        .run_vig_now("InitialSetup")
        .expect("InitialSetup bootstrap");
    assert_eq!(session.script_errors(), &[], "InitialSetup must be clean");

    // Reach the Andrus house state that offers the hex-compass gift and
    // temple-of-shadows quest, then load nforest where Andrus is placed.
    session.set_flag("mj_SLEPT_AT_ANDRUS", 0);
    session.set_flag("f_PLAYED_INTRO_PUB_VIG", 0);
    session.load_map("nforest").expect("load nforest");
    assert_eq!(session.script_errors(), &[], "nforest SETUP must be clean");
    session
        .execute_action("Gold+", &["P", "200"])
        .expect("award 200 gold");
    place_player_on_character(&mut session, "ANDRUS");
    assert!(session.quest_log().get("ql012").is_none());

    // nforest.s TalkToAndrus choice 6 gives the magic compass and adds ql012;
    // choice 0 then exits the conversation.
    session
        .post_message("iANDRUS")
        .expect("post iANDRUS on nforest");
    session.tick();
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "TalkToAndrus did not start after iANDRUS"
    );
    assert_eq!(
        session.game_snapshot().scripts.pending_block.as_deref(),
        Some("talktoandrus")
    );
    let (andrus_ticks, andrus_completed, andrus_menus) =
        drive_job_declared_choices(&mut session, &[6, 0], 900);
    assert!(
        andrus_completed,
        "TalkToAndrus did not complete within 900 ticks; errors={:?}",
        session.script_errors()
    );
    assert_eq!(session.script_errors(), &[]);
    assert_eq!(andrus_menus, vec![6, 0]);
    assert!(session.flag("mj_HEX_COMPASS").is_some());
    assert!(session.flag("gt_QL012").is_some());
    let active_ql012 = session
        .quest_log()
        .get("ql012")
        .expect("ql012 active after nforest choice 6");
    assert_eq!(active_ql012.title, "qlt012");
    assert_eq!(active_ql012.body, "qlb012");
    assert_eq!((active_ql012.field_a, active_ql012.field_b), (1, 0));
    assert!(!active_ql012.is_completed());
    assert_eq!(session.quest_log().active_count(), 1);
    assert_eq!(session.quest_log().completed_count(), 0);

    // faith1.s TalkToElric choice 5 deletes ql012 (QLDelete) and adds ql013.
    session.load_map("faith1").expect("load faith1");
    assert_eq!(session.script_errors(), &[], "faith1 SETUP must be clean");
    place_player_on_character(&mut session, "ELRIC");
    session
        .post_message("iELRIC")
        .expect("post iELRIC on faith1");
    session.tick();
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "TalkToElric did not start after iELRIC"
    );
    assert_eq!(
        session.game_snapshot().scripts.pending_block.as_deref(),
        Some("talktoelric")
    );
    let (elric_ticks, elric_completed, elric_menus) =
        drive_job_declared_choices(&mut session, &[5, 0], 900);
    assert!(
        elric_completed,
        "TalkToElric did not complete within 900 ticks; errors={:?}",
        session.script_errors()
    );
    assert_eq!(session.script_errors(), &[]);
    assert_eq!(elric_menus, vec![5, 0]);
    assert!(session.flag("gt_QL012").is_none());
    assert!(session.flag("gt_QL013").is_some());
    assert!(
        session.quest_log().get("ql012").is_none(),
        "QLDelete must remove ql012 from the quest log"
    );
    let active_ql013 = session
        .quest_log()
        .get("ql013")
        .expect("ql013 active after faith1 choice 5");
    assert_eq!(active_ql013.title, "qlt013");
    assert_eq!(active_ql013.body, "qlb013");
    assert_eq!((active_ql013.field_a, active_ql013.field_b), (1, 0));
    assert!(!active_ql013.is_completed());
    assert_eq!(session.quest_log().active_count(), 1);
    assert_eq!(session.quest_log().completed_count(), 0);

    // stemptop.s SETUP marks the temple quest complete with QLRemove.
    session.load_map("stemptop").expect("load stemptop");
    assert_eq!(session.script_errors(), &[], "stemptop SETUP must be clean");
    assert!(session.quest_log().get("ql012").is_none());
    let completed_ql013 = session
        .quest_log()
        .get("ql013")
        .expect("ql013 remains in the log after QLRemove");
    assert!(completed_ql013.is_completed());
    assert_eq!(completed_ql013.field_a, 0);
    assert_eq!(completed_ql013.field_b, 0);
    assert_eq!(completed_ql013.title, "qlt013");
    assert_eq!(completed_ql013.body, "qlb013");
    assert_eq!(session.quest_log().active_count(), 0);
    assert_eq!(session.quest_log().completed_count(), 1);

    let save_dir = temp_save_dir(label);
    let _ = fs::remove_dir_all(&save_dir);
    session.take_pending_events();
    session.reset_dialogue_transient();
    let before_reload_state = reload_equivalence_state(&session);
    let before_canonical = canonical_state(&session);
    session.save_to_path(&save_dir).expect("save chain segment");
    let save_hashes: Vec<String> = ["s_main.sav", "s_script.sav", "s_ai.sav"]
        .iter()
        .map(|file| {
            let bytes = fs::read(save_dir.join(file))
                .unwrap_or_else(|err| panic!("read saved {file} in {}: {err}", save_dir.display()));
            format!("{file}={}", sha256_hex(&bytes))
        })
        .collect();

    let mut reloaded =
        GameSession::new(SessionConfig::new(root).with_seed(seed + 100)).expect("reload session");
    reloaded
        .load_from_path(&save_dir)
        .expect("load saved chain segment");
    assert_eq!(reloaded.script_errors(), &[]);
    assert_eq!(
        session.quest_log(),
        reloaded.quest_log(),
        "completed quest state must survive save/load"
    );
    let reloaded_quest = reloaded.quest_log().get("ql013").expect("reloaded ql013");
    assert!(reloaded_quest.is_completed());
    assert_eq!((reloaded_quest.field_a, reloaded_quest.field_b), (0, 0));
    assert_eq!(reloaded_quest.title, "qlt013");
    assert_eq!(reloaded_quest.body, "qlb013");
    assert!(reloaded.quest_log().get("ql012").is_none());
    let after_reload_state = reload_equivalence_state(&reloaded);
    assert_eq!(
        before_reload_state, after_reload_state,
        "saved quest chain discrete state must reload equivalently"
    );
    let after_canonical = canonical_state(&reloaded);
    let _ = fs::remove_dir_all(&save_dir);

    let combined = format!(
        "BEFORE\n{before_canonical}AFTER_RELOAD\n{after_canonical}SAVE_FILES {save_hashes:?}\n"
    );
    eprintln!(
        "SEGMENT 3 quest chain ql012/ql013 nforest->faith1->stemptop: andrus_ticks={andrus_ticks} elric_ticks={elric_ticks} canonical_bytes={} sha256={} save_files={save_hashes:?}",
        combined.len(),
        sha256_hex(combined.as_bytes())
    );
    combined
}
#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_quest_chain_ql012_ql013_nforest_faith1_stemptop_is_deterministic() {
    let root = game_root();
    let first = run_quest_chain_segment(&root, 23, "chain_ql012_ql013_a");
    let second = run_quest_chain_segment(&root, 23, "chain_ql012_ql013_b");
    assert_eq!(
        first.as_bytes(),
        second.as_bytes(),
        "quest chain canonical state and save hashes must be byte-identical across fresh runs"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_generated_save_reload_gap_diagnostic() {
    let root = game_root();
    let seed = 11;
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(seed)).expect("session");
    session.load_map("eriv").expect("load eriv");
    session.tick();
    let (_, completed) = drive_job(&mut session, 900);
    assert!(completed, "ferry job did not complete");
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill brigand");
    session.post_message("iALLIS").expect("post iALLIS");
    session.tick();
    let (_, completed) = drive_job(&mut session, 300);
    assert!(completed, "TalkToAllis did not complete");
    assert_eq!(session.script_errors(), &[]);

    let before = session.game_snapshot();
    let save_dir = temp_save_dir("reload_gap");
    let _ = fs::remove_dir_all(&save_dir);
    session.save_to_path(&save_dir).expect("save");
    let mut reloaded =
        GameSession::new(SessionConfig::new(&root).with_seed(seed + 100)).expect("reload session");
    reloaded.load_from_path(&save_dir).expect("load");
    let after = reloaded.game_snapshot();

    let mut gaps = Vec::new();
    let before_p = before
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "P");
    let after_p = after
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "P");
    if before_p.map(|character| character.facing.to_bits())
        != after_p.map(|character| character.facing.to_bits())
    {
        gaps.push(format!(
            "P facing before={:?} after={:?}",
            before_p.map(|character| character.facing),
            after_p.map(|character| character.facing)
        ));
    }
    let before_allis = before
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "ALLIS");
    let after_allis = after
        .entities
        .characters
        .iter()
        .find(|character| character.script_id == "ALLIS");
    if before_allis.map(|character| character.position)
        != after_allis.map(|character| character.position)
    {
        gaps.push(format!(
            "ALLIS position before={:?} after={:?}",
            before_allis.map(|character| character.position),
            after_allis.map(|character| character.position)
        ));
    }
    if before_allis.map(|character| character.profile.as_str())
        != after_allis.map(|character| character.profile.as_str())
    {
        gaps.push(format!(
            "ALLIS profile before={:?} after={:?}",
            before_allis.map(|character| character.profile.as_str()),
            after_allis.map(|character| character.profile.as_str())
        ));
    }
    let before_keys: BTreeMap<&str, &[String]> = before
        .entities
        .doors
        .iter()
        .map(|door| (door.name.as_str(), door.keys.as_slice()))
        .collect();
    let after_keys: BTreeMap<&str, &[String]> = after
        .entities
        .doors
        .iter()
        .map(|door| (door.name.as_str(), door.keys.as_slice()))
        .collect();
    if before_keys != after_keys {
        gaps.push(format!(
            "door keys before={before_keys:?} after={after_keys:?}"
        ));
    }
    if before.ai.actors.len() != after.ai.actors.len() {
        gaps.push(format!(
            "AI actors before={} after={}",
            before.ai.actors.len(),
            after.ai.actors.len()
        ));
    }
    if before.scripts.current_script != after.scripts.current_script {
        gaps.push(format!(
            "current_script before={:?} after={:?}",
            before.scripts.current_script, after.scripts.current_script
        ));
    }
    if before.scripts.player_model != after.scripts.player_model {
        gaps.push(format!(
            "player_model before={:?} after={:?}",
            before.scripts.player_model, after.scripts.player_model
        ));
    }
    eprintln!("KNOWN GENERATED-SAVE RELOAD GAPS: {gaps:#?}");
    assert!(gaps.is_empty(), "generated-save reload gaps: {gaps:#?}");
    assert_eq!(
        reload_equivalence_state(&session),
        reload_equivalence_state(&reloaded),
        "persisted discrete fields must still match across reload"
    );
    let _ = fs::remove_dir_all(&save_dir);
}
