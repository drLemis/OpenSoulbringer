//! Phase 6 P6.1 UI screen state, save-slot integration, and rendering tests
//! using synthetic data only.

#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::PathBuf;

use common::Fixture;
use opensoulbringer::app::common::AppContext;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::inventory_view::InventoryViewOptions;
use opensoulbringer::app::parity::CharacterPanelState;
use opensoulbringer::app::screens::{
    CreditsState, GameOverReason, GameOverState, InventoryState, JournalState, MessageState,
    OptionsState, PauseState, Screen, ScreenInput, ScreenOpen, ScreenOutcome, ScreenStack,
    SlotListPurpose, SlotListState, SlotStatus, character_screen_view_from_state,
    credits_screen_view, format_timestamp, game_over_view, inventory_entry_count,
    inventory_view_from_session, journal_view_from_session, list_save_slots, load_save_slot,
    message_popup_view, next_inventory_filter_category, options_screen_view, pause_screen_view,
    save_menu_slot, screen_input_for_actions, slot_list_screen_view,
};
use opensoulbringer::config::{CliOverrides, QolSection};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer};
use opensoulbringer::save::SaveDat;
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    BACK_BUTTON_RECT, FNT_RECORD_MARKER, FNT_RECORD_TAIL, MESSAGE_OK_RECT, OVERWRITE_NO_RECT,
    OVERWRITE_YES_RECT, PAGE_FILE_BYTES, PALETTE_BYTES, PAUSE_QUIT_YES_RECT, TextUiAssets,
    draw_character_screen, draw_credits_screen, draw_game_over_screen, draw_inventory_screen,
    draw_journal_screen, draw_message_popup, draw_options_screen, draw_pause_screen,
    draw_screen_background, draw_slot_list_screen, inventory_row_rect, journal_entry_rect,
    options_line_rect, pause_menu_item_rect, slot_row_rect,
};
use winit::keyboard::KeyCode;

fn resolve_ctx(fixture: &Fixture, config_text: &str) -> AppContext {
    fixture.write_text("ui_config.toml", config_text);
    AppContext::from_cli(CliOverrides {
        config: Some(fixture.path("ui_config.toml")),
        data_root: Some(fixture.root.clone()),
        ..CliOverrides::default()
    })
    .expect("resolve app context")
}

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

fn write_synthetic_items(fixture: &Fixture) {
    let obj = [
        write_obj_line(1, "apple", "na_apple", 10, 1, 5, 0, 0),
        write_obj_line(5, "sword", "na_sword", 50, 5, 100, 0, 0),
        write_obj_line(6, "helm", "na_helm", 100, 3, 200, 6, 8),
    ]
    .join("");
    fixture.write_text("data/obj.dat", &obj);
}

fn session_with_map(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn slot_info(
    slot: i32,
    quicksave: bool,
    name: &str,
    status: SlotStatus,
    occupied: bool,
) -> opensoulbringer::app::screens::SaveSlotInfo {
    opensoulbringer::app::screens::SaveSlotInfo {
        slot,
        quicksave,
        name: name.to_owned(),
        timestamp: 1_700_000_000,
        area: if status.is_valid() {
            "demo".to_owned()
        } else {
            String::new()
        },
        map: if status.is_valid() {
            "demo.map".to_owned()
        } else {
            String::new()
        },
        status,
        occupied,
    }
}

// -------------------------------------------------------------------------
// Synthetic text assets
// -------------------------------------------------------------------------

fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn build_test_font() -> Vec<u8> {
    let glyphs: [(u16, i32, i32, i32, i32, i32, i16); 3] = [
        (b' ' as u16, 0, 0, 0, 4, 0, 0),
        (b'?' as u16, 0x4E, 1, 0, 3, 3, 0),
        (b'A' as u16, 0x4E, 1, 0, 3, 3, 0),
    ];
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(glyphs.len() as u16).to_le_bytes());
    for (code, material, u, v, width, height, y_offset) in glyphs {
        bytes.extend_from_slice(&code.to_le_bytes());
        bytes.extend_from_slice(&FNT_RECORD_MARKER.to_le_bytes());
        bytes.extend_from_slice(&material.to_le_bytes());
        bytes.extend_from_slice(&u.to_le_bytes());
        bytes.extend_from_slice(&v.to_le_bytes());
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(&y_offset.to_le_bytes());
        bytes.extend_from_slice(&FNT_RECORD_TAIL.to_le_bytes());
    }
    bytes
}

