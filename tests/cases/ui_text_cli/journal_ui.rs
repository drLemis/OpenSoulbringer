//! Focused tests for issue #81 live journal state, original `qst` layout
//! contracts, body scrolling, completed strike-through, and determinism.

use std::fs;
use std::path::PathBuf;

use crate::common::{Fixture, build_test_font, utf16le_bom};
use opensoulbringer::app::screens::{
    JournalLayout, JournalState, Screen, ScreenInput, ScreenOutcome, ScreenStack,
    journal_view_from_session, sync_journal_state,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    JOURNAL_VANILLA_BACK_RECT, OVERLAY_CLOSE_RECT, PAGE_FILE_BYTES, PALETTE_BYTES, TextUiAssets,
    draw_journal_screen, journal_body_scroll_limit, journal_entry_rect, journal_vanilla_entry_rect,
};

fn session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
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
    let panel = "e_pan197 \"Replace save game?\"\r\n";
    fs::write(lang_dir.join("e_panel.uni"), utf16le_bom(panel)).expect("write panel");
    fs::write(
        lang_dir.join("e_qltext.uni"),
        utf16le_bom(
            "e_qlt001 \"Drive Off Brigand\"\r\ne_qlb001 \"The Ferryman asked me to drive off the brigand.\"\r\n",
        ),
    )
    .expect("write quest text");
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

fn add_quest(session: &mut GameSession, id: &str, title: &str, body: &str) {
    session
        .execute_action("QLAdd", &[id, title, body])
        .expect("QLAdd");
}

