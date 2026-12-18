//! Phase 7 P7.2 deterministic replay event, screen, and menu-capture tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::common::{
    Fixture, binary, build_test_font, png_dimensions, run_replay, stderr, utf16le_bom,
    write_inputs,
};
use opensoulbringer::app::replay_input::{ReplayEvent, ReplayScript, ScreenName};
use opensoulbringer::app::screens::{
    OptionsState, Screen, ScreenInput, ScreenOutcome, ScreenStack,
};
use opensoulbringer::config::CliOverrides;
use opensoulbringer::inventory::{EQUIP_SLOT_HEAD, ItemId};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{FNT_RECORD_MARKER, FNT_RECORD_TAIL, PAGE_FILE_BYTES, PALETTE_BYTES};
use serde_json::Value;

fn write_obj_line(
    bucket: u8,
    id: &str,
    name_key: &str,
    durability: i32,
    weight: i32,
    value: i32,
    body_slot: u8,
    armor_rating: i32,
) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = name_key.to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = weight.to_string();
    tokens[27] = value.to_string();
    tokens[28] = "10".to_owned();
    tokens[31] = "25".to_owned();
    tokens[32] = body_slot.to_string();
    tokens[36] = armor_rating.to_string();
    tokens[121] = "0".to_owned();
    tokens[122] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    format!("{}\n", tokens.join(" "))
}

fn write_synthetic_assets(fixture: &Fixture) {
    let mut palette = vec![0u8; PALETTE_BYTES];
    palette[3..6].copy_from_slice(&[255, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 255, 0]);
    palette[9..12].copy_from_slice(&[0, 0, 255]);
    fixture.write("data/RPG.PAL", &palette);
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);

    let mut page = vec![0u8; PAGE_FILE_BYTES];
    page[0] = 0;
    page[1] = 1;
    page[2] = 2;
    page[3] = 3;
    for number in 78..=81 {
        fixture.write(&format!("data/tpage{number}.bin"), &page);
    }
    let font = build_test_font();
    for name in [
        "magc.fnt", "hbut.fnt", "5pxy.fnt", "5pxx.fnt", "5pxb.fnt", "phil.fnt", "cred.fnt",
    ] {
        fixture.write(&format!("data/{name}"), &font);
    }
    fixture.write(
        "data/lang/english/e_panel.uni",
        &utf16le_bom(
            "e_opt0ng \"New Game\"\r\ne_optlso \"Yes\"\r\ne_optlsn \"No\"\r\ne_pan197 \"Replace save game?\"\r\ne_pan198 \"Error loading game!\"\r\ne_pan199 \"Error saving game!\"\r\n",
        ),
    );
    fixture.write(
        "data/lang/english/e_qltext.uni",
        &utf16le_bom("e_qlt001 \"Quest\"\r\ne_qlb001 \"Body\"\r\n"),
    );
}

fn synthetic_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_assets(&fixture);
    let obj = [
        write_obj_line(1, "apple", "na_apple", 10, 1, 5, 0, 0),
        write_obj_line(5, "sword", "na_sword", 50, 5, 100, 0, 0),
        write_obj_line(6, "helm", "na_helm", 100, 3, 200, 6, 8),
    ]
    .join("");
    fixture.write_text("data/obj.dat", &obj);
    fixture.write_text(
        "data/script/demo.s",
        r#"
SETUP
    AddCharacter P P
    AwardOb P apple Apple 2
    AwardOb P helm Helm
    Set gg_setup 1
    Set gg_count 5
END

VIG TimedPulse ONESEC && !gg_timed
    Add gg_timed
    AddTo gg_count 2
END
"#,
    );
    fixture.write_text("data/lang.dat", "english e\r\n");
    fixture.write(
        "data/lang/english/E_Stage1.uni",
        &utf16le_bom("e_as0001 - Ash Vo: \"Hello\"\r\ne_tx0001 \"Yes\"\r\ne_tx0003 \"Leave\"\r\n"),
    );
    fixture
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read json")).expect("json")
}