fn write_synthetic_ui_assets(fixture: &Fixture) -> PathBuf {
    let dir = fixture.path("ui_assets");
    fs::create_dir_all(&dir).expect("create ui asset dir");
    let mut palette = vec![0u8; PALETTE_BYTES];
    palette[0..3].copy_from_slice(&[10, 20, 30]);
    palette[3..6].copy_from_slice(&[255, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 255, 0]);
    palette[9..12].copy_from_slice(&[0, 0, 255]);
    fs::write(dir.join("RPG.PAL"), &palette).expect("write palette");
    let mut page = vec![0u8; PAGE_FILE_BYTES];
    page[0] = 0;
    page[1] = 1;
    page[2] = 2;
    page[3] = 3;
    for number in 78..=81 {
        fs::write(dir.join(format!("tpage{number}.bin")), &page).expect("write page");
    }
    let font = build_test_font();
    for name in [
        "magc.fnt", "hbut.fnt", "5pxy.fnt", "5pxx.fnt", "5pxb.fnt", "phil.fnt", "cred.fnt",
    ] {
        fs::write(dir.join(name), &font).expect("write font");
    }
    let lang_dir = dir.join("lang").join("english");
    fs::create_dir_all(&lang_dir).expect("create lang dir");
    let panel = concat!(
        "e_opt0ng \"New Game\"\r\n",
        "e_optlso \"Yes\"\r\n",
        "e_optlsn \"No\"\r\n",
        "e_pan197 \"Replace save game?\"\r\n",
        "e_pan198 \"Error loading game!\"\r\n",
        "e_pan199 \"Error saving game!\"\r\n",
        "e_qltext \"\"\r\n",
    );
    fs::write(lang_dir.join("e_panel.uni"), utf16le_bom(panel)).expect("write panel");
    fs::write(
        lang_dir.join("e_qltext.uni"),
        utf16le_bom("e_qlt001 \"Drive Off Brigand\"\r\ne_qlb001 \"The Ferryman asked me to drive off the brigand.\"\r\n"),
    )
    .expect("write quest text");
    dir
}

fn render_screen_once(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    draw: impl FnOnce(&mut Renderer, &TextUiAssets) -> Result<(), opensoulbringer::text::TextError>,
) -> opensoulbringer::renderer::RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw(renderer, assets).expect("draw screen");
    renderer.end_frame().expect("end frame")
}

// -------------------------------------------------------------------------
// State machine and hit testing
// -------------------------------------------------------------------------

#[test]
fn screen_input_mapping_and_pause_message_transitions_are_deterministic() {
    let bindings = BindingMap::original();
    let input_for = |key| screen_input_for_actions(&bindings.actions_for_key(key));
    assert_eq!(input_for(KeyCode::Escape), Some(ScreenInput::Back));
    assert_eq!(input_for(KeyCode::ArrowUp), Some(ScreenInput::Up));
    assert_eq!(input_for(KeyCode::ArrowDown), Some(ScreenInput::Down));
    assert_eq!(input_for(KeyCode::ArrowLeft), Some(ScreenInput::Left));
    assert_eq!(input_for(KeyCode::ArrowRight), Some(ScreenInput::Right));
    assert_eq!(input_for(KeyCode::Enter), Some(ScreenInput::Confirm));
    assert_eq!(input_for(KeyCode::Digit2), Some(ScreenInput::Digit(2)));
    assert_eq!(input_for(KeyCode::Numpad5), Some(ScreenInput::Digit(5)));
    assert_eq!(input_for(KeyCode::Tab), Some(ScreenInput::Toggle));
    assert_eq!(input_for(KeyCode::KeyY), Some(ScreenInput::Yes));
    assert_eq!(input_for(KeyCode::KeyN), Some(ScreenInput::No));
    assert_eq!(input_for(KeyCode::KeyI), None);
    assert_eq!(input_for(KeyCode::KeyJ), None);
    assert!(bindings.is_bound(InputAction::ToggleJournal, KeyCode::KeyJ));

    let mut stack = ScreenStack::new();
    assert!(stack.is_empty());
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::None
    );

    // Pause menu: up/down wrap, confirm opens sub-screens, quit needs confirm.
    stack.push(Screen::Pause(PauseState::new()));
    assert_eq!(stack.handle_input(ScreenInput::Up), ScreenOutcome::None);
    let Some(Screen::Pause(state)) = stack.top() else {
        panic!("pause screen");
    };
    assert_eq!(state.selected, 5);
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::None
    );
    assert!(
        matches!(stack.top(), Some(Screen::Pause(state)) if state.confirm_quit && state.confirm_yes)
    );
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::QuitConfirmed
    );
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::None);
    let Some(Screen::Pause(state)) = stack.top() else {
        panic!("pause screen");
    };
    assert!(!state.confirm_quit);

    let Some(Screen::Pause(state)) = stack.top_mut() else {
        panic!("pause screen");
    };
    state.selected = 1;
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::OpenScreen(ScreenOpen::SaveGame)
    );
    let Some(Screen::Pause(state)) = stack.top_mut() else {
        panic!("pause screen");
    };
    state.selected = 2;
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::OpenScreen(ScreenOpen::LoadGame)
    );
    let Some(Screen::Pause(state)) = stack.top_mut() else {
        panic!("pause screen");
    };
    state.selected = 3;
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::OpenScreen(ScreenOpen::Options)
    );
    let Some(Screen::Pause(state)) = stack.top_mut() else {
        panic!("pause screen");
    };
    state.selected = 4;
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::OpenScreen(ScreenOpen::Credits)
    );

    // Message popup dismisses with Confirm, Back, or Ok click.
    stack.push_message("Error loading game!", "slot 2 is corrupt");
    assert_eq!(stack.len(), 2);
    assert!(matches!(stack.top(), Some(Screen::Message(_))));
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::Closed
    );
    assert!(matches!(stack.top(), Some(Screen::Pause(_))));
    stack.push_message("Error saving game!", "disk full");
    stack.pointer_move(MESSAGE_OK_RECT.x + 2.0, MESSAGE_OK_RECT.y + 2.0);
    let Some(Screen::Message(state)) = stack.top() else {
        panic!("message");
    };
    assert!(state.ok_hovered);
    assert_eq!(
        stack.pointer_click(MESSAGE_OK_RECT.x + 2.0, MESSAGE_OK_RECT.y + 2.0),
        ScreenOutcome::Closed
    );
    // Back closes the pause screen (resume).
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());

    // Mouse pause navigation and quit confirmation click.
    stack.push(Screen::Pause(PauseState::new()));
    let item = pause_menu_item_rect(1);
    stack.pointer_move(item.x + 2.0, item.y + 2.0);
    let Some(Screen::Pause(state)) = stack.top() else {
        panic!("pause");
    };
    assert_eq!(state.hovered, Some(1));
    assert_eq!(
        stack.pointer_click(item.x + 2.0, item.y + 2.0),
        ScreenOutcome::OpenScreen(ScreenOpen::SaveGame)
    );
    let Some(Screen::Pause(state)) = stack.top_mut() else {
        panic!("pause");
    };
    state.start_quit_confirm();
    assert_eq!(
        stack.pointer_click(PAUSE_QUIT_YES_RECT.x + 1.0, PAUSE_QUIT_YES_RECT.y + 1.0),
        ScreenOutcome::QuitConfirmed
    );
}

