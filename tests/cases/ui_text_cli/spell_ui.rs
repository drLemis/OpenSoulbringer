//! Focused tests for issue #76 vanilla spell screen, state flow, and
//! session-backed casting through the UI action path.

use std::fs;
use std::path::PathBuf;

use crate::common::{Fixture, build_test_font, utf16le_bom};
use opensoulbringer::app::screens::{
    GameOverReason, GameOverState, MessageState, Screen, ScreenInput, ScreenOutcome, ScreenStack,
    SpellScreenAction, SpellState, perform_spell_action, spell_screen_view_from_session,
    spell_state_from_session, sync_spell_state,
};
use opensoulbringer::app::window::{
    ClickMoveStep, advance_click_destination, poll_spell_panel_request_into_stack,
};
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::SpellSchool;
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig, SpellPanelState};
use opensoulbringer::text::{
    PAGE_FILE_BYTES, PALETTE_BYTES, SPELL_BACK_RECT, SPELL_FALLBACK_BG, SPELL_VISIBLE_ROWS,
    TextUiAssets, TileBackground, draw_spell_screen, resolved_spell_status_line, spell_row_rect,
};

fn action_line(
    id: i32,
    object: &str,
    label: &str,
    weapon: &str,
    param5: i32,
    frame: u16,
    capture: &str,
    resource: i32,
    execution: u16,
    requirement: i32,
    spell: &str,
) -> String {
    format!(
        "START {id} {object} {label} ad0000 {param5} 0 0 0 0 0 0 0 0 {weapon} {frame} {capture} {resource} {execution} {requirement} {spell} 0 0 0 0 END"
    )
}

fn magic_fixture() -> Fixture {
    let fixture = Fixture::new();
    let actions = [
        action_line(0, "apple", "eat", "#", 0, 1, "#", 0, 0, 0, "#"),
        // Dreams: Minor Shield (e_act078, cost 25, req 13).
        action_line(
            274, "#", "act078", "#", 25, 1, "MSP_PER2", 715, 0, 13, "Dreams",
        ),
        // Dreams: Fire Bolt (e_act044, cost 15, req 12).
        action_line(
            290, "#", "act044", "#", 15, 1, "MSP_1LB1", 364, 8, 12, "Dreams",
        ),
        // Dreams: Minor Heal (e_act077, cost 20, req 11).
        action_line(
            320, "#", "act077", "#", 20, 1, "MSP_PER2", 715, 0, 11, "Dreams",
        ),
    ]
    .join("\r\n");
    fixture.write_text("data/actions.dat", &actions);
    fixture
}

fn magic_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.stats[9] = 20;
        player.secondary[0] = 100;
        player.max_hp = 100;
        player.set_hp(50);
    }
    assert!(session.attune_school("P", SpellSchool::Dreams));
    session
}

fn spawn_target(session: &mut GameSession, name: &str, hp: i16) {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(220, 282, 0);
    spawn.hp = hp;
    spawn.max_hp = hp.max(1);
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn target");
}

fn player_mana(session: &GameSession) -> i16 {
    session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .secondary[0]
}

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

fn panel(school: &str) -> SpellPanelState {
    SpellPanelState {
        school: school.to_owned(),
        fields: vec![school.to_owned()],
        active: true,
        request_count: 1,
    }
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
    let objact = concat!(
        "e_txsp09 \"Dreams\"\r\n",
        "e_act044 \"Fire Bolt\"\r\n",
        "e_act077 \"Minor Heal\"\r\n",
        "e_act078 \"Minor Shield\"\r\n",
        "e_ad0000 \"A deterministic test spell description that wraps across the detail pane.\"\r\n",
        "e_pan167 \"Back\"\r\n",
        "e_pan191 \"Element\"\r\n",
        "e_pan192 \"Target\"\r\n",
        "e_pan193 \"Description\"\r\n",
        "e_pan095 \"Fire\"\r\n",
    );
    fs::write(lang_dir.join("e_objact.uni"), utf16le_bom(objact)).expect("write objact");
    dir
}