#[test]
fn replay_event_parser_accepts_new_events_and_rejects_invalid_ones() {
    let script = ReplayScript::parse(
        r#"
tick 0 open_screen options
tick 1 close_screen
tick 2 screen_move -1 2
tick 3 screen_next
tick 4 screen_prev
tick 5 screen_confirm
tick 6 screen_back
tick 7 screen_yes
tick 8 screen_no
tick 9 screen_toggle
tick 9 screen_type "Tower Run"
tick 9 screen_backspace
tick 10 open_inventory
tick 11 open_journal
tick 12 open_options
tick 13 open_load
tick 14 open_save
tick 15 open_pause
tick 16 open_credits
tick 17 menu_move 1 -1
tick 18 menu_confirm
tick 19 menu_back
tick 20 save_slot 0
tick 21 load_slot save0
tick 22 load 0
tick 23 use_item apple
tick 24 equip "Iron Helm"
tick 25 quit
"#,
    )
    .expect("parse new events");
    assert_eq!(script.event_count(), 28);
    assert_eq!(script.quit_tick, Some(25));
    let at = |tick: u64| &script.by_tick[&tick][0].event;
    assert_eq!(at(0), &ReplayEvent::OpenScreen(ScreenName::Options));
    assert_eq!(at(1), &ReplayEvent::CloseScreen);
    assert_eq!(at(2), &ReplayEvent::ScreenMove { dx: -1, dy: 2 });
    assert_eq!(at(3), &ReplayEvent::ScreenMove { dx: 0, dy: 1 });
    assert_eq!(at(4), &ReplayEvent::ScreenMove { dx: 0, dy: -1 });
    assert_eq!(at(5), &ReplayEvent::ScreenConfirm);
    assert_eq!(at(6), &ReplayEvent::ScreenBack);
    assert_eq!(at(7), &ReplayEvent::ScreenYes);
    assert_eq!(at(8), &ReplayEvent::ScreenNo);
    assert_eq!(at(9), &ReplayEvent::ScreenToggle);
    assert_eq!(
        &script.by_tick[&9][1].event,
        &ReplayEvent::ScreenType("Tower Run".to_owned())
    );
    assert_eq!(&script.by_tick[&9][2].event, &ReplayEvent::ScreenBackspace);
    assert_eq!(at(10), &ReplayEvent::OpenScreen(ScreenName::Inventory));
    assert_eq!(at(11), &ReplayEvent::OpenScreen(ScreenName::Journal));
    assert_eq!(at(12), &ReplayEvent::OpenScreen(ScreenName::Options));
    assert_eq!(at(13), &ReplayEvent::OpenScreen(ScreenName::LoadGame));
    assert_eq!(at(14), &ReplayEvent::OpenScreen(ScreenName::SaveGame));
    assert_eq!(at(15), &ReplayEvent::OpenScreen(ScreenName::Pause));
    assert_eq!(at(16), &ReplayEvent::OpenScreen(ScreenName::Credits));
    assert_eq!(at(17), &ReplayEvent::MenuMove { dx: 1, dy: -1 });
    assert_eq!(at(18), &ReplayEvent::MenuConfirm);
    assert_eq!(at(19), &ReplayEvent::MenuBack);
    assert_eq!(at(20), &ReplayEvent::SaveSlot("0".to_owned()));
    assert_eq!(at(21), &ReplayEvent::LoadSlot("save0".to_owned()));
    assert_eq!(at(22), &ReplayEvent::LoadSlot("0".to_owned()));
    assert_eq!(at(23), &ReplayEvent::UseItem("apple".to_owned()));
    assert_eq!(at(24), &ReplayEvent::EquipItem("Iron Helm".to_owned()));

    let legacy = ReplayScript::parse(
        "tick 2 choose 1\npost_message iNPC\nwait 3\nchoose_declared 0\ntick 10 quit\n",
    )
    .expect("legacy parse");
    assert_eq!(legacy.event_count(), 4);
    assert_eq!(legacy.quit_tick, Some(10));

    for bad in [
        "open_screen",
        "open_screen nope",
        "open_inventory extra",
        "close_screen extra",
        "screen_move 1",
        "screen_move x 1",
        "screen_next 1",
        "screen_confirm x",
        "screen_back x",
        "screen_yes x",
        "screen_no x",
        "screen_toggle x",
        "menu_move 1",
        "menu_confirm x",
        "menu_back x",
        "save_slot",
        "save_slot 0 1",
        "save_slot \"\"",
        "load_slot",
        "load",
        "use_item",
        "equip",
        "attack 1",
        "cast fireball",
        "use_skill heal",
        "screen_move 5000 0",
    ] {
        let error = ReplayScript::parse(bad).expect_err(bad);
        assert!(
            error.contains("line 1") || error.contains("expects"),
            "{bad}: {error}"
        );
    }
}