#[test]
fn slot_list_navigation_hit_testing_and_confirmation_flow() {
    let slots = vec![
        slot_info(0, false, "Hero", SlotStatus::Valid, true),
        slot_info(1, false, "(empty)", SlotStatus::Empty, false),
        slot_info(
            2,
            false,
            "Broken",
            SlotStatus::Corrupt("s_main.sav: bad marker".to_owned()),
            true,
        ),
    ];
    let mut state = SlotListState::for_load(slots.clone());
    assert_eq!(state.selected, 0);
    state.move_selection(1);
    assert_eq!(state.selected, 1);
    state.move_selection(-2);
    assert_eq!(state.selected, 2);
    state.select_index(9);
    assert_eq!(state.selected, 2);
    assert_eq!(format_timestamp(1_700_000_000), "2023-11-14 22:13 UTC");
    assert_eq!(format_timestamp(0), "-");

    let mut stack = ScreenStack::new();
    stack.push(Screen::LoadGame(state));
    // Invalid rows still show the hardened error popup instead of a prompt.
    let row1 = slot_row_rect(1);
    stack.pointer_move(row1.x + 4.0, row1.y + 4.0);
    let Some(Screen::LoadGame(state)) = stack.top() else {
        panic!("load screen");
    };
    assert_eq!(state.hovered, Some(1));
    assert_eq!(
        stack.pointer_click(row1.x + 4.0, row1.y + 4.0),
        ScreenOutcome::None
    );
    let Some(Screen::Message(message)) = stack.top() else {
        panic!("error popup expected");
    };
    assert_eq!(message.title, "Error loading game!");
    assert!(message.body.contains("Slot 2"));
    assert!(message.body.contains("empty or missing"));
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::Closed
    );
    assert!(matches!(stack.top(), Some(Screen::LoadGame(_))));

    let row2 = slot_row_rect(2);
    assert_eq!(
        stack.pointer_click(row2.x + 4.0, row2.y + 4.0),
        ScreenOutcome::None
    );
    let Some(Screen::Message(message)) = stack.top() else {
        panic!("corrupt popup expected");
    };
    assert_eq!(message.title, "Error loading game!");
    assert!(message.body.contains("bad marker"));
    stack.pointer_click(MESSAGE_OK_RECT.x + 1.0, MESSAGE_OK_RECT.y + 1.0);
    assert!(matches!(stack.top(), Some(Screen::LoadGame(_))));

    // Load needs Yes/No confirmation: No/Back returns, Yes loads.
    assert_eq!(
        stack.handle_input(ScreenInput::Digit(1)),
        ScreenOutcome::None
    );
    {
        let Some(Screen::LoadGame(state)) = stack.top() else {
            panic!("load prompt");
        };
        assert_eq!(state.overwrite.as_ref().map(|o| o.slot), Some(0));
        assert!(state.overwrite.as_ref().unwrap().yes_selected);
        let view = slot_list_screen_view(state, SlotListPurpose::LoadGame);
        assert!(view.overwrite.is_some());
    }
    assert_eq!(stack.handle_input(ScreenInput::Left), ScreenOutcome::None);
    {
        let Some(Screen::LoadGame(state)) = stack.top() else {
            panic!("load prompt");
        };
        assert!(!state.overwrite.as_ref().unwrap().yes_selected);
    }
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert!(matches!(stack.top(), Some(Screen::LoadGame(state)) if state.overwrite.is_none()));
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert_eq!(
        stack.handle_input(ScreenInput::Yes),
        ScreenOutcome::LoadSlot(0)
    );
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());

    // Save starts on the first empty slot; select the occupied slot to test
    // the overwrite wording/prompt path for slot -> typed name -> Yes/No.
    let mut save_state = SlotListState::for_save(slots);
    assert_eq!(save_state.selected, 1);
    save_state.move_selection(-1);
    assert_eq!(save_state.selected, 0);
    stack.push(Screen::SaveGame(save_state));
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    let Some(Screen::SaveGame(state)) = stack.top() else {
        panic!("save name entry");
    };
    assert!(state.name_entry.is_some());
    // Blank name stays in entry.
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert!(stack.top().is_some_and(
        |screen| matches!(screen, Screen::SaveGame(state) if state.name_entry.is_some())
    ));
    assert!(stack.type_name_text("Tower Run"));
    assert!(stack.backspace_name());
    assert!(stack.type_name_text("2"));
    {
        let Some(Screen::SaveGame(state)) = stack.top() else {
            panic!("save name entry");
        };
        let view = slot_list_screen_view(state, SlotListPurpose::SaveGame);
        assert!(view.name_entry.is_some());
        assert_eq!(view.name_entry.as_ref().unwrap().name, "Tower Ru2");
    }
    // Submitting opens Yes/No save confirmation; No cancels without outcome.
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    {
        let Some(Screen::SaveGame(state)) = stack.top() else {
            panic!("save confirm");
        };
        assert!(state.overwrite.is_some());
        assert_eq!(state.pending_name.as_deref(), Some("Tower Ru2"));
    }
    assert_eq!(stack.handle_input(ScreenInput::Left), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    let Some(Screen::SaveGame(state)) = stack.top() else {
        panic!("save screen");
    };
    assert!(state.overwrite.is_none());
    assert!(state.pending_name.is_none());
    // Enter again, type Final, confirm Yes -> SaveSlot with pending name.
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert!(stack.type_name_text("Final"));
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::SaveSlot(0)
    );
    assert_eq!(stack.take_pending_save_name().as_deref(), Some("Final"));

    // Pointer flow: row click -> name entry -> confirm -> No/Yes buttons.
    let row1 = slot_row_rect(1);
    assert_eq!(
        stack.pointer_click(row1.x + 4.0, row1.y + 4.0),
        ScreenOutcome::None
    );
    assert!(stack.name_entry_active());
    assert!(stack.type_name_text("Pointer"));
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert_eq!(
        stack.pointer_click(OVERWRITE_NO_RECT.x + 2.0, OVERWRITE_NO_RECT.y + 2.0),
        ScreenOutcome::None
    );
    assert_eq!(
        stack.pointer_click(row1.x + 4.0, row1.y + 4.0),
        ScreenOutcome::None
    );
    assert!(stack.type_name_text("Pointer"));
    assert_eq!(stack.handle_input(ScreenInput::Confirm), ScreenOutcome::None);
    assert_eq!(
        stack.pointer_click(OVERWRITE_YES_RECT.x + 2.0, OVERWRITE_YES_RECT.y + 2.0),
        ScreenOutcome::SaveSlot(1)
    );
    assert_eq!(stack.take_pending_save_name().as_deref(), Some("Pointer"));

    // Back button closes the slot list when no prompt/name entry is open.
    assert_eq!(
        stack.pointer_click(BACK_BUTTON_RECT.x + 2.0, BACK_BUTTON_RECT.y + 2.0),
        ScreenOutcome::Closed
    );
    assert!(stack.is_empty());
}