fn render_frame(
    renderer: &mut Renderer,
    draw: impl FnOnce(&mut Renderer) -> Result<(), opensoulbringer::text::TextError>,
) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw(renderer).expect("draw frame");
    renderer.end_frame().expect("end frame")
}

#[test]
fn spell_view_and_fallback_rendering_are_deterministic() {
    let fixture = magic_fixture();
    let asset_dir = write_synthetic_ui_assets(&fixture);
    let session = magic_session(&fixture, 761);
    let panel = panel("Dreams");
    let state = spell_state_from_session(&session, &panel);
    assert_eq!(state.school, "Dreams");
    assert_eq!(state.row_count, 3);
    assert_eq!(state.request_count, 1);
    assert_eq!(state.selected, 0);

    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.title, "e_txsp09");
    assert_eq!(view.school, "Dreams");
    assert_eq!(view.subtitle, "book: dreams_book  spells: 3  learned: 3");
    assert_eq!(view.rows.len(), 3);
    // Entries are sorted by action ID: Minor Shield, Fire Bolt, Minor Heal.
    assert_eq!(
        view.rows
            .iter()
            .map(|row| row.action_id)
            .collect::<Vec<_>>(),
        [274, 290, 320]
    );
    assert_eq!(
        view.rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["e_act078", "e_act044", "e_act077"]
    );
    assert_eq!(
        view.rows.iter().map(|row| row.cost).collect::<Vec<_>>(),
        [25, 15, 20]
    );
    assert!(view.rows.iter().all(|row| row.learned && row.enabled));
    assert!(view.rows[0].selected);
    assert!(!view.rows[1].selected);
    assert_eq!(view.selected_name, "e_act078");
    assert_eq!(view.cost_line, "Mana cost: 25  Magic requirement: 13");
    assert!(!view.target.is_empty());
    assert!(view.status_line.is_none());
    assert!(view.footer.contains("Enter: cast"));

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &asset_dir).expect("load synthetic ui assets");
    assert_eq!(
        assets
            .tile_background(&mut renderer, TileBackground::Spell)
            .expect("spell tile lookup"),
        None,
        "synthetic assets exercise the fallback spell layout"
    );
    assert_eq!(assets.spell_examine_sheet(&mut renderer), None);

    let first = render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &view));
    assert_eq!(
        first,
        render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &view))
    );
    assert_eq!((first.width(), first.height()), (640, 480));
    assert_eq!(
        first.pixel(0, 0),
        Some([
            SPELL_FALLBACK_BG.r,
            SPELL_FALLBACK_BG.g,
            SPELL_FALLBACK_BG.b,
            255
        ])
    );
    let non_black = first
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 8 || pixel[1] > 8 || pixel[2] > 8)
        .count();
    assert!(non_black > 1_000, "fallback spell frame is non-empty");

    // Selecting another spell changes detail/rows and renders deterministically.
    let mut moved = state.clone();
    moved.select_index(1);
    let moved_view = spell_screen_view_from_session(&session, &moved);
    assert_eq!(moved_view.selected_name, "e_act044");
    assert_eq!(moved_view.cost_line, "Mana cost: 15  Magic requirement: 12");
    assert!(moved_view.rows[1].selected && !moved_view.rows[0].selected);
    let moved_frame = render_frame(&mut renderer, |r| {
        draw_spell_screen(r, &assets, &moved_view)
    });
    assert_ne!(first, moved_frame);
    assert_eq!(
        moved_frame,
        render_frame(&mut renderer, |r| draw_spell_screen(
            r,
            &assets,
            &moved_view
        ))
    );

    // Disabled / unlearned rows and status feedback visibly affect the frame.
    let mut disabled_view = moved_view.clone();
    disabled_view.rows[1].enabled = false;
    disabled_view.rows[1].learned = false;
    let disabled_frame = render_frame(&mut renderer, |r| {
        draw_spell_screen(r, &assets, &disabled_view)
    });
    assert_ne!(moved_frame, disabled_frame);
    let mut status_view = moved_view.clone();
    status_view.status_line = Some("Spell failed: insufficient mana".to_owned());
    let status_frame = render_frame(&mut renderer, |r| {
        draw_spell_screen(r, &assets, &status_view)
    });
    assert_ne!(moved_frame, status_frame);
    assert_eq!(
        status_frame,
        render_frame(&mut renderer, |r| {
            draw_spell_screen(r, &assets, &status_view)
        })
    );

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}