#[test]
fn screen_transitions_and_session_item_apis_are_deterministic() {
    // Main menu activation through the public menu state model.
    let mut menu = opensoulbringer::text::MainMenuState::with_selected(0);
    assert_eq!(menu.selected_index(), Some(0));
    menu.key_down();
    assert_eq!(menu.selected_index(), Some(1));
    assert_eq!(
        menu.key_enter(),
        Some(opensoulbringer::text::MainMenuAction::LoadGame)
    );
    menu.set_selected(Some(4));
    assert_eq!(menu.key_enter(), None);
    assert!(menu.quit_confirm_open());
    assert_eq!(
        menu.key_enter(),
        Some(opensoulbringer::text::MainMenuAction::Quit)
    );

    let menu_fixture = Fixture::new();
    menu_fixture.write_text("config.toml", "schema_version = 1\n");
    let menu_ctx = opensoulbringer::app::common::AppContext::from_cli(CliOverrides {
        config: Some(menu_fixture.path("config.toml")),
        data_root: Some(menu_fixture.root.clone()),
        ..CliOverrides::default()
    })
    .expect("ctx");

    // Screen stack navigation and editable options through public screen input.
    let options = OptionsState::from_settings(&menu_ctx.resolved.effective);
    let mut stack = ScreenStack::new();
    stack.push(Screen::Options(options));
    assert_eq!(stack.handle_input(ScreenInput::Down), ScreenOutcome::None);
    let Some(Screen::Options(state)) = stack.top() else {
        panic!("options top");
    };
    assert_eq!(state.selected_label(), Some("Effects"));
    assert_eq!(stack.handle_input(ScreenInput::Right), ScreenOutcome::None);
    let Some(Screen::Options(state)) = stack.top() else {
        panic!("options top");
    };
    assert_eq!(state.selected_value(), "Low");
    assert_eq!(stack.handle_input(ScreenInput::Up), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());

    let fixture = synthetic_fixture();
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(3)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
        .execute_action("AwardOb", &["P", "apple", "Apple", "2"])
        .expect("award apple");
    session
        .execute_action("AwardOb", &["P", "helm", "Helm"])
        .expect("award helm");
    let before = session.game_snapshot().persistent_snapshot();
    let outcome = session
        .use_item("P", "apple")
        .expect("use_item")
        .expect("apple outcome");
    assert!(outcome.applied);
    let after_use = session.game_snapshot().persistent_snapshot();
    assert_ne!(after_use, before, "use_item changes backpack state");
    let helm_id: ItemId = session
        .character_inventory("P")
        .expect("player inventory")
        .find_backpack_item(session.items(), session.item_db(), "helm")
        .expect("find helm")
        .expect("helm in backpack");
    let equipped = session.equip_item("P", helm_id).expect("equip helm");
    assert_eq!(equipped.slot, EQUIP_SLOT_HEAD);
    assert_ne!(
        session.game_snapshot().persistent_snapshot(),
        after_use,
        "equip changes equipment state"
    );
}