#[test]
fn options_inventory_journal_and_credits_navigation_hit_testing() {
    let fixture = Fixture::new();
    let ctx = resolve_ctx(
        &fixture,
        r#"schema_version = 1

[display]
mode = "borderless"
width = 1280
height = 720
keep_aspect = true

[audio]
master = 0.5
music = 0.25

[qol]
dialogue_log = true
invert_x = true
inventory_sort = "name"
inventory_filter = true
item_tooltips = true
"#,
    );
    let mut options = OptionsState::from_settings(&ctx.resolved.effective);
    assert_eq!(options.selected_label(), Some("Blood"));
    assert_eq!(options.selected_value(), "Normal");
    let view = options_screen_view(&options);
    assert_eq!(view.lines.len(), 8);
    let option_value = |state: &OptionsState, wanted: &str| {
        options_screen_view(state)
            .lines
            .into_iter()
            .find(|line| line.label == wanted)
            .map(|line| line.value)
    };
    assert_eq!(option_value(&options, "Blood").as_deref(), Some("Normal"));
    assert_eq!(option_value(&options, "Effects").as_deref(), Some("Normal"));
    assert_eq!(option_value(&options, "Tooltips").as_deref(), Some("On"));
    assert_eq!(
        option_value(&options, "Text Display").as_deref(),
        Some("Medium")
    );
    assert_eq!(
        option_value(&options, "Always Run").as_deref(),
        Some("Off")
    );
    assert_eq!(option_value(&options, "Music").as_deref(), Some("25%"));
    assert_eq!(option_value(&options, "Sfx").as_deref(), Some("100%"));
    assert_eq!(option_value(&options, "Speech").as_deref(), Some("75%"));
    assert!(view.footer.contains("Left/Right"));
    assert!(!view.footer.contains("launcher"));
    assert!(!view.footer.contains("read-only"));

    // Every control is editable and writes back to typed effective fields.
    let before_edit = ctx.resolved.effective.clone();
    let mut all = OptionsState::from_settings(&before_edit);
    for index in 0..8 {
        let label = all.selected_label().expect("control label").to_owned();
        let before = all.selected_value();
        let changed = all.adjust_left() || all.activate();
        assert!(changed, "{label} must be editable");
        assert_ne!(all.selected_value(), before, "{label} value changed");
        if index < 7 {
            all.move_selection(1);
        }
    }
    let mut edited = before_edit.clone();
    assert!(all.apply_to_effective(&mut edited));
    assert_eq!(edited.options.blood, opensoulbringer::config::BloodSetting::Gore);
    assert_eq!(edited.options.effects, opensoulbringer::config::EffectsSetting::High);
    assert!(!edited.options.tooltips);
    assert_eq!(
        edited.options.text_display,
        opensoulbringer::config::TextDisplaySetting::Fast
    );
    assert!(edited.options.always_run);
    assert!(edited.audio.music < before_edit.audio.music);
    assert!(edited.audio.sfx < before_edit.audio.sfx);
    assert!(edited.audio.voice < before_edit.audio.voice);

    options.move_selection(1);
    assert_eq!(options.selected_label(), Some("Effects"));
    assert!(options.adjust_left());
    assert_eq!(option_value(&options, "Effects").as_deref(), Some("High"));
    assert!(options.adjust_right());
    assert_eq!(options.selected_label(), Some("Effects"));

    let mut stack = ScreenStack::new();
    stack.push(Screen::Options(options));
    let effects_row = options_line_rect(1);
    stack.pointer_move(effects_row.x + 1.0, effects_row.y + 1.0);
    let Some(Screen::Options(state)) = stack.top() else {
        panic!("options");
    };
    assert_eq!(state.hovered, Some(1));
    // Clicking a control row selects it and steps it right.
    let Some(Screen::Options(state)) = stack.top() else {
        panic!("options");
    };
    assert_eq!(state.hovered, Some(1));
    // Clicking a control row selects it and steps it right.
    stack.pointer_click(effects_row.x + 1.0, effects_row.y + 1.0);
    {
        let Some(Screen::Options(state)) = stack.top() else {
            panic!("options");
        };
        assert_eq!(state.selected_label(), Some("Effects"));
        assert_eq!(state.selected_value(), "Low");
    }
    // Keyboard navigation wraps across all eight controls.
    for _ in 0..8 {
        stack.handle_input(ScreenInput::Down);
    }
    let Some(Screen::Options(state)) = stack.top() else {
        panic!("options");
    };
    assert_eq!(state.selected_label(), Some("Effects"));
    let view = options_screen_view(state);
    assert!(view.lines.iter().any(|line| line.selected));
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());

    // Credits lines carry project/version/settings summary.
    let credits = CreditsState::from_context(&ctx.resolved.effective, &ctx.game_root);
    let view = credits_screen_view(&credits);
    assert!(
        view.lines
            .iter()
            .any(|line| line.contains("OpenSoulbringer"))
    );
    assert!(view.lines.iter().any(|line| line.contains("Profile")));
    assert!(view.lines.iter().any(|line| line.contains("Renderer")));
    stack.push(Screen::Credits(credits));
    assert_eq!(
        stack.pointer_click(BACK_BUTTON_RECT.x + 1.0, BACK_BUTTON_RECT.y + 1.0),
        ScreenOutcome::Closed
    );

    // Inventory navigation/filter cycle and journal selection/hit testing.
    stack.push(Screen::Inventory(InventoryState::new(None, 5)));
    stack.handle_input(ScreenInput::Down);
    stack.handle_input(ScreenInput::Down);
    let Some(Screen::Inventory(state)) = stack.top() else {
        panic!("inventory");
    };
    assert_eq!(state.selected, 2);
    let row = inventory_row_rect(1);
    stack.pointer_move(row.x + 2.0, row.y + 2.0);
    stack.pointer_click(row.x + 2.0, row.y + 2.0);
    let Some(Screen::Inventory(state)) = stack.top() else {
        panic!("inventory");
    };
    assert_eq!(state.selected, 1);
    assert_eq!(state.hovered, Some(1));
    assert_eq!(
        next_inventory_filter_category(None),
        Some(opensoulbringer::inventory::ItemCategory::General)
    );
    assert_eq!(
        next_inventory_filter_category(Some(opensoulbringer::inventory::ItemCategory::Armor)),
        None
    );
    let Some(Screen::Inventory(state)) = stack.top_mut() else {
        panic!("inventory");
    };
    assert_eq!(
        state.cycle_filter(),
        Some(opensoulbringer::inventory::ItemCategory::General)
    );
    // Back closes inventory through either I/Back or the Close button.
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);

    stack.push(Screen::Journal(JournalState::new(3)));
    stack.handle_input(ScreenInput::Down);
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.selected, 1);
    let entry = journal_entry_rect(2);
    stack.pointer_click(entry.x + 2.0, entry.y + 2.0);
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.selected, 2);
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
}

