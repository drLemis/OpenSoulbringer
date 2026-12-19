//! Ignored real-data tests for the debug console backend (#129 and #130).
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --locked --features real-data --test real_data debug_console_real_data -- --ignored --nocapture

use std::path::{Path, PathBuf};

use opensoulbringer::app::console::DebugConsoleState;
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{DoorState, WorldPosition};
use opensoulbringer::inventory::{AfflictionKind, ItemEffectEvent, SpellSchool};
use opensoulbringer::session::{
    DebugCommandOutput, DebugConsoleEffect, GameSession, SessionConfig, SessionEvent,
};
use winit::keyboard::KeyCode;

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn real_session(root: &Path, seed: u64) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root).with_seed(seed)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(
        session.script_errors(),
        &[],
        "fresh eriv load must not record script errors"
    );
    assert!(
        session.character_inventory("P").is_some(),
        "eriv setup creates P inventory"
    );
    session
}

fn run(session: &mut GameSession, command: &str) -> DebugCommandOutput {
    session.execute_debug_command(command)
}

fn joined(output: &DebugCommandOutput) -> String {
    output.lines.join("\n")
}

fn assert_ok(session: &mut GameSession, command: &str) -> DebugCommandOutput {
    let output = run(session, command);
    assert!(
        !output.lines.iter().any(|line| line.starts_with("error: ")),
        "{command} failed: {:?}",
        output.lines
    );
    output
}

fn assert_err(session: &mut GameSession, command: &str) -> DebugCommandOutput {
    let output = run(session, command);
    assert!(
        output
            .lines
            .first()
            .is_some_and(|line| line.starts_with("error: ")),
        "{command} should fail with an error: prefix: {:?}",
        output.lines
    );
    output
}

fn player_position(session: &GameSession) -> WorldPosition {
    session
        .entities()
        .find_character_by_name("P")
        .expect("player P")
        .position
}

fn backpack_count(session: &GameSession, object_id: &str) -> u32 {
    session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .count_item_recursive(session.items(), session.item_db(), object_id)
        .expect("count backpack item")
}

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

fn character_mana(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .secondary[0]
}

fn assert_step(session: &mut GameSession, command: &str, ticks: u32) -> DebugCommandOutput {
    let tick_before = session.tick_count();
    let output = assert_ok(session, command);
    assert_eq!(
        output.effect,
        DebugConsoleEffect::Step(ticks),
        "{command}: {:?}",
        output.lines
    );
    assert!(
        joined(&output).contains(&format!("Stepping {ticks} tick(s).")),
        "{command}: {:?}",
        output.lines
    );
    assert_eq!(
        session.tick_count(),
        tick_before,
        "{command} must return Step(ticks) without advancing the session"
    );
    session.advance_ticks(u64::from(ticks));
    assert_eq!(session.tick_count(), tick_before + u64::from(ticks));
    output
}