#[test]
fn journal_state_selection_body_scroll_sync_and_layout_hit_testing() {
    let mut state = JournalState::new(20);
    assert_eq!(state.selected, 0);
    assert_eq!(state.scroll_top, 0);
    assert_eq!(state.body_scroll, 0);
    assert_eq!(state.layout, JournalLayout::Fallback);

    // Body scrolling clamps both directions against the measured limit.
    state.set_body_max_scroll(10);
    state.scroll_body(3);
    assert_eq!(state.body_scroll, 3);
    state.scroll_body(100);
    assert_eq!(state.body_scroll, 10);
    state.scroll_body(-1);
    assert_eq!(state.body_scroll, 9);
    state.set_body_scroll(99);
    assert_eq!(state.body_scroll, 10);
    state.set_body_scroll(2);
    assert_eq!(state.body_scroll, 2);
    state.set_body_max_scroll(4);
    assert_eq!(state.body_scroll, 2);
    state.set_body_max_scroll(1);
    assert_eq!(state.body_scroll, 1);

    // Selection changes reset body scroll and keep the row visible.
    state.set_body_max_scroll(12);
    state.set_body_scroll(7);
    state.move_selection(1);
    assert_eq!(state.selected, 1);
    assert_eq!(state.body_scroll, 0);
    assert_eq!(state.scroll_top, 0);
    state.set_body_scroll(5);
    state.select_index(18);
    assert_eq!(state.selected, 18);
    assert_eq!(state.scroll_top, 5);
    assert_eq!(state.body_scroll, 0);

    // Shrinking the live log clamps selection, window, hover, and body scroll.
    state.set_body_scroll(9);
    state.hovered = Some(19);
    state.sync_entry_count(3);
    assert_eq!(state.entry_count, 3);
    assert_eq!(state.selected, 2);
    assert_eq!(state.scroll_top, 0);
    assert_eq!(state.hovered, None);
    assert_eq!(state.body_scroll, 0);
    state.hovered = Some(1);
    state.set_body_scroll(8);
    state.sync_entry_count(3);
    assert_eq!(state.hovered, Some(1));
    assert_eq!(state.body_scroll, 8);
    state.sync_entry_count(0);
    assert_eq!(state.selected, 0);
    assert_eq!(state.scroll_top, 0);
    assert_eq!(state.hovered, None);
    assert_eq!(state.body_scroll, 0);

    // Fallback layout hit-tests the documented fallback rows and close box.
    let mut fallback = JournalState::new(3);
    let row = journal_entry_rect(1);
    fallback.pointer_move(row.x + 2.0, row.y + 2.0);
    assert_eq!(fallback.hovered, Some(1));
    fallback.set_body_max_scroll(6);
    fallback.set_body_scroll(4);
    assert_eq!(fallback.body_scroll, 4);
    fallback.pointer_click(row.x + 2.0, row.y + 2.0);
    assert_eq!(fallback.selected, 1);
    assert_eq!(fallback.hovered, Some(1));
    assert_eq!(fallback.body_scroll, 0);
    let close = OVERLAY_CLOSE_RECT;
    assert!(fallback.pointer_back(close.x + 1.0, close.y + 1.0));

    // Vanilla layout hit-tests the original qst content-field rows/back label.
    let mut vanilla = JournalState {
        layout: JournalLayout::Vanilla,
        ..JournalState::new(3)
    };
    let vanilla_row = journal_vanilla_entry_rect(2);
    vanilla.pointer_move(vanilla_row.x + 2.0, vanilla_row.y + 2.0);
    assert_eq!(vanilla.hovered, Some(2));
    vanilla.set_body_scroll(3);
    vanilla.pointer_click(vanilla_row.x + 2.0, vanilla_row.y + 2.0);
    assert_eq!(vanilla.selected, 2);
    assert_eq!(vanilla.hovered, Some(2));
    assert_eq!(vanilla.body_scroll, 0);
    assert!(vanilla.pointer_back(
        JOURNAL_VANILLA_BACK_RECT.x + 2.0,
        JOURNAL_VANILLA_BACK_RECT.y + 2.0
    ));
    assert!(!vanilla.pointer_back(
        OVERLAY_CLOSE_RECT.x + 1.0,
        OVERLAY_CLOSE_RECT.bottom() - 1.0
    ));

    // ScreenStack keyboard: Left/Right scroll one line, Toggle pages, selection
    // changes reset scroll, Back closes.
    let mut state = JournalState::new(3);
    state.set_body_max_scroll(6);
    let mut stack = ScreenStack::new();
    stack.push(Screen::Journal(state));
    assert_eq!(stack.handle_input(ScreenInput::Right), ScreenOutcome::None);
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.body_scroll, 1);
    assert_eq!(stack.handle_input(ScreenInput::Right), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Left), ScreenOutcome::None);
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.body_scroll, 1);
    for _ in 0..5 {
        stack.handle_input(ScreenInput::Left);
    }
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.body_scroll, 0);
    assert_eq!(stack.handle_input(ScreenInput::Toggle), ScreenOutcome::None);
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.body_scroll, 4);
    assert_eq!(stack.handle_input(ScreenInput::Down), ScreenOutcome::None);
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.selected, 1);
    assert_eq!(state.body_scroll, 0);

    // Pointer click on a vanilla row selects it; vanilla Back closes the stack.
    let Some(Screen::Journal(state)) = stack.top_mut() else {
        panic!("journal");
    };
    state.set_layout(JournalLayout::Vanilla);
    let row = journal_vanilla_entry_rect(1);
    assert_eq!(
        stack.pointer_click(row.x + 2.0, row.y + 2.0),
        ScreenOutcome::None
    );
    let Some(Screen::Journal(state)) = stack.top() else {
        panic!("journal");
    };
    assert_eq!(state.selected, 1);
    assert_eq!(state.hovered, Some(1));
    assert_eq!(
        stack.pointer_click(
            JOURNAL_VANILLA_BACK_RECT.x + 2.0,
            JOURNAL_VANILLA_BACK_RECT.y + 2.0
        ),
        ScreenOutcome::Closed
    );
    assert!(stack.is_empty());
}