// -------------------------------------------------------------------------
// Save/load slot listing, validation, and session preservation
// -------------------------------------------------------------------------

#[test]
fn load_and_save_slots_use_save_dat_validation_and_keep_session_on_error() {
    let fixture = Fixture::new();
    let save_dir = fixture.path("alt-saves");
    let escaped = save_dir.to_string_lossy().replace('\\', "\\\\");
    let ctx = resolve_ctx(
        &fixture,
        &format!("schema_version = 1\n\n[save]\ndir = \"{escaped}\"\nquicksave = true\n"),
    );
    let mut session = session_with_map(&fixture, 7);
    session.set_flag("gg_screen", 42);
    session
        .execute_action("QLAdd", &["ql001", "qlt001", "qlb001"])
        .expect("QLAdd");
    session.advance_ticks(2);

    // Save menu slot 0 with deterministic metadata.
    let loaded_dir = save_menu_slot(
        &ctx,
        &mut session,
        0,
        Some("Test Slot"),
        Some(1_700_000_000),
    )
    .expect("save slot 0");
    assert!(loaded_dir.ends_with("save0"));
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        assert!(loaded_dir.join(file).is_file(), "missing {file}");
    }
    assert!(save_dir.join("save.dat").is_file());
    let ctx_quick = ctx.save_quick_session(&mut session).expect("quicksave");
    assert!(ctx_quick.ends_with("save-quick"));

    // Populate corrupt slot 2 and missing slot 3 metadata rows.
    let dat_path = save_dir.join("save.dat");
    let mut table = SaveDat::read_or_default(&dat_path).expect("read override save.dat");
    table.update_slot(2, "Bad Slot", 0, 1_700_000_100).unwrap();
    table
        .update_slot(3, "Missing Slot", 0, 1_700_000_200)
        .unwrap();
    table.write(&dat_path).expect("write override save.dat");
    let slot2_dir = save_dir.join("save").join("save2");
    fs::create_dir_all(&slot2_dir).unwrap();
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        fs::write(slot2_dir.join(file), b"garbage").unwrap();
    }

    let saved_snapshot = session.game_snapshot().persistent_snapshot();

    // Load list includes menu slots and the existing quicksave.
    let load_slots = list_save_slots(&ctx, SlotListPurpose::LoadGame);
    assert_eq!(load_slots.len(), 6);
    let slot0 = &load_slots[0];
    assert_eq!(slot0.slot, 0);
    assert!(slot0.is_valid());
    assert_eq!(slot0.name, "Test Slot");
    assert_eq!(slot0.timestamp, 1_700_000_000);
    assert_eq!(slot0.area, "demo");
    assert_eq!(slot0.details_text().contains("2023-11-14 22:13 UTC"), true);
    assert!(slot0.details_text().contains("demo"));
    assert!(matches!(load_slots[1].status, SlotStatus::Empty));
    assert!(!load_slots[1].occupied);
    assert!(
        matches!(&load_slots[2].status, SlotStatus::Corrupt(message) if message.contains("s_main.sav"))
    );
    assert!(matches!(&load_slots[3].status, SlotStatus::Missing(_)));
    let quick = &load_slots[5];
    assert_eq!(quick.slot, opensoulbringer::save::QUICKSAVE_SLOT);
    assert!(quick.quicksave);
    assert!(quick.is_valid());
    assert_eq!(quick.name, "Quicksave");
    assert_eq!(quick.area, "demo");
    assert!(quick.timestamp > 0);

    // Save list contains only the five menu slots.
    let save_slots = list_save_slots(&ctx, SlotListPurpose::SaveGame);
    assert_eq!(save_slots.len(), 5);
    assert!(save_slots[0].is_valid());
    assert!(save_slots[0].occupied);
    assert!(!save_slots[1].occupied);

    // View model shows status labels and error footer for the selected row.
    let mut load_state = SlotListState::for_load(load_slots.clone());
    assert_eq!(load_state.selected, 0);
    let view = slot_list_screen_view(&load_state, SlotListPurpose::LoadGame);
    assert_eq!(view.rows.len(), 6);
    assert_eq!(
        view.rows[0].status_kind,
        opensoulbringer::text::SlotStatusKind::Valid
    );
    assert_eq!(
        view.rows[2].status_kind,
        opensoulbringer::text::SlotStatusKind::Corrupt
    );
    assert_eq!(view.rows[3].status, "missing");
    load_state.select_index(2);
    let view = slot_list_screen_view(&load_state, SlotListPurpose::LoadGame);
    assert!(view.footer_warning);
    assert!(view.footer.contains("s_main.sav"));

    // Loading valid slot 0 restores the saved session state.
    let mut fresh = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(7)
            .without_scripts(),
    )
    .expect("fresh session");
    let description = load_save_slot(&ctx, &mut fresh, 0).expect("load slot 0");
    assert!(description.contains("slot 0"));
    assert_eq!(fresh.flag("gg_screen"), Some(42));
    assert_eq!(fresh.quest_log().len(), 1);
    assert_eq!(fresh.game_snapshot().persistent_snapshot(), saved_snapshot);

    // Loading the quicksave slot also works through the same helper.
    let mut fresh_quick = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(7)
            .without_scripts(),
    )
    .expect("fresh session");
    load_save_slot(
        &ctx,
        &mut fresh_quick,
        opensoulbringer::save::QUICKSAVE_SLOT,
    )
    .expect("load quicksave");
    assert_eq!(fresh_quick.flag("gg_screen"), Some(42));

    // Failed loads (empty, corrupt, missing) return clear errors and leave the
    // live session snapshot unchanged.
    let mut guarded = session_with_map(&fixture, 21);
    guarded.set_flag("gg_keep", 9);
    let before = guarded.game_snapshot().persistent_snapshot();
    for slot in [1, 2, 3, 4] {
        let error = load_save_slot(&ctx, &mut guarded, slot).expect_err("slot must fail");
        assert!(!error.is_empty(), "slot {slot} error text");
        assert_eq!(
            guarded.game_snapshot().persistent_snapshot(),
            before,
            "failed load slot {slot} must not mutate session"
        );
    }
    let error = load_save_slot(&ctx, &mut guarded, 99).expect_err("invalid slot");
    assert!(error.contains("invalid save slot"));
    assert_eq!(guarded.game_snapshot().persistent_snapshot(), before);

    // Save failure (save dir path is a file) reports clearly and leaves the
    // live session snapshot unchanged.
    let blocked = fixture.path("blocked-save-file");
    fs::write(&blocked, b"not a directory").unwrap();
    let blocked_escaped = blocked.to_string_lossy().replace('\\', "\\\\");
    let blocked_ctx = resolve_ctx(
        &fixture,
        &format!("schema_version = 1\n\n[save]\ndir = \"{blocked_escaped}\"\n"),
    );
    let mut blocked_session = session_with_map(&fixture, 5);
    blocked_session.set_flag("gg_block", 1);
    let before_failed_save = blocked_session.game_snapshot().persistent_snapshot();
    let error = save_menu_slot(
        &blocked_ctx,
        &mut blocked_session,
        1,
        Some("Nope"),
        Some(1_700_000_300),
    )
    .expect_err("save must fail");
    assert!(error.contains("save failed"), "error: {error}");
    assert_eq!(
        blocked_session.game_snapshot().persistent_snapshot(),
        before_failed_save
    );
}