#[test]
fn spell_screen_stack_navigation_confirm_pointer_and_back() {
    let panel = panel("Dreams");
    let mut state = SpellState::new(&panel);
    state.set_row_count(3);
    let mut stack = ScreenStack::new();
    stack.push(Screen::Spell(state));

    // Up/Down wrap selection; digits select directly.
    assert_eq!(stack.handle_input(ScreenInput::Down), ScreenOutcome::None);
    let Some(Screen::Spell(state)) = stack.top() else {
        panic!("spell");
    };
    assert_eq!(state.selected, 1);
    assert_eq!(stack.handle_input(ScreenInput::Up), ScreenOutcome::None);
    let Some(Screen::Spell(state)) = stack.top() else {
        panic!("spell");
    };
    assert_eq!(state.selected, 0);
    assert_eq!(stack.handle_input(ScreenInput::Up), ScreenOutcome::None);
    let Some(Screen::Spell(state)) = stack.top() else {
        panic!("spell");
    };
    assert_eq!(state.selected, 2);
    assert_eq!(
        stack.handle_input(ScreenInput::Digit(2)),
        ScreenOutcome::None
    );
    let Some(Screen::Spell(state)) = stack.top() else {
        panic!("spell");
    };
    assert_eq!(state.selected, 1);

    // Confirm/Yes request the selected spell cast; empty school has no action.
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::SpellAction(SpellScreenAction::CastSelected)
    );
    assert_eq!(
        stack.handle_input(ScreenInput::Yes),
        ScreenOutcome::SpellAction(SpellScreenAction::CastSelected)
    );
    let Some(Screen::Spell(state)) = stack.top_mut() else {
        panic!("spell");
    };
    state.set_row_count(0);
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::None
    );
    let Some(Screen::Spell(state)) = stack.top_mut() else {
        panic!("spell");
    };
    state.set_row_count(3);

    // Pointer hover/click hits the visible row column and Back label closes.
    let row = spell_row_rect(1);
    stack.pointer_move(row.x + 2.0, row.y + 2.0);
    let Some(Screen::Spell(state)) = stack.top() else {
        panic!("spell");
    };
    assert_eq!(state.hovered, Some(1));
    assert_eq!(
        stack.pointer_click(row.x + 2.0, row.y + 2.0),
        ScreenOutcome::SpellAction(SpellScreenAction::CastSelected)
    );
    let Some(Screen::Spell(state)) = stack.top() else {
        panic!("spell");
    };
    assert_eq!(state.selected, 1);
    assert_eq!(state.hovered, Some(1));
    assert_eq!(stack.pointer_click(1.0, 1.0), ScreenOutcome::None);
    assert_eq!(
        stack.pointer_click(SPELL_BACK_RECT.x + 2.0, SPELL_BACK_RECT.y + 2.0),
        ScreenOutcome::Closed
    );
    assert!(stack.is_empty());

    // Back input closes the screen.
    let mut state = SpellState::new(&panel);
    state.set_row_count(3);
    let mut stack = ScreenStack::new();
    stack.push(Screen::Spell(state));
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());
}