#[test]
fn menu_and_gameplay_screen_replay_events_obey_tick_boundaries() {
    let fixture = synthetic_fixture();

    // Main menu navigation opens Options, closes it, and starts New Game.
    let nav_inputs = write_inputs(
        &fixture,
        "menu_nav.txt",
        "tick 0 menu_move 0 2\ntick 1 menu_confirm\ntick 2 screen_back\ntick 3 menu_move 0 -2\ntick 4 menu_confirm\n",
    );
    let nav_dir = fixture.path("menu_nav_out");
    let output = run_replay(
        &fixture,
        &[
            "--menu",
            "--map",
            "demo",
            "--seed",
            "0",
            "--ticks",
            "4",
            "--checkpoint-ticks",
            "0,1,2,4",
            "--checkpoint-dir",
            nav_dir.to_str().unwrap(),
            "--frames-dir",
            nav_dir.to_str().unwrap(),
            "--inputs",
            nav_inputs.to_str().unwrap(),
            "--parity",
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "menu nav failed: {}",
        stderr(&output)
    );
    let tick0 = read_json(&nav_dir.join("checkpoint_0.json"));
    assert_eq!(tick0["screens"]["menu_selection"], 2);
    assert!(
        tick0["screens"]["open_screens"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let tick1 = read_json(&nav_dir.join("checkpoint_1.json"));
    assert_eq!(tick1["screens"]["open_screens"][0], "options");
    assert_eq!(tick1["screens"]["top_selection"], 0);
    let tick2 = read_json(&nav_dir.join("checkpoint_2.json"));
    assert!(
        tick2["screens"]["open_screens"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(tick2["screens"]["menu_selection"], 2);
    let tick4 = read_json(&nav_dir.join("checkpoint_4.json"));
    assert_eq!(tick4["map"], "demo");
    assert_eq!(tick4["screens"]["in_game"], true);
    assert_eq!(png_dimensions(&nav_dir.join("frame_0.png")), (640, 480));
    assert_eq!(png_dimensions(&nav_dir.join("frame_4.png")), (640, 480));
    // The Options screen frame differs from the plain main menu frame.
    assert_ne!(
        fs::read(nav_dir.join("frame_0.png")).unwrap(),
        fs::read(nav_dir.join("frame_1.png")).unwrap()
    );

    // Static Options capture through --menu-screen.
    let opts_dir = fixture.path("options_screen");
    let output = run_replay(
        &fixture,
        &[
            "--menu-screen",
            "options",
            "--seed",
            "0",
            "--ticks",
            "10",
            "--checkpoint-ticks",
            "10",
            "--checkpoint-dir",
            opts_dir.to_str().unwrap(),
            "--frames-dir",
            opts_dir.to_str().unwrap(),
            "--parity",
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "options screen failed: {}",
        stderr(&output)
    );
    assert_eq!(png_dimensions(&opts_dir.join("frame_10.png")), (640, 480));
    let opts_checkpoint = read_json(&opts_dir.join("checkpoint_10.json"));
    assert_eq!(opts_checkpoint["tick"], 10);
    assert_eq!(opts_checkpoint["screens"]["open_screens"][0], "options");
    assert_eq!(read_json(&opts_dir.join("meta.json"))["profile"], "default");
}

#[test]
fn gameplay_screen_and_item_replay_events_apply_at_tick_boundaries() {
    let fixture = synthetic_fixture();
    let dir = fixture.path("game_events_out");
    let inputs = write_inputs(
        &fixture,
        "game_events.txt",
        concat!(
            "tick 1 open_inventory\n",
            "tick 2 screen_move 0 1\n",
            "tick 3 close_screen\n",
            "tick 4 open_journal\n",
            "tick 5 close_screen\n",
            "tick 6 use_item apple\n",
            "tick 7 equip Helm\n",
        ),
    );
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "1",
            "--ticks",
            "8",
            "--checkpoint-ticks",
            "0,1,2,3,4,5,6,7,8",
            "--checkpoint-dir",
            dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--parity",
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "gameplay screen replay failed: {}",
        stderr(&output)
    );
    let checkpoint = |tick: u64| read_json(&dir.join(format!("checkpoint_{tick}.json")));
    let c0 = checkpoint(0);
    assert_eq!(c0["screens"]["in_game"], true);
    assert!(c0["screens"]["open_screens"].as_array().unwrap().is_empty());
    assert_eq!(checkpoint(1)["screens"]["open_screens"][0], "inventory");
    assert_eq!(checkpoint(2)["screens"]["open_screens"][0], "inventory");
    assert!(
        checkpoint(3)["screens"]["open_screens"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(checkpoint(4)["screens"]["open_screens"][0], "journal");
    assert!(
        checkpoint(5)["screens"]["open_screens"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Closing a screen resumes simulation: the journal state still advances
    // and item events mutate the persistent session snapshot.
    assert_ne!(checkpoint(3)["rng_state"], checkpoint(4)["rng_state"]);
    assert_ne!(
        checkpoint(5)["persistent_snapshot_sha256"],
        checkpoint(6)["persistent_snapshot_sha256"],
        "use_item must change persistent state"
    );
    assert_ne!(
        checkpoint(6)["persistent_snapshot_sha256"],
        checkpoint(7)["persistent_snapshot_sha256"],
        "equip must change persistent state"
    );

    // Unknown item events fail clearly.
    let bad_inputs = write_inputs(&fixture, "bad_item.txt", "tick 0 equip missing_item\n");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "1",
            "--inputs",
            bad_inputs.to_str().unwrap(),
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("item not found"), "stderr: {err}");
    assert!(err.contains("line 1"), "stderr: {err}");
}

#[test]
fn save_and_load_slot_events_use_scratch_save_dir_and_load_screen() {
    let fixture = synthetic_fixture();
    let save_dir = fixture.path("saves");
    let save_input = write_inputs(&fixture, "save.txt", "tick 0 save_slot 0\n");
    let out_dir = fixture.path("save_out");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "1",
            "--ticks",
            "1",
            "--checkpoint-ticks",
            "1",
            "--checkpoint-dir",
            out_dir.to_str().unwrap(),
            "--inputs",
            save_input.to_str().unwrap(),
            "--save-dir",
            save_dir.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "save_slot failed: {}",
        stderr(&output)
    );
    assert!(save_dir.join("save.dat").is_file());
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert!(
            save_dir.join("save").join("save0").join(file).is_file(),
            "missing save0/{file}"
        );
    }

    // Without --save-dir, replay save events refuse to write the game root.
    let unsafe_out = fixture.path("save_unsafe");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "1",
            "--checkpoint-dir",
            unsafe_out.to_str().unwrap(),
            "--inputs",
            save_input.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("--save-dir"),
        "stderr: {}",
        stderr(&output)
    );

    // Load screen: Confirm/Yes opens the confirmation prompt then loads.
    let load_input = write_inputs(
        &fixture,
        "load_screen.txt",
        "tick 0 screen_confirm\ntick 0 screen_yes\n",
    );
    let load_dir = fixture.path("load_out");
    let output = run_replay(
        &fixture,
        &[
            "--menu-screen",
            "load",
            "--save-dir",
            save_dir.to_str().unwrap(),
            "--seed",
            "1",
            "--ticks",
            "1",
            "--checkpoint-ticks",
            "0,1",
            "--checkpoint-dir",
            load_dir.to_str().unwrap(),
            "--frames-dir",
            load_dir.to_str().unwrap(),
            "--inputs",
            load_input.to_str().unwrap(),
            "--parity",
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "load screen failed: {}",
        stderr(&output)
    );
    let c0 = read_json(&load_dir.join("checkpoint_0.json"));
    assert_eq!(c0["map"], "demo");
    assert_eq!(c0["screens"]["in_game"], true);
    assert!(c0["screens"]["open_screens"].as_array().unwrap().is_empty());
    assert_eq!(png_dimensions(&load_dir.join("frame_0.png")), (640, 480));

    // Direct load event from a menu-mode replay enters the saved map.
    let direct_input = write_inputs(&fixture, "load_direct.txt", "tick 0 load_slot save0\n");
    let direct_dir = fixture.path("load_direct");
    let output = run_replay(
        &fixture,
        &[
            "--menu",
            "--save-dir",
            save_dir.to_str().unwrap(),
            "--seed",
            "1",
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--checkpoint-dir",
            direct_dir.to_str().unwrap(),
            "--inputs",
            direct_input.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "load_slot failed: {}",
        stderr(&output)
    );
    let c0 = read_json(&direct_dir.join("checkpoint_0.json"));
    assert_eq!(c0["map"], "demo");
    assert_eq!(c0["screens"]["in_game"], true);
}

#[test]
fn manual_save_and_load_screens_require_confirmation_and_type_custom_name() {
    let fixture = synthetic_fixture();
    let save_dir = fixture.path("manual_saves");
    let declined_inputs = write_inputs(
        &fixture,
        "manual_save_declined.txt",
        concat!(
            "tick 0 open_save\n",
            "tick 1 screen_confirm\n",
            "tick 2 screen_type \"Tower Run\"\n",
            "tick 3 screen_backspace\n",
            "tick 4 screen_type 2\n",
            "tick 5 screen_confirm\n",
            "tick 6 screen_no\n",
        ),
    );
    let inputs = write_inputs(
        &fixture,
        "manual_save.txt",
        concat!(
            "tick 0 open_save\n",
            "tick 1 screen_confirm\n",
            "tick 2 screen_type \"Tower Run\"\n",
            "tick 3 screen_backspace\n",
            "tick 4 screen_type 2\n",
            "tick 5 screen_confirm\n",
            "tick 6 screen_no\n",
            "tick 7 screen_confirm\n",
            "tick 8 screen_type \"Final Name\"\n",
            "tick 9 screen_confirm\n",
            "tick 10 screen_yes\n",
        ),
    );
    // Stop after the first No confirmation: nothing is written yet.
    let declined_out = fixture.path("manual_save_declined");
    let output = run_replay(
        &fixture,
        &[
            "--menu",
            "--seed",
            "0",
            "--ticks",
            "7",
            "--checkpoint-ticks",
            "7",
            "--checkpoint-dir",
            declined_out.to_str().unwrap(),
            "--inputs",
            declined_inputs.to_str().unwrap(),
            "--save-dir",
            save_dir.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "declined save failed: {}",
        stderr(&output)
    );
    assert!(
        !save_dir.join("save").join("save0").exists(),
        "No must not write before the second confirmation"
    );
    let declined = read_json(&declined_out.join("checkpoint_7.json"));
    assert_eq!(declined["screens"]["open_screens"][0], "save");

    let out_dir = fixture.path("manual_save_out");
    let output = run_replay(
        &fixture,
        &[
            "--menu",
            "--seed",
            "0",
            "--ticks",
            "11",
            "--checkpoint-ticks",
            "11",
            "--checkpoint-dir",
            out_dir.to_str().unwrap(),
            "--inputs",
            inputs.to_str().unwrap(),
            "--save-dir",
            save_dir.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(
        output.status.success(),
        "manual save failed: {}",
        stderr(&output)
    );
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert!(
            save_dir.join("save").join("save0").join(file).is_file(),
            "missing save0/{file}"
        );
    }
    let table = opensoulbringer::save::SaveDat::read(&save_dir.join("save.dat"))
        .expect("save.dat metadata");
    assert_eq!(
        table.record(0).expect("slot 0 metadata").name(),
        "Final Name"
    );

    // Manual load confirmation declines then loads a saved demo slot.
    let load_save_dir = fixture.path("manual_load_saves");
    let save_input = write_inputs(&fixture, "manual_base_save.txt", "tick 0 save_slot 0\n");
    let base_out = fixture.path("manual_base_out");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "1",
            "--ticks",
            "1",
            "--checkpoint-dir",
            base_out.to_str().unwrap(),
            "--inputs",
            save_input.to_str().unwrap(),
            "--save-dir",
            load_save_dir.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(output.status.success(), "base save failed: {}", stderr(&output));

    let load_inputs = write_inputs(
        &fixture,
        "manual_load.txt",
        "tick 0 screen_confirm\ntick 1 screen_no\ntick 2 screen_confirm\ntick 3 screen_yes\n",
    );
    let load_out = fixture.path("manual_load_out");
    let output = run_replay(
        &fixture,
        &[
            "--menu-screen",
            "load",
            "--save-dir",
            load_save_dir.to_str().unwrap(),
            "--seed",
            "1",
            "--ticks",
            "4",
            "--checkpoint-ticks",
            "1,2,4",
            "--checkpoint-dir",
            load_out.to_str().unwrap(),
            "--inputs",
            load_inputs.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(output.status.success(), "manual load failed: {}", stderr(&output));
    let declined = read_json(&load_out.join("checkpoint_2.json"));
    assert_eq!(declined["screens"]["open_screens"][0], "load");
    assert_eq!(declined["screens"]["in_game"], false);
    let loaded = read_json(&load_out.join("checkpoint_4.json"));
    assert_eq!(loaded["map"], "demo");
    assert_eq!(loaded["screens"]["in_game"], true);
}