// -------------------------------------------------------------------------
// View-only inventory/journal rendering and determinism
// -------------------------------------------------------------------------

#[test]
fn inventory_and_journal_views_are_read_only_and_render_deterministically() {
    let fixture = Fixture::new();
    write_synthetic_items(&fixture);
    let ctx = resolve_ctx(&fixture, "schema_version = 1\n");
    let mut session = session_with_map(&fixture, 3);
    session
        .execute_action("AwardOb", &["P", "apple", "Apple", "2"])
        .expect("award apple");
    session
        .execute_action("AwardOb", &["P", "helm", "Helm"])
        .expect("award helm");
    session
        .execute_action("MakeHeld", &["P", "helm"])
        .expect("make held");
    session
        .execute_action("QLAdd", &["ql001", "e_qlt001", "e_qlb001"])
        .expect("QLAdd 1");
    session
        .execute_action(
            "QLAdd",
            &["ql002", "Second Quest", "A second journal body."],
        )
        .expect("QLAdd 2");
    let snapshot_before = session.game_snapshot().persistent_snapshot();

    // Default QoL view is original order with no filter.
    let qol_default = QolSection::default();
    let default_options = InventoryViewOptions::from_qol(&qol_default);
    let row_count =
        inventory_entry_count(&session, &InventoryState::new(None, 0), &default_options);
    assert!(row_count >= 2);
    let mut inventory_state = InventoryState::new(None, row_count);
    inventory_state.move_selection(1);
    let view = inventory_view_from_session(&session, &inventory_state, &default_options, false);
    assert!(view.title.contains("Inventory"));
    assert!(view.subtitle.contains("sort: original"));
    assert!(view.subtitle.contains("filter: off"));
    assert!(view.rows.len() <= opensoulbringer::text::INVENTORY_VISIBLE_ROWS);
    assert!(
        view.rows
            .iter()
            .any(|row| row.label.contains("na_apple") || row.label.contains("na_helm"))
    );
    assert!(
        view.detail_lines
            .iter()
            .any(|line| line.contains("durability"))
    );
    assert!(
        view.equipped_lines
            .iter()
            .any(|line| line.contains("held:"))
    );
    // QoL sort/filter/tooltip options stay view-only.
    let mut qol = QolSection::default();
    qol.inventory_sort = opensoulbringer::config::InventorySort::Name;
    qol.inventory_filter = true;
    qol.item_tooltips = true;
    let qol_options = InventoryViewOptions::from_qol(&qol);
    let mut filtered_state = InventoryState::new(None, row_count);
    filtered_state.cycle_filter();
    let qol_count = inventory_entry_count(&session, &filtered_state, &qol_options);
    filtered_state.set_row_count(qol_count);
    let qol_view = inventory_view_from_session(&session, &filtered_state, &qol_options, true);
    assert!(qol_view.subtitle.contains("sort: name"));
    assert!(qol_view.subtitle.contains("filter: general"));
    assert!(
        journal_view_from_session(&session, &JournalState::new(session.quest_log().len()))
            .entries
            .len()
            >= 2
    );
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        snapshot_before,
        "building views is read-only"
    );

    // Journal view shows both entries and selection/body.
    let mut journal_state = JournalState::new(session.quest_log().len());
    let journal = journal_view_from_session(&session, &journal_state);
    assert_eq!(journal.title, "Journal");
    assert_eq!(journal.entries.len(), 2);
    assert!(journal.entries[0].selected);
    assert_eq!(journal.body_title, "e_qlt001");
    assert_eq!(journal.body, "e_qlb001");
    journal_state.move_selection(1);
    let journal = journal_view_from_session(&session, &journal_state);
    assert_eq!(journal.body_title, "Second Quest");
    assert_eq!(journal.body, "A second journal body.");

    // Render every screen with synthetic assets and check determinism.
    let asset_dir = write_synthetic_ui_assets(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &asset_dir).expect("load synthetic ui assets");

    let load_slots = vec![
        slot_info(0, false, "Hero", SlotStatus::Valid, true),
        slot_info(1, false, "(empty)", SlotStatus::Empty, false),
        slot_info(
            2,
            false,
            "Broken",
            SlotStatus::Corrupt("s_main.sav: bad marker".to_owned()),
            true,
        ),
    ];
    let load_state = SlotListState::for_load(load_slots.clone());
    let load_view = slot_list_screen_view(&load_state, SlotListPurpose::LoadGame);
    let load_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_slot_list_screen(r, a, &load_view)
    });
    let load_frame_again = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_slot_list_screen(r, a, &load_view)
    });
    assert_eq!(load_frame, load_frame_again);
    assert!(
        load_frame
            .pixels()
            .chunks_exact(4)
            .any(|p| p[0] > 40 || p[1] > 40)
    );

    // Name-entry and load confirmation prompts render deterministically.
    let mut name_state = SlotListState::for_save(load_slots.clone());
    name_state.name_entry = Some(opensoulbringer::app::screens::SlotNameEntryState {
        slot: 1,
        name: "Tower Run".to_owned(),
    });
    let name_view = slot_list_screen_view(&name_state, SlotListPurpose::SaveGame);
    assert!(name_view.name_entry.is_some());
    let name_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_slot_list_screen(r, a, &name_view)
    });
    assert_eq!(
        name_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_slot_list_screen(r, a, &name_view)
        })
    );
    let mut load_prompt = SlotListState::for_load(load_slots.clone());
    load_prompt.overwrite = Some(opensoulbringer::app::screens::OverwriteState {
        slot: 0,
        yes_selected: true,
    });
    let load_prompt_view = slot_list_screen_view(&load_prompt, SlotListPurpose::LoadGame);
    assert!(load_prompt_view.overwrite.is_some());
    let load_prompt_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_slot_list_screen(r, a, &load_prompt_view)
    });
    assert_ne!(load_prompt_frame, load_frame);

    // Overwrite confirmation and message popup render deterministically.
    let mut save_state = SlotListState::for_save(load_slots.clone());
    save_state.overwrite = Some(opensoulbringer::app::screens::OverwriteState {
        slot: 0,
        yes_selected: true,
    });
    let save_view = slot_list_screen_view(&save_state, SlotListPurpose::SaveGame);
    let save_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_slot_list_screen(r, a, &save_view)
    });
    assert_eq!(
        save_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_slot_list_screen(r, a, &save_view)
        })
    );
    assert_ne!(save_frame, load_frame);

    let options_state = OptionsState::from_settings(&ctx.resolved.effective);
    let options_view = options_screen_view(&options_state);
    let options_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_options_screen(r, a, &options_view)
    });
    assert_eq!(
        options_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_options_screen(r, a, &options_view)
        })
    );

    let inventory_view =
        inventory_view_from_session(&session, &inventory_state, &default_options, false);
    let inventory_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_inventory_screen(r, a, &inventory_view)
    });
    assert_eq!(
        inventory_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_inventory_screen(r, a, &inventory_view)
        })
    );
    assert_eq!(
        session.game_snapshot().persistent_snapshot(),
        snapshot_before
    );

    let journal_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_journal_screen(r, a, &journal)
    });
    assert_eq!(
        journal_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_journal_screen(r, a, &journal)
        })
    );

    let pause_view = pause_screen_view(&PauseState::new());
    let pause_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_pause_screen(r, a, &pause_view)
    });
    assert_eq!(
        pause_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_pause_screen(r, a, &pause_view)
        })
    );

    let credits_view = credits_screen_view(&CreditsState::from_context(
        &ctx.resolved.effective,
        &ctx.game_root,
    ));
    let credits_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_credits_screen(r, a, &credits_view)
    });
    assert_eq!(
        credits_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_credits_screen(r, a, &credits_view)
        })
    );

    let mut character = CharacterPanelState::new("P")
        .with_points(2)
        .with_stats([1, 2, 3, 4, 5])
        .with_vitals(40, 50, 10, 20);
    character.defense = 6;
    character.gold = 45;
    character.set_status(Some("2 advancement point(s) available".to_owned()));
    let character_view = character_screen_view_from_state(&character);
    let character_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_character_screen(r, a, &character_view)
    });
    assert_eq!(
        character_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_character_screen(r, a, &character_view)
        })
    );
    assert_ne!(character_frame, pause_frame);

    let game_over_view = game_over_view(&GameOverState::new(GameOverReason::PlayerDied));
    let game_over_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_game_over_screen(r, a, &game_over_view)
    });
    assert_eq!(
        game_over_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_game_over_screen(r, a, &game_over_view)
        })
    );
    assert_ne!(game_over_frame, pause_frame);

    let message_view =
        message_popup_view(&MessageState::new("Error loading game!", "slot 2: corrupt"));
    let message_frame = render_screen_once(&mut renderer, &assets, |r, a| {
        draw_screen_background(r)?;
        draw_message_popup(r, a, &message_view)
    });
    assert_eq!(
        message_frame,
        render_screen_once(&mut renderer, &assets, |r, a| {
            draw_screen_background(r)?;
            draw_message_popup(r, a, &message_view)
        })
    );

    // The default main-menu frame is unchanged by screens being compiled in:
    // it still renders deterministically and differs from overlay frames.
    let menu_frame = opensoulbringer::text::render_main_menu_frame(
        &mut renderer,
        &assets,
        &opensoulbringer::text::MainMenuState::new(),
    )
    .expect("menu frame");
    assert_ne!(menu_frame, pause_frame);
    let _ = (Color::BLACK, qol_default);
    assets.release(&mut renderer);
}