#[test]
fn spell_panel_request_is_one_shot_and_ui_action_casts_and_refreshes() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 762);
    spawn_target(&mut session, "TARGET", 500);

    // Script SpellPanel request is consumed exactly once.
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    let taken = session
        .take_spell_panel_request()
        .expect("first take returns panel");
    assert_eq!(taken.school, "Dreams");
    assert!(taken.active);
    assert_eq!(taken.request_count, 1);
    assert!(session.take_spell_panel_request().is_none());
    assert_eq!(
        session
            .presentation()
            .spell_panel
            .as_ref()
            .map(|panel| panel.active),
        Some(false)
    );

    let mut state = spell_state_from_session(&session, &taken);
    assert_eq!(state.row_count, 3);
    assert_eq!(state.selected, 0);

    // Cast Fire Bolt through the UI action path: exact mana drain + damage.
    state.select_index(1);
    let target_hp_before = character_hp(&session, "TARGET");
    assert!(!perform_spell_action(
        &mut session,
        &mut state,
        SpellScreenAction::CastSelected
    ));
    assert_eq!(player_mana(&session), 85);
    assert!(character_hp(&session, "TARGET") < target_hp_before);
    let status = state.status_line.clone().expect("cast status");
    assert!(status.contains("Cast "), "status = {status}");
    assert!(status.contains("act044"), "status = {status}");
    assert!(status.contains("15 mana"), "status = {status}");
    assert!(status.contains("100 -> 85"), "status = {status}");
    assert_eq!(state.status_name_key.as_deref(), Some("e_act044"));
    assert_eq!(state.status_name_fallback.as_deref(), Some("act044"));
    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.status_line.as_deref(), Some(status.as_str()));
    assert_eq!(view.status_name_key.as_deref(), Some("e_act044"));
    assert_eq!(view.status_name_fallback.as_deref(), Some("act044"));
    assert!(view.rows[1].enabled);
    assert!(view.rows.iter().all(|row| row.enabled));

    // Mana changes immediately update enabled flags in the view and sync.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.secondary[0] = 5;
    }
    sync_spell_state(&session, &mut state);
    assert_eq!(state.row_count, 3);
    let poor_view = spell_screen_view_from_session(&session, &state);
    assert!(poor_view.rows.iter().all(|row| !row.enabled));

    // Confirm on an unaffordable spell surfaces the error and keeps mana.
    assert!(!perform_spell_action(
        &mut session,
        &mut state,
        SpellScreenAction::CastSelected
    ));
    assert_eq!(player_mana(&session), 5);
    assert!(
        state
            .status_line
            .as_deref()
            .is_some_and(|line| line.starts_with("Spell failed:")),
        "status = {:?}",
        state.status_line
    );
    assert!(state.status_name_key.is_none());
    assert!(state.status_name_fallback.is_none());

    // Restore mana, cast Minor Heal on self (index 2): exact cost + heal clamp.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        player.secondary[0] = 100;
        player.set_hp(50);
    }
    sync_spell_state(&session, &mut state);
    let healed_view = spell_screen_view_from_session(&session, &state);
    assert!(healed_view.rows.iter().all(|row| row.enabled));
    state.select_index(2);
    assert!(!perform_spell_action(
        &mut session,
        &mut state,
        SpellScreenAction::CastSelected
    ));
    assert_eq!(player_mana(&session), 80);
    assert_eq!(character_hp(&session, "P"), 75);
    let heal_status = state.status_line.clone().expect("heal status");
    assert!(heal_status.contains("act077"), "status = {heal_status}");
    assert!(heal_status.contains("20 mana"), "status = {heal_status}");
    assert!(heal_status.contains("100 -> 80"), "status = {heal_status}");
    sync_spell_state(&session, &mut state);
    assert_eq!(state.row_count, 3);

    // Unknown/empty school labels do not panic: attuned schools fill only an
    // empty label, while a non-empty unknown label never falls back or casts.
    let blank = SpellState::new(&panel(""));
    let blank_view = spell_screen_view_from_session(&session, &blank);
    assert_eq!(blank_view.school, "Dreams");
    assert_eq!(blank_view.rows.len(), 3);

    let mut unknown_attuned = SpellState::new(&panel("Bogus"));
    sync_spell_state(&session, &mut unknown_attuned);
    assert_eq!(unknown_attuned.row_count, 0);
    let unknown_attuned_view = spell_screen_view_from_session(&session, &unknown_attuned);
    assert!(unknown_attuned_view.rows.is_empty());
    assert_eq!(
        unknown_attuned_view.status_line.as_deref(),
        Some("Unknown spell school 'Bogus'")
    );
    let mana_before = player_mana(&session);
    assert!(!perform_spell_action(
        &mut session,
        &mut unknown_attuned,
        SpellScreenAction::CastSelected
    ));
    assert_eq!(player_mana(&session), mana_before);
    assert_eq!(
        unknown_attuned.status_line.as_deref(),
        Some("Unknown spell school 'Bogus'")
    );

    let mut unattuned = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(763)
            .without_scripts(),
    )
    .expect("unattuned session");
    unattuned.load_map("demo").expect("load demo");
    assert!(unattuned.spellbook("P").attuned_schools.is_empty());
    let unknown_panel = panel("Bogus");
    let mut unknown = SpellState::new(&unknown_panel);
    sync_spell_state(&unattuned, &mut unknown);
    assert_eq!(unknown.row_count, 0);
    let unknown_view = spell_screen_view_from_session(&unattuned, &unknown);
    assert!(unknown_view.rows.is_empty());
    assert_eq!(
        unknown_view.status_line.as_deref(),
        Some("Unknown spell school 'Bogus'")
    );
    assert!(!perform_spell_action(
        &mut unattuned,
        &mut unknown,
        SpellScreenAction::CastSelected
    ));
    assert!(
        unknown
            .status_line
            .as_deref()
            .is_some_and(|line| line.contains("Unknown spell school 'Bogus'")),
        "status = {:?}",
        unknown.status_line
    );
}