#[test]
fn journal_view_reflects_live_quest_updates_counts_and_shrinking_log() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 81);
    add_quest(&mut session, "ql001", "e_qlt001", "e_qlb001");
    add_quest(
        &mut session,
        "ql002",
        "Second Quest",
        "A second journal body.",
    );
    assert_eq!(session.quest_log().entries()[0].field_b, 0);

    let mut state = JournalState::new(session.quest_log().len());
    sync_journal_state(&session, &mut state);
    let view = journal_view_from_session(&session, &state);
    assert_eq!(view.title, "Journal");
    assert_eq!(view.entries.len(), 2);
    assert!(view.entries[0].selected);
    assert!(!view.entries[0].completed);
    assert!(!view.body_completed);
    assert_eq!(view.body_title, "e_qlt001");
    assert_eq!(view.body, "e_qlb001");
    assert_eq!(view.body_scroll, 0);
    assert_eq!(
        view.subtitle,
        "area: demo  entries: 2  active: 2  completed: 0"
    );

    // QLAdd with an existing id updates title/body live without reopening.
    session
        .execute_action(
            "QLAdd",
            &["ql001", "e_qlt001", "Updated live journal body."],
        )
        .expect("QLAdd update");
    let view = journal_view_from_session(&session, &state);
    assert_eq!(view.entries.len(), 2);
    assert_eq!(view.body, "Updated live journal body.");
    assert_eq!(
        view.subtitle,
        "area: demo  entries: 2  active: 2  completed: 0"
    );

    // QLRemove marks the entry completed; both row and detail carry the flag.
    session
        .execute_action("QLRemove", &["ql001"])
        .expect("QLRemove");
    let view = journal_view_from_session(&session, &state);
    assert!(view.entries[0].completed);
    assert!(view.body_completed);
    assert_eq!(
        view.subtitle,
        "area: demo  entries: 2  active: 1  completed: 1"
    );

    // Selection changes reset body scroll and show the other entry body.
    state.set_body_scroll(3);
    state.move_selection(1);
    assert_eq!(state.body_scroll, 0);
    let view = journal_view_from_session(&session, &state);
    assert_eq!(view.body_title, "Second Quest");
    assert_eq!(view.body, "A second journal body.");
    assert!(!view.body_completed);
    assert!(view.entries[1].selected);

    // QLDelete shrinks the log; syncing clamps stale selection and counts.
    session
        .execute_action("QLDelete", &["ql002"])
        .expect("QLDelete");
    sync_journal_state(&session, &mut state);
    assert_eq!(state.entry_count, 1);
    assert_eq!(state.selected, 0);
    let view = journal_view_from_session(&session, &state);
    assert_eq!(view.entries.len(), 1);
    assert!(view.entries[0].completed);
    assert_eq!(
        view.subtitle,
        "area: demo  entries: 1  active: 0  completed: 1"
    );

    session
        .execute_action("QLDelete", &["ql001"])
        .expect("QLDelete last");
    sync_journal_state(&session, &mut state);
    assert_eq!(state.entry_count, 0);
    assert_eq!(state.selected, 0);
    assert_eq!(state.scroll_top, 0);
    assert_eq!(state.body_scroll, 0);
    let view = journal_view_from_session(&session, &state);
    assert!(view.entries.is_empty());
    assert!(view.body_title.is_empty());
    assert!(view.body.is_empty());
    assert!(!view.body_completed);
    assert_eq!(
        view.subtitle,
        "area: demo  entries: 0  active: 0  completed: 0"
    );
}