fn drive_pending_job_with_session(session: &mut GameSession, max_ticks: usize) {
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
    assert!(
        session.game_snapshot().scripts.pending_job.is_none(),
        "script job did not finish within {max_ticks} ticks; errors={:?}",
        session.script_errors()
    );
    assert_eq!(
        session.script_errors(),
        &[],
        "script job must complete without script errors"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_debug_core_items_quests_flags_and_maps() {
    let root = game_root();
    let mut session = real_session(&root, 12_901);

    // Core status/pos on the real eriv map.
    let map_identity = {
        let world = session.map().expect("world");
        let entry = world.entry();
        (
            entry.level.clone(),
            entry.code.clone(),
            entry.map_file.clone(),
            world.dimensions(),
        )
    };
    let (level, code, map_file, (width, height)) = map_identity;

    let status = assert_ok(&mut session, "status");
    let status_text = joined(&status);
    assert!(
        status_text.contains(&format!("map: level={level} code={code} file={map_file}")),
        "status map mismatch: {status_text}"
    );
    let start_pos = player_position(&session);
    assert!(
        status_text.contains(&format!(
            "raw={},{},{}",
            start_pos.x, start_pos.y, start_pos.z
        )),
        "status player raw mismatch: {status_text}"
    );
    assert!(status_text.contains("player: tile="));
    assert!(status_text.contains("hp="));
    assert!(status_text.contains("mana="));
    assert!(status_text.contains("pending: job="));

    let pos = assert_ok(&mut session, "pos");
    let pos_text = joined(&pos);
    assert!(pos_text.contains(&format!("map: level={level} code={code} file={map_file}")));
    assert!(pos_text.contains(&format!(
        "raw: x={} y={} z={}",
        start_pos.x, start_pos.y, start_pos.z
    )));
    assert!(pos_text.contains("tile: x="));
    assert!(pos_text.contains("facing: "));
    assert!(pos_text.contains("walkable: "));
    assert!(pos_text.contains(&format!("map_size: {width}x{height}")));

    // Items: find, add default/count, list, remove, and clear errors.
    let find_apple = assert_ok(&mut session, "item find apple");
    let find_apple_text = joined(&find_apple);
    assert!(find_apple_text.contains("apple"), "{find_apple_text}");
    assert!(find_apple_text.contains("name_key="), "{find_apple_text}");
    let find_scroll = assert_ok(&mut session, "item find mscroll_fireball");
    assert!(
        joined(&find_scroll).contains("mscroll_fireball"),
        "{}",
        joined(&find_scroll)
    );
    let find_none = assert_ok(&mut session, "item find zz_no_such_item");
    assert!(joined(&find_none).contains("no items matching"));
    assert_err(&mut session, "item find apple 0");
    assert_err(&mut session, "item find apple 999");
    assert_err(&mut session, "item add no_such_item");
    assert_err(&mut session, "item add apple 0");
    assert_err(&mut session, "item remove apple");

    let scroll_before = backpack_count(&session, "mscroll_fireball");
    let apple_before = backpack_count(&session, "apple");
    assert_eq!(
        scroll_before, 0,
        "fresh eriv P starts without fireball scrolls"
    );
    assert_eq!(apple_before, 0, "fresh eriv P starts without apples");
    let added_scroll = assert_ok(&mut session, "item add mscroll_fireball 2");
    assert!(
        joined(&added_scroll).contains("added 2x mscroll_fireball to P"),
        "{}",
        joined(&added_scroll)
    );
    assert_eq!(backpack_count(&session, "mscroll_fireball"), 2);
    let added_default = assert_ok(&mut session, "item add apple");
    assert!(
        joined(&added_default).contains("added 1x apple to P"),
        "{}",
        joined(&added_default)
    );
    assert_eq!(backpack_count(&session, "apple"), 1);

    let list = assert_ok(&mut session, "item list");
    let list_text = joined(&list);
    assert!(list_text.contains("inventory P:"), "{list_text}");
    assert!(list_text.contains("object_id=mscroll_fireball"));
    assert!(list_text.contains("object_id=apple"));

    let removed_scroll = assert_ok(&mut session, "item remove mscroll_fireball 2");
    assert!(
        joined(&removed_scroll).contains("removed 2x mscroll_fireball from P"),
        "{}",
        joined(&removed_scroll)
    );
    assert_eq!(backpack_count(&session, "mscroll_fireball"), 0);
    let removed_apple = assert_ok(&mut session, "item remove apple");
    assert!(
        joined(&removed_apple).contains("removed 1x apple from P"),
        "{}",
        joined(&removed_apple)
    );
    assert_eq!(backpack_count(&session, "apple"), 0);
    let list_after = assert_ok(&mut session, "item list");
    let list_after_text = joined(&list_after);
    assert!(!list_after_text.contains("object_id=mscroll_fireball"));
    assert!(!list_after_text.contains("object_id=apple"));
    assert_err(&mut session, "item remove mscroll_fireball");

    // Quests: add quoted, update, complete, reactivate, delete, and log sync.
    let quest_add = assert_ok(
        &mut session,
        r#"quest add dbg_console_q1 "Console Quest" "Console Body""#,
    );
    assert!(
        joined(&quest_add).contains("added quest 'dbg_console_q1'"),
        "{}",
        joined(&quest_add)
    );
    {
        let entry = session
            .quest_log()
            .get("dbg_console_q1")
            .expect("added quest");
        assert_eq!((entry.field_a, entry.field_b), (1, 0));
        assert_eq!(entry.title, "Console Quest");
        assert_eq!(entry.body, "Console Body");
        assert!(!entry.is_completed());
    }
    let quest_list = assert_ok(&mut session, "quest list");
    assert!(
        joined(&quest_list)
            .contains("[dbg_console_q1] state=active field_b=0 title=\"Console Quest\""),
        "{}",
        joined(&quest_list)
    );
    let quest_show = assert_ok(&mut session, "quest show dbg_console_q1");
    let quest_show_text = joined(&quest_show);
    assert!(quest_show_text.contains("state: active (field_a=1, field_b=0)"));
    assert!(quest_show_text.contains("title: Console Quest"));
    assert!(quest_show_text.contains("body: Console Body"));

    let quest_update = assert_ok(
        &mut session,
        r#"quest add dbg_console_q1 "Updated Quest" "Updated Body""#,
    );
    assert!(
        joined(&quest_update).contains("updated quest 'dbg_console_q1'"),
        "{}",
        joined(&quest_update)
    );
    {
        let entry = session
            .quest_log()
            .get("dbg_console_q1")
            .expect("updated quest");
        assert_eq!(entry.title, "Updated Quest");
        assert_eq!(entry.body, "Updated Body");
    }

    let quest_complete = assert_ok(&mut session, "quest complete dbg_console_q1");
    assert!(
        joined(&quest_complete).contains("completed quest 'dbg_console_q1'"),
        "{}",
        joined(&quest_complete)
    );
    {
        let entry = session
            .quest_log()
            .get("dbg_console_q1")
            .expect("completed quest");
        assert!(entry.is_completed());
        assert_eq!(entry.field_a, 0);
        assert_eq!(entry.field_b, 0);
        assert_eq!(entry.title, "Updated Quest");
    }
    assert!(
        joined(&assert_ok(&mut session, "quest list"))
            .contains("[dbg_console_q1] state=completed field_b=0 title=\"Updated Quest\"")
    );

    let quest_reactivate = assert_ok(
        &mut session,
        r#"quest add dbg_console_q1 "Reactivated Quest" "Fresh Body""#,
    );
    assert!(
        joined(&quest_reactivate).contains("updated quest 'dbg_console_q1'"),
        "{}",
        joined(&quest_reactivate)
    );
    {
        let entry = session
            .quest_log()
            .get("dbg_console_q1")
            .expect("reactivated quest");
        assert!(!entry.is_completed());
        assert_eq!((entry.field_a, entry.field_b), (1, 0));
        assert_eq!(entry.title, "Reactivated Quest");
    }

    let quest_delete = assert_ok(&mut session, "quest delete dbg_console_q1");
    assert!(
        joined(&quest_delete).contains("deleted quest 'dbg_console_q1'"),
        "{}",
        joined(&quest_delete)
    );
    assert!(session.quest_log().get("dbg_console_q1").is_none());
    assert!(!joined(&assert_ok(&mut session, "quest list")).contains("dbg_console_q1"));
    assert_err(&mut session, "quest show dbg_console_q1");
    assert_err(&mut session, "quest complete dbg_console_q1");
    assert_err(&mut session, "quest delete dbg_console_q1");

    // Flags: custom lifecycle plus f_ATTUNED_* spellbook synchronization.
    let flag_set = assert_ok(&mut session, "flag set dbg_console_flag 42");
    assert!(
        joined(&flag_set).contains("dbg_console_flag: <not set> -> 42"),
        "{}",
        joined(&flag_set)
    );
    assert_eq!(session.flag("dbg_console_flag"), Some(42));
    assert!(
        joined(&assert_ok(&mut session, "flag get dbg_console_flag"))
            .contains("dbg_console_flag = 42")
    );
    let flag_list = assert_ok(&mut session, "flag list dbg_console_");
    assert!(
        joined(&flag_list).contains("dbg_console_flag=42"),
        "{}",
        joined(&flag_list)
    );
    let flag_remove = assert_ok(&mut session, "flag remove dbg_console_flag");
    assert!(
        joined(&flag_remove).contains("removed flag 'dbg_console_flag' (was 42)"),
        "{}",
        joined(&flag_remove)
    );
    assert_eq!(session.flag("dbg_console_flag"), None);
    assert!(joined(&assert_ok(&mut session, "flag get dbg_console_flag")).contains("<not set>"));
    assert!(
        joined(&assert_ok(&mut session, "flag remove dbg_console_flag")).contains("was not set")
    );
    assert_err(&mut session, "flag set dbg_console_flag 99999");

    let attune_flag = assert_ok(&mut session, "flag set f_ATTUNED_DREAMS");
    assert!(
        joined(&attune_flag).contains("f_ATTUNED_DREAMS: <not set> -> 0"),
        "{}",
        joined(&attune_flag)
    );
    assert!(session.flag("f_ATTUNED_DREAMS").is_some());
    assert!(
        session
            .spellbook("P")
            .attuned_schools
            .contains(&SpellSchool::Dreams),
        "f_ATTUNED_DREAMS flag must attune P to Dreams"
    );
    let magic_list = assert_ok(&mut session, "magic list Dreams P");
    let magic_list_text = joined(&magic_list);
    assert!(
        magic_list_text.contains("action_id=290"),
        "{magic_list_text}"
    );
    assert!(
        magic_list_text.contains("action_id=320"),
        "{magic_list_text}"
    );
    assert!(
        magic_list_text.contains("learned=true"),
        "{magic_list_text}"
    );
    let remove_attuned = assert_ok(&mut session, "flag remove f_ATTUNED_DREAMS");
    assert!(
        joined(&remove_attuned).contains("removed flag 'f_ATTUNED_DREAMS'"),
        "{}",
        joined(&remove_attuned)
    );
    assert_eq!(session.flag("f_ATTUNED_DREAMS"), None);
    {
        let book = session.spellbook("P");
        assert!(!book.attuned_schools.contains(&SpellSchool::Dreams));
        assert!(!book.learned_spells.contains(&290));
        assert!(!book.learned_spells.contains(&320));
    }

    // Map listing, info, teleports, goto, travel, and fresh load.
    let maps = assert_ok(&mut session, "map list");
    let maps_text = joined(&maps);
    assert_eq!(session.maps().entries().len(), 58);
    assert!(
        maps_text.starts_with("maps: 58 entry(ies), showing 50"),
        "{maps_text}"
    );
    assert!(maps_text.contains("eriv code=ER"));
    assert!(maps_text.contains("(active)"));
    assert!(maps_text.contains("... 8 more"), "{maps_text}");
    let maps_market = assert_ok(&mut session, "map list market");
    let maps_market_text = joined(&maps_market);
    assert!(maps_market_text.contains("market "));
    assert!(maps_market_text.contains("market1"));
    assert!(joined(&assert_ok(&mut session, "map list zz_no_such_map")).contains("no maps"));

    let info = assert_ok(&mut session, "map info");
    let info_text = joined(&info);
    let (spos_count, tele_count) = {
        let world = session.map().expect("world");
        (world.text().spos.len(), world.text().tele.len())
    };
    assert!(info_text.contains(&format!("map: level={level} code={code}")));
    assert!(info_text.contains(&format!("dimensions: {width}x{height}")));
    assert!(info_text.contains(&format!("points: spos={spos_count} tele={tele_count}")));
    assert!(info_text.contains("player: tile="));

    let tile_x = start_pos.x / 256;
    let tile_y = start_pos.y / 256;
    let expected_tile_x = tile_x * 256;
    let expected_tile_y = tile_y * 256;
    let tp_tile = assert_ok(&mut session, &format!("tp {tile_x} {tile_y}"));
    assert!(joined(&tp_tile).contains(&format!("raw={expected_tile_x},{expected_tile_y},")));
    let pos_after_tile = assert_ok(&mut session, "pos");
    let pos_after_tile_text = joined(&pos_after_tile);
    assert!(
        pos_after_tile_text.contains(&format!("raw: x={expected_tile_x} y={expected_tile_y} z="))
    );
    assert!(pos_after_tile_text.contains(&format!("tile: x={tile_x}.000 y={tile_y}.000")));
    let after_tile = player_position(&session);
    assert_eq!(
        (after_tile.x, after_tile.y),
        (expected_tile_x, expected_tile_y)
    );

    let tp_raw = assert_ok(
        &mut session,
        &format!("tp --raw {} {}", start_pos.x, start_pos.y),
    );
    assert!(joined(&tp_raw).contains(&format!("raw={},{},", start_pos.x, start_pos.y)));
    let pos_after_raw = assert_ok(&mut session, "pos");
    let pos_after_raw_text = joined(&pos_after_raw);
    assert!(pos_after_raw_text.contains(&format!("raw: x={} y={} z=", start_pos.x, start_pos.y)));
    let after_raw = player_position(&session);
    assert_eq!((after_raw.x, after_raw.y), (start_pos.x, start_pos.y));
    assert_err(&mut session, "tp 999999 0");

    let named_point = {
        let world = session.map().expect("world");
        let text = world.text();
        text.spos.iter().chain(text.tele.iter()).find_map(|point| {
            if point.id.trim().is_empty() {
                return None;
            }
            let x = point
                .x
                .saturating_add(i32::from(point.size_a) / 2)
                .clamp(0, i32::from(u16::MAX)) as u16;
            let y = point
                .y
                .saturating_add(i32::from(point.size_b) / 2)
                .clamp(0, i32::from(u16::MAX)) as u16;
            if !world.walkable_for_actor_at(i32::from(x), i32::from(y)) {
                return None;
            }
            let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
            Some((point.id.clone(), x, y, z, point.angle))
        })
    };
    let (point_id, point_x, point_y, point_z, point_angle) =
        named_point.expect("eriv has a walkable spos/tele named point");
    let goto = assert_ok(&mut session, &format!("goto {point_id}"));
    let goto_text = joined(&goto);
    assert!(
        goto_text.contains(&format!("placed P at named point '{point_id}'")),
        "{goto_text}"
    );
    {
        let player = session
            .entities()
            .find_character_by_name("P")
            .expect("player P");
        assert_eq!(
            player.position,
            WorldPosition::new(point_x, point_y, point_z)
        );
        assert!((player.facing - point_angle).abs() < 1e-4);
    }
    assert!(
        session
            .place_player_at_named_point(&point_id)
            .expect("place_player_at_named_point"),
        "goto must agree with place_player_at_named_point"
    );
    {
        let player = session
            .entities()
            .find_character_by_name("P")
            .expect("player P");
        assert_eq!(
            player.position,
            WorldPosition::new(point_x, point_y, point_z)
        );
        assert!((player.facing - point_angle).abs() < 1e-4);
    }
    assert!(joined(&assert_err(&mut session, "goto zz_no_such_point")).contains("not found"));

    assert_ok(&mut session, "item add mscroll_fireball 1");
    assert_eq!(backpack_count(&session, "mscroll_fireball"), 1);
    let travel = assert_ok(&mut session, "map travel nforest");
    let travel_text = joined(&travel);
    assert!(travel_text.contains("travelled eriv -> nforest via "));
    assert_eq!(session.map().expect("map").entry().level, "nforest");
    assert_eq!(backpack_count(&session, "mscroll_fireball"), 1);
    let load = assert_ok(&mut session, "map load market1");
    assert!(
        joined(&load).contains("loaded map market1 code=PB"),
        "{}",
        joined(&load)
    );
    assert_eq!(session.map().expect("map").entry().level, "market1");
    let info_after_load = assert_ok(&mut session, "map info");
    assert!(joined(&info_after_load).contains("map: level=market1 code=PB"));
    assert_err(&mut session, "map travel zz_no_such_map");
    assert_err(&mut session, "map load zz_no_such_map");
    assert_err(&mut session, "map info extra");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_debug_dialogue_vigs_scripts_and_console_state() {
    let root = game_root();
    let mut session = real_session(&root, 12_902);
    // Complete the opening ferry cutscene so ALLIS is available on eriv.
    session.tick();
    drive_pending_job_with_session(&mut session, 900);
    assert!(session.flag("gd_PLAYED_INTRO").is_some());

    // Set flags for the TalkToAllis greeting menu and kill the brigand.
    session.set_flag("mj_SLEPT_AT_ANDRUS", 0);
    session.set_flag("gt_ALLIS_GIVEN_RUNE_OF_KNIVES", 0);
    session
        .execute_action("KillC", &["ER_BRIG_2"])
        .expect("kill ER_BRIG_2");
    let allis_position = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS present after ferry")
        .position;
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P")
        .position = allis_position;

    let history_before = session.dialogue_history().len();
    let talk = assert_ok(&mut session, "talk ALLIS");
    let talk_text = joined(&talk);
    assert!(
        talk_text.contains("interacted with ALLIS: posted iALLIS"),
        "{talk_text}"
    );
    assert!(
        session
            .dialogue()
            .message_queue()
            .iter()
            .any(|message| message == "iALLIS"),
        "talk must queue iALLIS"
    );

    let step = assert_step(&mut session, "step 1", 1);
    assert_eq!(joined(&step), "Stepping 1 tick(s).");
    let snapshot = session.game_snapshot();
    assert!(
        snapshot.scripts.pending_job.is_some(),
        "TalkToAllis did not start after one step; errors={:?}",
        session.script_errors()
    );
    assert!(
        snapshot
            .scripts
            .pending_block
            .as_deref()
            .is_some_and(|block| block.eq_ignore_ascii_case("talktoallis")),
        "pending block = {:?}",
        snapshot.scripts.pending_block
    );
    assert!(
        session.dialogue_history().len() > history_before,
        "TalkToAllis must add dialogue history"
    );
    let status_during_dialogue = assert_ok(&mut session, "status");
    let status_text = joined(&status_during_dialogue);
    assert!(status_text.contains("pending: job="), "{status_text}");
    assert!(
        !status_text.contains("pending: job=- block=- wait=-"),
        "status must show active dialogue pending state: {status_text}"
    );

    // skip-speech and step through the greeting until the choice menu appears.
    let mut menu_guard = 0usize;
    while !session.dialogue().menu_active()
        && session.game_snapshot().scripts.pending_job.is_some()
        && menu_guard < 200
    {
        if session.dialogue().is_speaking() {
            let skip = assert_ok(&mut session, "skip-speech");
            assert!(
                joined(&skip).contains("skipped active speech"),
                "{}",
                joined(&skip)
            );
        }
        assert_step(&mut session, "step 1", 1);
        menu_guard += 1;
    }
    assert!(
        session.dialogue().menu_active(),
        "TalkToAllis greeting menu did not appear within {menu_guard} ticks; errors={:?}",
        session.script_errors()
    );
    assert!(session.dialogue().choice_count() >= 1);
    assert_err(&mut session, "choose 99");

    let choose = assert_ok(&mut session, "choose-declared 0");
    assert!(
        joined(&choose).contains("selected declared choice 0"),
        "{}",
        joined(&choose)
    );
    assert_eq!(session.dialogue().last_choice(), 0);
    let mut done_guard = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() && done_guard < 300 {
        if session.dialogue().is_speaking() {
            let skip = assert_ok(&mut session, "skip-speech");
            let skip_text = joined(&skip);
            assert!(
                skip_text.contains("skipped active speech")
                    || skip_text.contains("no active speech"),
                "{skip_text}"
            );
        }
        assert_step(&mut session, "step 1", 1);
        done_guard += 1;
    }
    assert!(
        session.game_snapshot().scripts.pending_job.is_none(),
        "TalkToAllis did not finish; errors={:?}",
        session.script_errors()
    );
    assert_eq!(session.script_errors(), &[]);

    // postmsg queues a topic; skip-cutscene safely cancels the restarted talk.
    let postmsg = assert_ok(&mut session, "postmsg iALLIS");
    assert!(joined(&postmsg).contains("queued message topic 'iALLIS'"));
    assert!(
        session
            .dialogue()
            .message_queue()
            .iter()
            .any(|message| message == "iALLIS")
    );
    assert_step(&mut session, "step 1", 1);
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "second TalkToAllis should start after postmsg"
    );
    let skip_cutscene = assert_ok(&mut session, "skip-cutscene");
    assert!(
        joined(&skip_cutscene).contains("skipped active cutscene"),
        "{}",
        joined(&skip_cutscene)
    );
    assert!(session.game_snapshot().scripts.pending_job.is_none());
    assert!(joined(&assert_ok(&mut session, "skip-cutscene")).contains("no active cutscene"));
    assert_eq!(session.script_errors(), &[]);

    // VIG listing, false condition, safe run, and unknown errors on real scripts.
    let vig_list = assert_ok(&mut session, "vig list ErivFerryVig");
    let vig_list_text = joined(&vig_list);
    assert!(vig_list_text.contains("ErivFerryVig"), "{vig_list_text}");
    assert!(
        vig_list_text.to_ascii_lowercase().contains("eriv.s"),
        "{vig_list_text}"
    );
    let vig_list_file = assert_ok(&mut session, "vig list eriv");
    assert!(
        joined(&vig_list_file)
            .to_ascii_lowercase()
            .contains("eriv.s:"),
        "{}",
        joined(&vig_list_file)
    );
    let vig_try_false = assert_ok(&mut session, "vig try TempSetup");
    assert!(
        joined(&vig_try_false).contains("condition is false"),
        "{}",
        joined(&vig_try_false)
    );
    let vig_run = assert_ok(&mut session, "vig run HammerMakes_1");
    assert!(
        joined(&vig_run).contains("ran VIG 'HammerMakes_1'"),
        "{}",
        joined(&vig_run)
    );
    assert!(
        session.flag("gt_HAMMER_MADE_1").is_some(),
        "HammerMakes_1 must set gt_HAMMER_MADE_1"
    );
    let flag_get = assert_ok(&mut session, "flag get gt_HAMMER_MADE_1");
    assert!(!joined(&flag_get).contains("<not set>"));
    assert!(joined(&assert_err(&mut session, "vig try MissingVig")).contains("unknown VIG"));
    assert!(joined(&assert_err(&mut session, "vig run MissingVig")).contains("unknown VIG"));

    // Raw script/exec actions and invalid command errors.
    assert_ok(&mut session, "set P gold 100");
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        100
    );
    let script_gold = assert_ok(&mut session, "script Gold+ P 5");
    assert_eq!(
        script_gold.lines.first().map(String::as_str),
        Some("ok"),
        "{:?}",
        script_gold.lines
    );
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        105
    );
    let exec_msg = assert_ok(&mut session, r#"exec Message "console probe" 2"#);
    assert_eq!(
        exec_msg.lines.first().map(String::as_str),
        Some("ok"),
        "{:?}",
        exec_msg.lines
    );
    assert_step(&mut session, "step 1", 1);
    let events = assert_ok(&mut session, "events 10");
    assert!(
        joined(&events).contains("console probe"),
        "{}",
        joined(&events)
    );
    let script_hp = assert_ok(&mut session, "script SetHP ALLIS 40");
    assert_eq!(
        script_hp.lines.first().map(String::as_str),
        Some("ok"),
        "{:?}",
        script_hp.lines
    );
    assert_eq!(character_hp(&session, "ALLIS"), 40);
    let invalid_script = assert_err(&mut session, "script NoSuchConsoleAction 1");
    assert!(
        joined(&invalid_script).contains("unsupported script command"),
        "{}",
        joined(&invalid_script)
    );
    assert_err(&mut session, "script");

    // DebugConsoleState driven through real key events on the real session.
    let mut console = DebugConsoleState::new();
    assert!(console.handle_key(KeyCode::Backquote, Some("`"), false, &mut session));
    assert!(console.is_open());
    assert!(console.is_paused());
    for ch in "pos".chars() {
        let mut buffer = [0u8; 4];
        let text = ch.encode_utf8(&mut buffer);
        assert!(console.handle_key(KeyCode::KeyA, Some(text), false, &mut session));
    }
    assert_eq!(console.view().input, "pos");
    assert!(console.handle_key(KeyCode::Enter, None, false, &mut session));
    let view = console.view();
    assert!(
        view.lines.iter().any(|line| line == "> pos"),
        "console view: {:?}",
        view.lines
    );
    assert!(
        view.lines
            .iter()
            .any(|line| line.contains("map: level=eriv")),
        "console view: {:?}",
        view.lines
    );
    assert!(
        view.lines.iter().any(|line| line.contains("raw: x=")),
        "console view: {:?}",
        view.lines
    );

    // Console `step` stores a pending Step request; drain it and advance the session.
    assert_eq!(console.take_step_request(), None);
    let tick_before_console_step = session.tick_count();
    for ch in "step 1".chars() {
        let mut buffer = [0u8; 4];
        let text = ch.encode_utf8(&mut buffer);
        assert!(console.handle_key(KeyCode::KeyA, Some(text), false, &mut session));
    }
    assert_eq!(console.view().input, "step 1");
    assert!(console.handle_key(KeyCode::Enter, None, false, &mut session));
    assert_eq!(
        session.tick_count(),
        tick_before_console_step,
        "DebugConsoleState must store Step effect without advancing the session"
    );
    let view = console.view();
    assert!(
        view.lines.iter().any(|line| line == "> step 1"),
        "console view: {:?}",
        view.lines
    );
    assert!(
        view.lines.iter().any(|line| line == "Stepping 1 tick(s)."),
        "console view: {:?}",
        view.lines
    );
    assert_eq!(console.take_step_request(), Some(1));
    assert_eq!(console.take_step_request(), None);
    session.advance_ticks(1);
    assert_eq!(session.tick_count(), tick_before_console_step + 1);

    assert!(console.handle_key(KeyCode::Escape, None, false, &mut session));
    assert!(!console.is_open());
    assert_eq!(session.script_errors(), &[]);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_debug_characters_status_magic_and_afflictions() {
    let root = game_root();
    let mut session = real_session(&root, 12_903);

    // Character list/info and spawning a real cinfo profile.
    let list = assert_ok(&mut session, "character list");
    let list_text = joined(&list);
    assert!(list_text.contains("characters: "), "{list_text}");
    assert!(
        list_text.lines().any(|line| line.starts_with("P id=")),
        "{list_text}"
    );
    let p_info = assert_ok(&mut session, "character info P");
    let p_info_text = joined(&p_info);
    assert!(p_info_text.contains("name: P id="), "{p_info_text}");
    assert!(p_info_text.contains("vitals: hp="), "{p_info_text}");
    assert!(p_info_text.contains("stats: combat="), "{p_info_text}");

    let player_pos = player_position(&session);
    let spawn_tile_x = f64::from(player_pos.x) / 256.0;
    let spawn_tile_y = f64::from(player_pos.y) / 256.0;
    let spawn_command =
        format!("character spawn TARGET Mcitizen_AllisHam {spawn_tile_x:.6} {spawn_tile_y:.6}");
    let spawn = assert_ok(&mut session, &spawn_command);
    let spawn_text = joined(&spawn);
    assert!(spawn_text.contains("spawned TARGET id="), "{spawn_text}");
    assert!(
        spawn_text.contains("profile=Mcitizen_AllisHam"),
        "{spawn_text}"
    );
    let target_id = {
        let target = session
            .entities()
            .find_character_by_name("TARGET")
            .expect("spawned TARGET entity");
        assert_eq!(target.profile, "Mcitizen_AllisHam");
        assert_eq!(target.hp, 100);
        assert_eq!(target.max_hp, 100);
        target.id.0
    };
    {
        let profile = session
            .dialogue()
            .profiles()
            .profile("Mcitizen_AllisHam")
            .expect("real Mcitizen_AllisHam profile from cinfo.dat");
        assert_eq!(profile.id, "Mcitizen_AllisHam");
        assert_eq!(profile.speaker.as_deref(), Some("AllisHam"));
        assert_eq!(
            profile.portrait.as_deref().map(str::to_ascii_lowercase),
            Some("allis.bin".to_owned())
        );
    }
    assert!(session.character_inventory("TARGET").is_some());
    let target_list = assert_ok(&mut session, "character list TARGET");
    let target_list_text = joined(&target_list);
    assert!(
        target_list_text.contains("TARGET id="),
        "{target_list_text}"
    );
    assert!(
        target_list_text.contains("profile=Mcitizen_AllisHam"),
        "{target_list_text}"
    );
    let target_info = assert_ok(&mut session, "character info TARGET");
    let target_info_text = joined(&target_info);
    assert!(
        target_info_text.contains("name: TARGET id="),
        "{target_info_text}"
    );
    assert!(
        target_info_text.contains("profile=Mcitizen_AllisHam"),
        "{target_info_text}"
    );
    assert!(
        target_info_text.contains("hp=100/100"),
        "{target_info_text}"
    );
    assert_err(&mut session, "character spawn TARGET Mcitizen_AllisHam");
    assert_err(&mut session, "character info NOBODY");

    // set / set-stat and combat pipeline damage/heal with events.
    let set_hp = assert_ok(&mut session, "set P hp 50");
    let set_hp_text = joined(&set_hp);
    assert!(set_hp_text.contains("P hp: "), "{set_hp_text}");
    assert!(set_hp_text.contains("-> 50"), "{set_hp_text}");
    assert_eq!(character_hp(&session, "P"), 50);
    let set_mana = assert_ok(&mut session, "set P mana 100");
    let set_mana_text = joined(&set_mana);
    assert!(set_mana_text.contains("P mana: "), "{set_mana_text}");
    assert!(set_mana_text.contains("-> 100"), "{set_mana_text}");
    assert_eq!(character_mana(&session, "P"), 100);
    let set_magic = assert_ok(&mut session, "set-stat P magic 20");
    let set_magic_text = joined(&set_magic);
    assert!(
        set_magic_text.contains("P stat magic: "),
        "{set_magic_text}"
    );
    assert!(set_magic_text.contains("-> 20"), "{set_magic_text}");
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("player P")
            .panel_stats()[3],
        20
    );
    assert_err(&mut session, "set P hp nope");
    assert_err(&mut session, "set NOBODY hp 10");
    assert_err(&mut session, "set-stat P unknown 1");

    let combat_events_before_damage = session.recent_combat_events().len();
    let damage = assert_ok(&mut session, "damage TARGET 30");
    let damage_text = joined(&damage);
    assert!(
        damage_text.contains("damaged TARGET: hp 100 -> 70"),
        "{damage_text}"
    );
    assert!(
        damage_text.contains("died=false alive=true"),
        "{damage_text}"
    );
    assert_eq!(character_hp(&session, "TARGET"), 70);
    assert!(
        session.recent_combat_events()[combat_events_before_damage..]
            .iter()
            .any(|event| matches!(
                event,
                CombatEvent::DamageApplied {
                    target,
                    died: false,
                    ..
                } if *target == target_id
            ))
    );
    let heal_target = assert_ok(&mut session, "heal TARGET 10");
    assert!(
        joined(&heal_target).contains("healed TARGET: hp 70 -> 80 (+10)"),
        "{}",
        joined(&heal_target)
    );
    assert_eq!(character_hp(&session, "TARGET"), 80);
    assert_err(&mut session, "damage TARGET 0");
    assert_err(&mut session, "heal NOBODY 10");

    // Status effects and afflictions with runtime/snapshot checks.
    let apply = assert_ok(&mut session, "status apply haste 5 0.5 P");
    let apply_text = joined(&apply);
    assert!(
        apply_text.contains("applied status 'haste' to P"),
        "{apply_text}"
    );
    assert!(
        apply_text.contains("strength=0.50 duration_ms=5000"),
        "{apply_text}"
    );
    assert!(session.item_effects().has_status("P", "haste"));
    assert!(
        session
            .active_statuses("P")
            .iter()
            .any(|status| { status.name == "haste" && (status.strength - 0.5).abs() < 1e-6 })
    );
    assert!(
        session
            .item_effect_snapshot()
            .statuses
            .iter()
            .any(|status| {
                status.owner.eq_ignore_ascii_case("P")
                    && status.name == "haste"
                    && (status.strength - 0.5).abs() < 1e-6
                    && status.remaining_ms == 5000
            })
    );
    let status_list = assert_ok(&mut session, "status list P");
    assert!(
        joined(&status_list)
            .contains("status haste strength=0.50 remaining_ms=5000 duration_ms=5000"),
        "{}",
        joined(&status_list)
    );
    let remove = assert_ok(&mut session, "status remove haste P");
    assert!(
        joined(&remove).contains("removed status 'haste' from P"),
        "{}",
        joined(&remove)
    );
    assert!(!session.item_effects().has_status("P", "haste"));
    assert!(
        !session
            .active_statuses("P")
            .iter()
            .any(|status| status.name == "haste")
    );
    assert!(
        session
            .item_effect_snapshot()
            .statuses
            .iter()
            .all(|status| { !(status.owner.eq_ignore_ascii_case("P") && status.name == "haste") })
    );
    assert_err(&mut session, "status remove haste P");
    assert_err(&mut session, "status apply bogus 0 1");

    let affliction = assert_ok(&mut session, "affliction add poison 5 2 P");
    let affliction_text = joined(&affliction);
    assert!(
        affliction_text.contains("applied affliction 'poison' to P"),
        "{affliction_text}"
    );
    assert!(
        affliction_text.contains("strength=2.00 duration_ms=5000"),
        "{affliction_text}"
    );
    assert!(
        session
            .item_effects()
            .has_affliction("P", AfflictionKind::Poison)
    );
    assert!(
        session
            .active_afflictions("P")
            .iter()
            .any(|kind| kind.eq_ignore_ascii_case("poison"))
    );
    assert!(
        session
            .item_effect_snapshot()
            .afflictions
            .iter()
            .any(|effect| {
                effect.owner.eq_ignore_ascii_case("P")
                    && effect.kind == AfflictionKind::Poison
                    && (effect.strength - 2.0).abs() < 1e-6
                    && effect.remaining_ms == 5000
            })
    );
    let status_with_affliction = assert_ok(&mut session, "status list P");
    assert!(
        joined(&status_with_affliction)
            .contains("affliction poison strength=2.00 remaining_ms=5000 duration_ms=5000"),
        "{}",
        joined(&status_with_affliction)
    );
    let clear = assert_ok(&mut session, "status clear P");
    assert!(
        joined(&clear).contains("cleared 0 status(s) and 1 affliction(s) from P"),
        "{}",
        joined(&clear)
    );
    assert!(
        !session
            .item_effects()
            .has_affliction("P", AfflictionKind::Poison)
    );
    assert!(session.active_afflictions("P").is_empty());
    assert!(joined(&assert_ok(&mut session, "status list P")).contains("(no active statuses)"));

    // Magic: attune/list/cast damage/cast heal/error/Seculorum.
    let attune = assert_ok(&mut session, "magic attune Dreams P");
    assert!(
        joined(&attune).contains("attuned P to Dreams"),
        "{}",
        joined(&attune)
    );
    assert!(
        session
            .spellbook("P")
            .attuned_schools
            .contains(&SpellSchool::Dreams)
    );
    let magic_list = assert_ok(&mut session, "magic list Dreams P");
    let magic_list_text = joined(&magic_list);
    assert!(
        magic_list_text.contains("spells for P in Dreams: 5 entries"),
        "{magic_list_text}"
    );
    assert!(
        magic_list_text.contains("action_id=290 name_key=e_act044"),
        "{magic_list_text}"
    );
    assert!(
        magic_list_text.contains("action_id=320 name_key=e_act077"),
        "{magic_list_text}"
    );
    assert_err(&mut session, "magic attune nonsense");
    assert_err(&mut session, "magic list nonsense");

    let target_hp_before_cast = character_hp(&session, "TARGET");
    let combat_events_before_cast = session.recent_combat_events().len();
    let cast_fire = assert_ok(&mut session, "magic cast 290 TARGET P");
    let cast_fire_text = joined(&cast_fire);
    assert!(
        cast_fire_text.contains("cast act044 (e_act044, id=290) by P"),
        "{cast_fire_text}"
    );
    assert!(
        cast_fire_text.contains("mana 100 -> 85 (cost 15)"),
        "{cast_fire_text}"
    );
    assert!(cast_fire_text.contains("target=TARGET"), "{cast_fire_text}");
    assert!(cast_fire_text.contains("effect:"), "{cast_fire_text}");
    assert!(
        cast_fire_text.contains("Fire damage to TARGET"),
        "{cast_fire_text}"
    );
    assert_eq!(character_mana(&session, "P"), 85);
    assert!(character_hp(&session, "TARGET") < target_hp_before_cast);
    assert!(
        session.recent_combat_events()[combat_events_before_cast..]
            .iter()
            .any(|event| matches!(
                event,
                CombatEvent::DamageApplied {
                    target,
                    died: false,
                    ..
                } if *target == target_id
            ))
    );

    let cast_heal = assert_ok(&mut session, "magic cast e_act077 P P");
    let cast_heal_text = joined(&cast_heal);
    assert!(
        cast_heal_text.contains("cast act077 (e_act077, id=320) by P"),
        "{cast_heal_text}"
    );
    assert!(
        cast_heal_text.contains("mana 85 -> 65 (cost 20)"),
        "{cast_heal_text}"
    );
    assert!(cast_heal_text.contains("target=P"), "{cast_heal_text}");
    assert!(cast_heal_text.contains("effect:"), "{cast_heal_text}");
    assert!(
        cast_heal_text.contains("healed 25 HP on P"),
        "{cast_heal_text}"
    );
    assert_eq!(character_mana(&session, "P"), 65);
    assert_eq!(character_hp(&session, "P"), 75);

    let bad_cast = assert_err(&mut session, "magic cast 99999");
    assert!(
        joined(&bad_cast).contains("unknown spell '99999'"),
        "{}",
        joined(&bad_cast)
    );
    assert_eq!(character_mana(&session, "P"), 65);
    assert_err(&mut session, "magic cast 290 MISSING_TARGET");

    let seculorum = assert_ok(&mut session, "magic seculorum P");
    let seculorum_text = joined(&seculorum);
    assert!(seculorum_text.contains("character: P"), "{seculorum_text}");
    for token in [
        "seculorum: fire=",
        "earth=",
        "air=",
        "water=",
        "spirit=",
        "sense_seculorum: ",
        "resistances: fire=",
    ] {
        assert!(
            seculorum_text.contains(token),
            "seculorum output missing {token}: {seculorum_text}"
        );
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_debug_walk_attack_and_targeted_interact() {
    use opensoulbringer::ai::ControllerLabel;

    let root = game_root();
    let mut session = real_session(&root, 12_904);
    // Finish the opening ferry cutscene so real NPCs and P are stable.
    session.tick();
    drive_pending_job_with_session(&mut session, 900);
    assert!(session.flag("gd_PLAYED_INTRO").is_some());
    assert_eq!(session.script_errors(), &[]);

    // Help entries for the #130 commands.
    for (query, expected) in [
        ("walk", "usage: walk <pos> [walk|run]"),
        ("attack", "attack start <who> <target>"),
        ("interact", "usage: interact [<target>] [with <item>]"),
    ] {
        let help = assert_ok(&mut session, &format!("help {query}"));
        assert!(
            joined(&help).contains(expected),
            "help {query} missing {expected}: {}",
            joined(&help)
        );
    }

    // Walk to the nearest walkable named point distinct from the player.
    let start = player_position(&session);
    let (point_id, point_x, point_y, _point_z) = {
        let world = session.map().expect("world");
        let text = world.text();
        let mut candidates: Vec<(f64, String, u16, u16, i32)> = text
            .spos
            .iter()
            .chain(text.tele.iter())
            .filter_map(|point| {
                if point.id.trim().is_empty() {
                    return None;
                }
                let x = point
                    .x
                    .saturating_add(i32::from(point.size_a) / 2)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                let y = point
                    .y
                    .saturating_add(i32::from(point.size_b) / 2)
                    .clamp(0, i32::from(u16::MAX)) as u16;
                if !world.walkable_for_actor_at(i32::from(x), i32::from(y)) {
                    return None;
                }
                let dx = f64::from(x) - f64::from(start.x);
                let dy = f64::from(y) - f64::from(start.y);
                let dist_sq = dx * dx + dy * dy;
                if dist_sq < 64.0 * 64.0 {
                    return None;
                }
                let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
                Some((dist_sq, point.id.clone(), x, y, z))
            })
            .collect();
        candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let (_, id, x, y, z) = candidates
            .into_iter()
            .next()
            .expect("eriv has another walkable named point");
        (id, x, y, z)
    };
    let walk = assert_ok(
        &mut session,
        &format!("walk {} run", point_id.to_ascii_uppercase()),
    );
    let walk_text = joined(&walk);
    assert!(
        walk_text.contains(&format!("P running to {point_id}")),
        "{walk_text}"
    );
    assert!(walk_text.contains("simulation paused"), "{walk_text}");
    {
        let snapshot = session.game_snapshot();
        let p_actor = snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor");
        assert_eq!(p_actor.active_controller, ControllerLabel::MoveTo);
        match &p_actor.controllers[0].kind {
            opensoulbringer::ai::ControllerKind::MoveTo(move_to) => {
                let expected_x = f32::from(point_x) + 0.0;
                let expected_y = f32::from(point_y) + 0.0;
                assert!(
                    (move_to.destination.x - expected_x).abs() < 1.0,
                    "destination x {} vs {expected_x}",
                    move_to.destination.x
                );
                assert!(
                    (move_to.destination.y - expected_y).abs() < 1.0,
                    "destination y {} vs {expected_y}",
                    move_to.destination.y
                );
                assert_eq!(move_to.mode.as_deref(), Some("run"));
                assert_eq!(move_to.force_run, Some(true));
            }
            other => panic!("expected MoveTo controller, got {other:?}"),
        }
    }
    let mut moved = false;
    for _ in 0..300 {
        session.tick();
        if player_position(&session) != start {
            moved = true;
            break;
        }
    }
    assert!(
        moved,
        "real eriv MoveC must move player P toward named point"
    );
    assert_ok(&mut session, "attack stop P");

    // Attack start/stop with a spawned real cinfo target.
    let p_pos = player_position(&session);
    let spawn_tile_x = f64::from(p_pos.x) / 256.0;
    let spawn_tile_y = f64::from(p_pos.y) / 256.0;
    assert_ok(
        &mut session,
        &format!("character spawn TARGET Mcitizen_AllisHam {spawn_tile_x:.6} {spawn_tile_y:.6}"),
    );
    let (target_character_id, target_actor_id) = {
        let target = session
            .entities()
            .find_character_by_name("TARGET")
            .expect("spawned TARGET");
        (
            target.id,
            session
                .ai()
                .find_actor_by_name("TARGET")
                .expect("TARGET actor"),
        )
    };
    let attack = assert_ok(&mut session, "attack start P TARGET");
    let attack_text = joined(&attack);
    assert!(attack_text.contains("P attacking TARGET"), "{attack_text}");
    assert!(attack_text.contains("controller=Attack"), "{attack_text}");
    {
        let snapshot = session.game_snapshot();
        let p_actor = snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor");
        assert_eq!(p_actor.active_controller, ControllerLabel::Attack);
        assert_eq!(p_actor.target, Some(target_actor_id));
        match &p_actor.controllers[0].kind {
            opensoulbringer::ai::ControllerKind::Attack(attack) => {
                assert_eq!(attack.target, Some(target_actor_id));
            }
            other => panic!("expected Attack controller, got {other:?}"),
        }
    }
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .ai
            .target,
        Some(target_character_id)
    );
    let requests_before = session
        .game_snapshot()
        .ai_combat
        .recent_attack_requests
        .len();
    let hp_before = character_hp(&session, "TARGET");
    let mut attacked = false;
    for _ in 0..120 {
        session.tick();
        if session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .len()
            > requests_before
            || character_hp(&session, "TARGET") < hp_before
        {
            attacked = true;
            break;
        }
    }
    assert!(
        attacked,
        "real AttackDemo2 controller must emit an attack request or damage"
    );
    let stop = assert_ok(&mut session, "attack stop P TARGET");
    assert!(
        joined(&stop).contains("stopped P attack (target TARGET)"),
        "{}",
        joined(&stop)
    );
    {
        let p_actor = session
            .ai()
            .actor(session.ai().find_actor_by_name("P").expect("P actor"))
            .expect("P actor");
        assert!(p_actor.is_idle());
        assert_eq!(p_actor.target, None);
    }
    let requests_stopped = session
        .game_snapshot()
        .ai_combat
        .recent_attack_requests
        .len();
    let hp_stopped = character_hp(&session, "TARGET");
    session.advance_ticks(20);
    assert_eq!(
        session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .len(),
        requests_stopped,
        "stopped attack must not emit more requests"
    );
    assert_eq!(
        character_hp(&session, "TARGET"),
        hp_stopped,
        "stopped attack must not deal more damage"
    );
    assert!(joined(&assert_err(&mut session, "attack start P P")).contains("cannot attack self"));
    assert!(joined(&assert_err(&mut session, "attack stop NOBODY")).contains("not found"));

    // Targeted interact on a unique real NWOBJ object on the active map.
    let level = session.map().expect("map").entry().level.clone();
    let object_choice = {
        let entities = session.entities();
        let mut objects: Vec<_> = entities
            .objects()
            .filter(|object| object.map.eq_ignore_ascii_case(&level))
            .collect();
        objects.sort_by_key(|object| object.id.0);
        objects
            .into_iter()
            .find_map(|object| {
                let same_name = entities
                    .objects()
                    .filter(|other| {
                        other.map.eq_ignore_ascii_case(&level)
                            && other.name.eq_ignore_ascii_case(&object.name)
                    })
                    .count();
                let collides = entities.doors().any(|door| {
                    door.map.eq_ignore_ascii_case(&level)
                        && door.name.eq_ignore_ascii_case(&object.name)
                }) || entities
                    .characters()
                    .any(|character| character.script_id.eq_ignore_ascii_case(&object.name));
                (same_name == 1 && !collides).then(|| {
                    (
                        object.id,
                        object.name.clone(),
                        object.x,
                        object.y,
                        object.item_type.clone(),
                    )
                })
            })
            .expect("eriv has a unique NWOBJ object")
    };
    let (object_id, object_name, object_x, object_y, object_item_type) = object_choice;
    {
        let world = session.map().expect("world");
        let z = world
            .height_at(i32::from(object_x), i32::from(object_y))
            .unwrap_or(0);
        session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P")
            .position = WorldPosition::new(object_x, object_y, z);
    }
    let object_interact = assert_ok(
        &mut session,
        &format!("interact {}", object_name.to_ascii_uppercase()),
    );
    let object_text = joined(&object_interact);
    assert!(object_text.starts_with("interact: "), "{object_text}");
    let object_removed = session.entities().object(object_id).is_err();
    let container_open = session.open_container().is_some();
    assert!(
        object_removed || container_open,
        "interact on real object {object_name} ({object_item_type}) must pick up or open it: {object_text}"
    );

    // Targeted interact on real ALLIS uses the normal talk path.
    let allis_position = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS present after ferry")
        .position;
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P")
        .position = allis_position;
    let talk = assert_ok(&mut session, "interact allis");
    let talk_text = joined(&talk);
    assert!(
        talk_text.contains("interact: Talking to ALLIS"),
        "{talk_text}"
    );
    assert!(
        talk_text.contains("dialogue starts on the next tick or step"),
        "{talk_text}"
    );
    assert!(
        session
            .dialogue()
            .message_queue()
            .iter()
            .any(|message| message == "iALLIS"),
        "interact ALLIS must queue iALLIS"
    );
    assert_ok(&mut session, "item add apple 1");
    let unsupported = assert_err(&mut session, "interact ALLIS with apple");
    assert!(
        joined(&unsupported).contains("unsupported target type"),
        "{}",
        joined(&unsupported)
    );
    assert_eq!(
        backpack_count(&session, "apple"),
        1,
        "failed item-on-target interact must not consume the item"
    );

    // Named door interaction and real locked-door key unlock on `dallis`.
    let stale_keys = backpack_count(&session, "allis_key");
    if stale_keys > 0 {
        assert_ok(&mut session, &format!("item remove allis_key {stale_keys}"));
    }
    let (door_x, door_y) = {
        let door = session
            .entities_mut()
            .door_by_map_name_mut("eriv", "dallis")
            .expect("dallis door");
        if !door
            .keys
            .iter()
            .any(|key| key.eq_ignore_ascii_case("allis_key"))
        {
            door.keys.push("allis_key".to_owned());
        }
        door.state = DoorState::Locked;
        door.closed_ratio = 1.0;
        let component = door
            .components
            .iter()
            .find(|component| component.closed_position != [0, 0, 0])
            .expect("dallis component");
        (
            component.closed_position[0].min(u32::from(u16::MAX)) as u16,
            component.closed_position[2].min(u32::from(u16::MAX)) as u16,
        )
    };
    {
        let world = session.map().expect("world");
        let z = world
            .height_at(i32::from(door_x), i32::from(door_y))
            .unwrap_or(0);
        session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P")
            .position = WorldPosition::new(door_x, door_y, z);
    }
    let locked_no_key = assert_err(&mut session, "interact dallis");
    assert!(
        joined(&locked_no_key).contains("locked"),
        "{}",
        joined(&locked_no_key)
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Locked
    );
    let missing_key = assert_err(&mut session, "interact dallis with allis_key");
    assert!(
        joined(&missing_key).contains("not in player P inventory"),
        "{}",
        joined(&missing_key)
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Locked
    );
    let wrong_key = assert_err(&mut session, "interact dallis with apple");
    assert!(
        joined(&wrong_key).contains("does not unlock door"),
        "{}",
        joined(&wrong_key)
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Locked
    );
    assert_ok(&mut session, "item add allis_key 1");
    let pending_before = session.pending_events().len();
    let item_log_before = session.item_use_log().len();
    let unlock = assert_ok(&mut session, "interact dallis with allis_key");
    assert!(
        joined(&unlock).contains("interact: Unlocked dallis with allis_key"),
        "{}",
        joined(&unlock)
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Open
    );
    assert_eq!(backpack_count(&session, "allis_key"), 1);
    {
        let new_events = &session.pending_events()[pending_before..];
        assert_eq!(
            new_events
                .iter()
                .filter(|event| matches!(
                    event,
                    SessionEvent::ItemEffect(ItemEffectEvent::KeyDoorHook {
                        owner,
                        marker,
                        ..
                    }) if owner == "P" && marker == "nf_tdoor"
                ))
                .count(),
            1
        );
        assert_eq!(
            new_events
                .iter()
                .filter(|event| matches!(
                    event,
                    SessionEvent::DoorTransition { name, .. } if name == "dallis"
                ))
                .count(),
            1
        );
        assert_eq!(session.item_use_log().len(), item_log_before + 1);
        let logged = session.item_use_log().last().expect("item-use log entry");
        assert!(logged.applied);
        assert_eq!(logged.spec.object_id, "allis_key");
        assert_eq!(logged.consumed_units, 0);
    }
    let closed = assert_ok(&mut session, "interact dallis");
    assert!(
        joined(&closed).contains("interact: Closed dallis"),
        "{}",
        joined(&closed)
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Closed
    );
    let opened = assert_ok(&mut session, "interact dallis");
    assert!(
        joined(&opened).contains("interact: Opened dallis"),
        "{}",
        joined(&opened)
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Open
    );
    assert!(joined(&assert_err(&mut session, "interact zz_no_such_target")).contains("not found"));
}