fn many_spell_fixture() -> Fixture {
    let fixture = Fixture::new();
    let mut lines = vec![action_line(0, "apple", "eat", "#", 0, 1, "#", 0, 0, 0, "#")];
    for index in 0..7i32 {
        lines.push(action_line(
            290 + index,
            "#",
            &format!("act{:03}", 44 + index),
            "#",
            10 + index,
            1,
            "MSP_1LB1",
            364,
            8,
            1,
            "Dreams",
        ));
    }
    fixture.write_text("data/actions.dat", &lines.join("\r\n"));
    fixture
}

#[test]
fn spell_status_line_localizes_cast_name_and_keeps_raw_fallback() {
    let fixture = magic_fixture();
    let asset_dir = write_synthetic_ui_assets(&fixture);
    let mut session = magic_session(&fixture, 761);
    spawn_target(&mut session, "TARGET", 500);
    let panel = panel("Dreams");
    let mut state = spell_state_from_session(&session, &panel);
    let initial = spell_screen_view_from_session(&session, &state);
    let fire_index = initial
        .rows
        .iter()
        .position(|row| row.name == "e_act044")
        .expect("Fire Bolt row");
    state.select_index(fire_index);
    assert!(!perform_spell_action(
        &mut session,
        &mut state,
        SpellScreenAction::CastSelected
    ));
    assert_eq!(state.status_name_key.as_deref(), Some("e_act044"));
    assert_eq!(state.status_name_fallback.as_deref(), Some("act044"));
    let raw_status = state.status_line.clone().expect("raw status");
    assert!(raw_status.contains("act044"), "status = {raw_status}");

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &asset_dir).expect("load synthetic ui assets");
    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.status_name_key.as_deref(), Some("e_act044"));
    let resolved = resolved_spell_status_line(&assets, &view).expect("resolved cast status");
    assert!(resolved.contains("Fire Bolt"), "status = {resolved}");
    assert!(!resolved.contains("act044"), "status = {resolved}");
    assert!(resolved.contains("15 mana"), "status = {resolved}");
    assert!(resolved.contains("100 -> 85"), "status = {resolved}");
    let first = render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &view));
    assert_eq!(
        first,
        render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &view))
    );

    // Missing localizer entries keep the raw action label as fallback.
    let mut fallback_view = view.clone();
    fallback_view.status_line =
        Some("Cast act999 for 5 mana (10 -> 5): deterministic effect".to_owned());
    fallback_view.status_name_key = Some("e_missing_spell".to_owned());
    fallback_view.status_name_fallback = Some("act999".to_owned());
    let fallback = resolved_spell_status_line(&assets, &fallback_view).expect("fallback status");
    assert!(fallback.contains("act999"), "fallback = {fallback}");
    assert!(
        !fallback.contains("e_missing_spell"),
        "fallback = {fallback}"
    );

    // Failed casts clear name keys and show the error message unchanged.
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .secondary[0] = 0;
    assert!(!perform_spell_action(
        &mut session,
        &mut state,
        SpellScreenAction::CastSelected
    ));
    assert!(state.status_name_key.is_none());
    assert!(state.status_name_fallback.is_none());
    let error_view = spell_screen_view_from_session(&session, &state);
    let error_line = error_view.status_line.clone().expect("error status");
    assert!(
        error_line.starts_with("Spell failed:"),
        "error = {error_line}"
    );
    assert_eq!(
        resolved_spell_status_line(&assets, &error_view).as_deref(),
        Some(error_line.as_str())
    );

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}