#[test]
fn journal_rendering_completed_strike_and_body_scrolling_are_deterministic() {
    let fixture = Fixture::new();
    let asset_dir = write_synthetic_ui_assets(&fixture);
    let mut session = session(&fixture, 82);
    let long_body = "journal body long text ".repeat(300);
    let long_completed_body = format!("Completed: {long_body}");
    add_quest(&mut session, "ql001", "Active Quest", "Short active body.");
    add_quest(&mut session, "ql002", "e_qlt001", &long_completed_body);
    session
        .execute_action("QLRemove", &["ql002"])
        .expect("QLRemove");
    assert!(session.quest_log().entries()[1].is_completed());

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &asset_dir).expect("load synthetic ui assets");
    assert_eq!(
        assets
            .tile_background(
                &mut renderer,
                opensoulbringer::text::TileBackground::Journal
            )
            .expect("journal tile lookup"),
        None,
        "synthetic assets exercise the fallback journal layout"
    );

    // Active entry frame is deterministic and differs from the completed entry.
    let active_state = JournalState::new(session.quest_log().len());
    let active_view = journal_view_from_session(&session, &active_state);
    let active_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &active_view)
    });
    assert_eq!(
        active_frame,
        render_frame(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &active_view)
        })
    );
    assert_eq!(
        journal_body_scroll_limit(&assets, JournalLayout::Fallback, &active_view),
        0
    );

    // Completed long entry wraps beyond the body rect and scrolls.
    let mut state = JournalState::new(session.quest_log().len());
    state.select_index(1);
    sync_journal_state(&session, &mut state);
    let view = journal_view_from_session(&session, &state);
    assert!(view.body_completed);
    assert!(view.entries[1].completed);
    let limit = journal_body_scroll_limit(&assets, JournalLayout::Fallback, &view);
    assert!(limit > 4, "long body should scroll, limit={limit}");
    state.set_body_max_scroll(limit);
    assert_eq!(state.body_max_scroll, limit);

    // Completed detail/row visuals differ from the same view with flags off.
    let top_frame = render_frame(&mut renderer, |r| draw_journal_screen(r, &assets, &view));
    assert_eq!(
        top_frame,
        render_frame(&mut renderer, |r| draw_journal_screen(r, &assets, &view))
    );
    let mut uncompleted = view.clone();
    uncompleted.body_completed = false;
    for row in &mut uncompleted.entries {
        row.completed = false;
    }
    let uncompleted_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &uncompleted)
    });
    assert_ne!(
        top_frame, uncompleted_frame,
        "completed row/detail strike-through must visibly change the frame"
    );
    assert_eq!(
        uncompleted_frame,
        render_frame(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &uncompleted)
        })
    );

    // Scrolling changes the rendered slice; clamping reaches identical frames.
    state.scroll_body(2);
    let scrolled_view = journal_view_from_session(&session, &state);
    assert_eq!(scrolled_view.body_scroll, 2);
    let scrolled_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &scrolled_view)
    });
    assert_ne!(top_frame, scrolled_frame);
    assert_eq!(
        scrolled_frame,
        render_frame(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &scrolled_view)
        })
    );

    state.scroll_body(10_000);
    assert_eq!(state.body_scroll, limit);
    let bottom_view = journal_view_from_session(&session, &state);
    assert_eq!(bottom_view.body_scroll, limit);
    let bottom_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &bottom_view)
    });
    assert_ne!(scrolled_frame, bottom_frame);

    // Direct view scroll beyond the limit clamps inside rendering too.
    let mut over = bottom_view.clone();
    over.body_scroll = limit + 50;
    let over_frame = render_frame(&mut renderer, |r| draw_journal_screen(r, &assets, &over));
    assert_eq!(over_frame, bottom_frame);

    // Selection change resets state scroll; shrinking the log clamps state.
    state.move_selection(1);
    assert_eq!(state.selected, 0);
    assert_eq!(state.body_scroll, 0);
    session
        .execute_action("QLDelete", &["ql002"])
        .expect("QLDelete completed");
    sync_journal_state(&session, &mut state);
    assert_eq!(state.entry_count, 1);
    assert_eq!(state.selected, 0);
    assert_eq!(state.body_scroll, 0);
    assert_eq!(state.body_max_scroll, limit);
    // Re-measuring after deletion clamps the cached limit to the new short body.
    let shrunk_view = journal_view_from_session(&session, &state);
    let shrunk_limit = journal_body_scroll_limit(&assets, JournalLayout::Fallback, &shrunk_view);
    assert_eq!(shrunk_limit, 0);
    state.set_body_max_scroll(shrunk_limit);
    state.set_body_scroll(0);
    assert_eq!(state.body_max_scroll, 0);

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