#[test]
fn spell_selection_scrolls_to_keep_rows_visible_beyond_five_entries() {
    let fixture = many_spell_fixture();
    let session = magic_session(&fixture, 764);
    let panel = panel("Dreams");
    let mut state = spell_state_from_session(&session, &panel);
    assert_eq!(state.row_count, 7);
    assert!(state.row_count > SPELL_VISIBLE_ROWS);
    assert_eq!(state.selected, 0);
    assert_eq!(state.scroll_top, 0);

    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.rows.len(), SPELL_VISIBLE_ROWS);
    assert!(view.rows[0].selected);
    assert_eq!(view.rows[0].action_id, 290);

    for _ in 0..SPELL_VISIBLE_ROWS {
        state.move_selection(1);
    }
    assert_eq!(state.selected, SPELL_VISIBLE_ROWS);
    assert_eq!(state.scroll_top, 1);
    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.rows.len(), SPELL_VISIBLE_ROWS);
    assert_eq!(
        view.rows
            .iter()
            .filter(|row| row.selected)
            .map(|row| row.action_id)
            .collect::<Vec<_>>(),
        [295]
    );
    assert!(view.rows.last().expect("last visible").selected);

    state.move_selection(1);
    assert_eq!(state.selected, 6);
    assert_eq!(state.scroll_top, 2);
    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.rows.len(), SPELL_VISIBLE_ROWS);
    assert_eq!(view.rows.last().expect("last visible").action_id, 296);
    assert!(view.rows.last().expect("last visible").selected);

    // Wrapping returns to the top/bottom and adjusts the visible window.
    state.move_selection(1);
    assert_eq!(state.selected, 0);
    assert_eq!(state.scroll_top, 0);
    state.move_selection(-1);
    assert_eq!(state.selected, 6);
    assert_eq!(state.scroll_top, 2);

    // Pointer rows map through scroll_top.
    let row = spell_row_rect(1);
    state.pointer_move(row.x + 2.0, row.y + 2.0);
    assert_eq!(state.hovered, Some(3));
    assert_eq!(
        state.pointer_click(row.x + 2.0, row.y + 2.0),
        Some(SpellScreenAction::CastSelected)
    );
    assert_eq!(state.selected, 3);
    let view = spell_screen_view_from_session(&session, &state);
    assert!(
        view.rows
            .iter()
            .any(|row| row.selected && row.action_id == 293)
    );

    // Shrinking the catalog clamps selection and scroll window.
    state.set_row_count(2);
    assert_eq!(state.selected, 1);
    assert_eq!(state.scroll_top, 0);
}

#[test]
fn click_destination_survives_slow_status_delay_but_clears_on_block() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 765);
    session
        .item_effects_mut()
        .apply_status("P", "slow", 0.5, 100_000);
    assert!(session.status_move_multiplier("P") < 1.0);

    let mut destination = Some([64.0, 64.0]);
    let mut run = true;
    // Tick 0 (even) moves; destination remains active.
    assert_eq!(
        advance_click_destination(&mut session, "P", (-8, 0), &mut destination, &mut run),
        ClickMoveStep::Moved
    );
    assert_eq!(destination, Some([64.0, 64.0]));
    assert!(run);

    // Tick 1 (odd) is skipped by slow status: keep destination and run flag.
    session.tick();
    assert_eq!(
        advance_click_destination(&mut session, "P", (-8, 0), &mut destination, &mut run),
        ClickMoveStep::Delayed
    );
    assert_eq!(
        destination,
        Some([64.0, 64.0]),
        "slow status delay must not abort click-to-move"
    );
    assert!(run, "slow status delay must keep click_run");

    // Tick 2 (even) hits an unwalkable/out-of-map target: real block clears.
    session.tick();
    assert_eq!(
        advance_click_destination(&mut session, "P", (0, 100_000), &mut destination, &mut run),
        ClickMoveStep::Blocked
    );
    assert_eq!(
        destination, None,
        "blocked collision clears click destination"
    );
    assert!(!run, "blocked collision clears click_run");
}

#[test]
fn spell_panel_poll_lifecycle_is_one_shot_and_suppressed_by_modal_states() {
    let fixture = magic_fixture();
    let mut session = magic_session(&fixture, 766);
    let mut screens = ScreenStack::new();

    // No pending request does nothing.
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert!(screens.is_empty());

    // Not in game: consume and discard the request, no screen opens.
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        false,
        &mut screens
    ));
    assert!(screens.is_empty());
    assert!(session.take_spell_panel_request().is_none());
    assert_eq!(
        session
            .presentation()
            .spell_panel
            .as_ref()
            .map(|panel| panel.active),
        Some(false)
    );

    // Existing modal screen suppresses and consumes; closing the modal does not
    // reopen the consumed request.
    screens.push(Screen::Message(MessageState::new("Modal", "blocking")));
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert_eq!(screens.len(), 1);
    assert!(matches!(screens.top(), Some(Screen::Message(_))));
    assert!(session.take_spell_panel_request().is_none());
    screens.pop();
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert!(screens.is_empty());

    // In game with an empty stack opens once; repeated polls/ticks do not reopen.
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    assert!(poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert_eq!(screens.len(), 1);
    let Some(Screen::Spell(state)) = screens.top() else {
        panic!("spell screen");
    };
    assert_eq!(state.school, "Dreams");
    assert_eq!(state.row_count, 3);
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    session.tick();
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert_eq!(screens.len(), 1);

    // Game-over modal suppresses a pending request and consumes it.
    screens.pop();
    screens.push(Screen::GameOver(GameOverState::new(
        GameOverReason::ScriptGameOver,
    )));
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert_eq!(screens.len(), 1);
    assert!(session.take_spell_panel_request().is_none());
    screens.pop();

    // A map load resets unopened presentation requests; a later request opens.
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    session.load_map("demo").expect("reset map");
    assert!(!poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert!(screens.is_empty());
    session
        .execute_action("SpellPanel", &["Dreams"])
        .expect("SpellPanel");
    assert!(poll_spell_panel_request_into_stack(
        &mut session,
        true,
        &mut screens
    ));
    assert_eq!(screens.len(), 1);
}
