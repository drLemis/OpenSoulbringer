//! Debug console state and text overlay tests (GitHub issue #129).
//!
//! Uses only synthetic fixtures, sessions, fonts, and palettes.

use std::fs;
use std::path::PathBuf;

use crate::common::{Fixture, build_test_font, utf16le_bom};
use opensoulbringer::app::console::{
    CONSOLE_MAX_HISTORY, CONSOLE_MAX_INPUT_CHARS, CONSOLE_MAX_OUTPUT_LINES, DebugConsoleState,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    CONSOLE_VISIBLE_LINES, ConsoleScreenView, PAGE_FILE_BYTES, PALETTE_BYTES, TextUiAssets,
    draw_console_overlay,
};
use winit::keyboard::KeyCode;

// -------------------------------------------------------------------------
// Fixtures and helpers
// -------------------------------------------------------------------------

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

fn press(
    console: &mut DebugConsoleState,
    session: &mut GameSession,
    code: KeyCode,
    text: Option<&str>,
    repeat: bool,
) -> bool {
    console.handle_key(code, text, repeat, session)
}

fn type_text(console: &mut DebugConsoleState, session: &mut GameSession, text: &str) {
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let encoded = ch.encode_utf8(&mut buf);
        assert!(press(console, session, KeyCode::KeyA, Some(encoded), false));
    }
}

fn submit(console: &mut DebugConsoleState, session: &mut GameSession, command: &str) {
    type_text(console, session, command);
    assert!(press(console, session, KeyCode::Enter, None, false));
}

fn write_synthetic_ui_assets(fixture: &Fixture, relative: &str, include_fonts: bool) -> PathBuf {
    let dir = fixture.path(relative);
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
    if include_fonts {
        let font = build_test_font();
        for name in [
            "5pxy.fnt", "5pxb.fnt", "5pxx.fnt", "phil.fnt", "magc.fnt", "hbut.fnt",
        ] {
            fs::write(dir.join(name), &font).expect("write font");
        }
        let lang_dir = dir.join("lang").join("english");
        fs::create_dir_all(&lang_dir).expect("create lang dir");
        fs::write(
            lang_dir.join("e_panel.uni"),
            utf16le_bom("e_opt0ng \"New Game\"\r\n"),
        )
        .expect("write panel strings");
    }
    dir
}

fn render_console(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &ConsoleScreenView,
) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw_console_overlay(renderer, assets, view).expect("draw console overlay");
    renderer.end_frame().expect("end frame")
}

fn frame_is_non_empty(frame: &RgbaFrame) -> bool {
    frame.pixels().iter().any(|&byte| byte != 0)
}

// -------------------------------------------------------------------------
// State machine
// -------------------------------------------------------------------------

#[test]
fn closed_console_ignores_keys_and_backquote_opens_paused() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 201);
    let mut console = DebugConsoleState::new();
    assert!(!console.is_open());
    assert!(!console.is_paused());
    let closed_view = console.view();
    assert!(closed_view.lines.is_empty());
    assert_eq!(closed_view.input, "");
    assert!(!closed_view.paused);
    assert_eq!(closed_view.scroll, 0);
    assert_eq!(closed_view.max_scroll, 0);
    assert_eq!(closed_view.hidden_above, 0);
    assert_eq!(console.take_step_request(), None);

    // Closed: ordinary keys are not consumed and do not open the console.
    assert!(!press(
        &mut console,
        &mut session,
        KeyCode::KeyA,
        Some("a"),
        false
    ));
    assert!(!press(
        &mut console,
        &mut session,
        KeyCode::Escape,
        None,
        false
    ));
    // Repeated Backquote while closed does not open.
    assert!(!press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        true
    ));
    assert!(!console.is_open());
    assert_eq!(console.view().input, "");
    // Closed ignored keys leave the view unchanged with no side effects.
    assert_eq!(console.view(), closed_view);
    assert_eq!(console.take_step_request(), None);

    // Non-repeat Backquote opens and pauses.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    assert!(console.is_open());
    assert!(console.is_paused());
    assert!(console.view().paused);
    // The opening backquote character is not inserted as input text.
    assert_eq!(console.view().input, "");

    // Open: every key is consumed, including repeats that do nothing.
    assert!(press(&mut console, &mut session, KeyCode::F1, None, false));
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        true
    ));
    assert!(console.is_open());

    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    assert!(!console.is_open());
    assert!(!console.is_paused());
    assert!(!console.view().paused);

    // Escape closes and clears the paused flag; reopening starts paused.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    type_text(&mut console, &mut session, "abc");
    assert_eq!(console.view().input, "abc");
    // Repeated Escape while open is consumed but does not close or edit input.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Escape,
        None,
        true
    ));
    assert!(console.is_open());
    assert!(console.is_paused());
    assert_eq!(console.view().input, "abc");
    // Non-repeat Escape closes and resets paused/input.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Escape,
        None,
        false
    ));
    assert!(!console.is_open());
    assert!(!console.is_paused());
    assert_eq!(console.view().input, "");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    assert!(console.is_open());
    assert!(console.is_paused());
    assert_eq!(console.view().input, "");

    // Public open/close helpers follow the same pause/reset contract.
    console.close();
    assert!(!console.is_open());
    assert!(!console.is_paused());
    console.open();
    assert!(console.is_open());
    assert!(console.is_paused());
}

#[test]
fn typing_filters_controls_caps_input_and_submits_commands() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 202);
    let mut console = DebugConsoleState::new();
    press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false,
    );

    // Printable typing, repeat Backspace, and printable space insertion.
    type_text(&mut console, &mut session, "he");
    assert_eq!(console.view().input, "he");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backspace,
        None,
        true
    ));
    assert_eq!(console.view().input, "h");
    type_text(&mut console, &mut session, "elp");
    assert_eq!(console.view().input, "help");

    // Control characters and non-ASCII text are filtered from event text.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::KeyA,
        Some("\u{8}\t\u{7f}\r\né"),
        false
    ));
    assert_eq!(console.view().input, "help");
    // All printable ASCII 0x20..=0x7e is accepted, including punctuation.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::KeyA,
        Some(" !~"),
        false
    ));
    assert_eq!(console.view().input, "help !~");
    for _ in 0..3 {
        assert!(press(
            &mut console,
            &mut session,
            KeyCode::Backspace,
            None,
            false
        ));
    }
    assert_eq!(console.view().input, "help");

    // Enter repeat does not submit.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Enter,
        None,
        true
    ));
    assert_eq!(console.view().input, "help");
    assert!(console.view().lines.is_empty());

    // NumpadEnter submits: echo line followed by backend `help` output.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::NumpadEnter,
        None,
        false
    ));
    assert_eq!(console.view().input, "");
    // Scroll to the oldest output and verify the echo precedes help output.
    while console.view().hidden_above > 0 {
        press(&mut console, &mut session, KeyCode::PageUp, None, false);
    }
    let top = console.view();
    assert_eq!(top.lines.first().map(String::as_str), Some("> help"));
    assert!(top.lines.len() >= 2, "help must return output lines");
    assert!(
        top.lines
            .iter()
            .skip(1)
            .all(|line| !line.starts_with("error:")),
        "help must not fail: {:?}",
        top.lines
    );
    let total_lines = top.max_scroll + top.lines.len();

    // Input cap.
    let long_input = "A".repeat(CONSOLE_MAX_INPUT_CHARS + 25);
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::KeyA,
        Some(&long_input),
        false
    ));
    assert_eq!(console.view().input.len(), CONSOLE_MAX_INPUT_CHARS);
    assert_eq!(console.view().input, "A".repeat(CONSOLE_MAX_INPUT_CHARS));

    // Close retains output/history but clears partial input and scroll.
    console.close();
    assert_eq!(console.view().input, "");
    assert_eq!(console.view().scroll, 0);
    assert_eq!(
        console.view().max_scroll + console.view().lines.len(),
        total_lines
    );
    console.open();
    assert!(console.is_paused());
    assert_eq!(console.view().input, "");
    assert_eq!(console.view().scroll, 0);
    assert_eq!(
        console.view().max_scroll + console.view().lines.len(),
        total_lines
    );

    // Empty and whitespace-only submits produce no output or history entry.
    let before_lines = console.view().lines.clone();
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Enter,
        None,
        false
    ));
    assert_eq!(console.view().lines, before_lines);
    type_text(&mut console, &mut session, "   ");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Enter,
        None,
        false
    ));
    assert_eq!(console.view().lines, before_lines);
    assert_eq!(console.view().input, "");

    // Unknown commands preserve backend `error: ` lines after the echo.
    submit(&mut console, &mut session, "definitely_not_a_command_xyz");
    let lines = console.view().lines;
    assert_eq!(lines[lines.len() - 2], "> definitely_not_a_command_xyz");
    assert!(
        lines[lines.len() - 1].starts_with("error: "),
        "expected backend error line, got {:?}",
        lines.last()
    );

    // Surrounding whitespace is trimmed before dispatch and echo.
    let mut trimmed_console = DebugConsoleState::new();
    trimmed_console.open();
    submit(&mut trimmed_console, &mut session, "  history  ");
    assert_eq!(trimmed_console.view().lines, vec!["> history".to_owned()]);
}

#[test]
fn history_navigation_and_local_history_command_are_deterministic() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 203);
    let mut console = DebugConsoleState::new();
    console.open();

    submit(&mut console, &mut session, "history 1");
    submit(&mut console, &mut session, "history 2");
    let view = console.view();
    assert_eq!(
        view.lines.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["> history 1", "> history 2", "1  history 1"]
    );

    // Up walks back through history and clamps at the oldest entry.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowUp,
        None,
        false
    ));
    assert_eq!(console.view().input, "history 2");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowUp,
        None,
        false
    ));
    assert_eq!(console.view().input, "history 1");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowUp,
        None,
        false
    ));
    assert_eq!(console.view().input, "history 1");
    // Down walks forward and clears the input past the newest entry.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowDown,
        None,
        false
    ));
    assert_eq!(console.view().input, "history 2");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowDown,
        None,
        false
    ));
    assert_eq!(console.view().input, "");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowDown,
        None,
        false
    ));
    assert_eq!(console.view().input, "");

    // Repeated arrow keys do not navigate history.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::ArrowUp,
        None,
        true
    ));
    assert_eq!(console.view().input, "");

    // Local `history` lists prior entries numbered from 1 and excludes itself.
    submit(&mut console, &mut session, "history");
    let lines = console.view().lines;
    assert_eq!(
        lines[lines.len() - 3..]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["> history", "1  history 1", "2  history 2"]
    );

    // Explicit count lists only the most recent entries.
    submit(&mut console, &mut session, "history 1");
    let lines = console.view().lines;
    assert_eq!(lines[lines.len() - 2], "> history 1");
    assert_eq!(lines[lines.len() - 1], "3  history");
    submit(&mut console, &mut session, "history 2");
    let lines = console.view().lines;
    assert_eq!(lines[lines.len() - 3], "> history 2");
    assert_eq!(lines[lines.len() - 2], "3  history");
    assert_eq!(lines[lines.len() - 1], "4  history 1");

    // Count 0 lists no entries.
    let before_len = console.view().lines.len();
    submit(&mut console, &mut session, "history 0");
    let lines = console.view().lines;
    assert_eq!(lines.last().map(String::as_str), Some("> history 0"));
    assert!(lines.len() <= before_len);

    // Quoted arguments use the same double-quote tokenization as session
    // commands: `history "3"` lists the last three prior entries.
    submit(&mut console, &mut session, "history \"3\"");
    let lines = console.view().lines;
    assert_eq!(
        lines[lines.len() - 4..]
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec![
            "> history \"3\"",
            "4  history 1",
            "5  history 2",
            "6  history 0"
        ]
    );
    submit(&mut console, &mut session, "history \"0\"");
    let lines = console.view().lines;
    assert_eq!(lines.last().map(String::as_str), Some("> history \"0\""));
    assert!(lines.len() <= before_len);
    submit(&mut console, &mut session, "\"HISTORY\" \"1\"");
    let lines = console.view().lines;
    assert_eq!(lines[lines.len() - 2], "> \"HISTORY\" \"1\"");
    assert_eq!(lines[lines.len() - 1], "8  history \"0\"");

    // Invalid argument counts report the usage error locally, including
    // unterminated quotes after a quoted `history` first token.
    for bad in [
        "history nope",
        "history 1 2",
        "history \"1",
        "\"history\" \"1",
        "\"history",
        "history \"1\" 2",
        "history '1'",
        "history \"\"",
        "history -1",
    ] {
        submit(&mut console, &mut session, bad);
        let lines = console.view().lines;
        assert_eq!(lines[lines.len() - 2], format!("> {bad}"));
        assert_eq!(lines[lines.len() - 1], "error: usage: history [count]");
    }

    // First token matching is case-insensitive.
    submit(&mut console, &mut session, "HISTORY 1");
    let lines = console.view().lines;
    assert_eq!(lines[lines.len() - 2], "> HISTORY 1");
    assert!(
        lines[lines.len() - 1].contains("history -1"),
        "uppercase HISTORY must execute locally: {:?}",
        lines.last()
    );

    // Consecutive duplicate commands collapse into one history entry.
    let mut deduped = DebugConsoleState::new();
    deduped.open();
    submit(&mut deduped, &mut session, "history 1");
    submit(&mut deduped, &mut session, "history 1");
    submit(&mut deduped, &mut session, "history 5");
    let lines = deduped.view().lines;
    assert_eq!(lines[lines.len() - 2], "> history 5");
    assert_eq!(lines[lines.len() - 1], "1  history 1");
}

#[test]
fn scroll_clamps_output_cap_and_clear_reset_console() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 204);
    let mut console = DebugConsoleState::new();
    console.open();

    // Build a long local-only history and exceed the output line cap.
    for index in 0..110 {
        let command = if index % 2 == 0 {
            "history 1"
        } else {
            "history 2"
        };
        submit(&mut console, &mut session, command);
    }
    // The retained history is capped at CONSOLE_MAX_HISTORY entries.
    submit(&mut console, &mut session, "history 500");
    let bottom = console.view();
    assert_eq!(bottom.scroll, 0);
    assert!(bottom.max_scroll > 0);
    assert!(bottom.hidden_above > 0);
    assert_eq!(bottom.lines.len(), CONSOLE_VISIBLE_LINES);
    assert_eq!(
        bottom.lines.last().map(String::as_str),
        Some("100  history 2")
    );
    assert_eq!(
        bottom.footer,
        "Enter run  PgUp/PgDn scroll  Up/Down history  ~/Esc close"
    );

    // PageUp moves toward older lines, clamps at max_scroll, and PageDown
    // returns to the bottom.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::PageUp,
        None,
        false
    ));
    let scrolled = console.view();
    assert_eq!(scrolled.scroll, CONSOLE_VISIBLE_LINES);
    assert_ne!(scrolled.lines, bottom.lines);
    for _ in 0..60 {
        press(&mut console, &mut session, KeyCode::PageUp, None, true);
    }
    let top = console.view();
    assert_eq!(top.scroll, top.max_scroll);
    assert_eq!(top.hidden_above, 0);
    assert_eq!(top.lines.first().map(String::as_str), Some("> history 1"));
    assert_eq!(top.lines.get(1).map(String::as_str), Some("> history 2"));
    for _ in 0..60 {
        press(&mut console, &mut session, KeyCode::PageDown, None, false);
    }
    let back_to_bottom = console.view();
    assert_eq!(back_to_bottom.scroll, 0);
    assert_eq!(back_to_bottom.lines, bottom.lines);
    // PageDown at the bottom is a no-op.
    press(&mut console, &mut session, KeyCode::PageDown, None, false);
    assert_eq!(console.view().scroll, 0);

    // New output resets scroll to the bottom.
    press(&mut console, &mut session, KeyCode::PageUp, None, false);
    assert!(console.view().scroll > 0);
    submit(&mut console, &mut session, "history 0");
    let after_submit = console.view();
    assert_eq!(after_submit.scroll, 0);
    assert_eq!(
        after_submit.lines.last().map(String::as_str),
        Some("> history 0")
    );

    // Enough additional output caps the retained output buffer.
    for _ in 0..4 {
        submit(&mut console, &mut session, "history 500");
    }
    let capped = console.view();
    assert_eq!(
        capped.max_scroll,
        CONSOLE_MAX_OUTPUT_LINES - CONSOLE_VISIBLE_LINES
    );

    // `clear` clears the output (ClearOutput effect) and resets scrolling,
    // while the submitted command remains in history.
    submit(&mut console, &mut session, "clear");
    let cleared = console.view();
    assert!(cleared.lines.is_empty());
    assert_eq!(cleared.scroll, 0);
    assert_eq!(cleared.max_scroll, 0);
    assert_eq!(cleared.hidden_above, 0);
    assert_eq!(cleared.input, "");
    press(&mut console, &mut session, KeyCode::PageUp, None, false);
    assert_eq!(console.view().scroll, 0);
    press(&mut console, &mut session, KeyCode::ArrowUp, None, false);
    assert_eq!(console.view().input, "clear");
    assert_eq!(console.view().lines.len(), 0);

    // Sanity check that the history constant is the documented bound.
    assert_eq!(CONSOLE_MAX_HISTORY, 100);
}

#[test]
fn pause_resume_commands_update_paused_state_and_output() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 206);
    let mut console = DebugConsoleState::new();
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    assert!(console.is_paused());

    submit(&mut console, &mut session, "resume");
    let view = console.view();
    assert!(!console.is_paused());
    assert!(!view.paused);
    assert!(console.is_open());
    assert_eq!(view.lines[view.lines.len() - 2], "> resume");
    assert_eq!(view.lines[view.lines.len() - 1], "resumed simulation");

    submit(&mut console, &mut session, "pause");
    let view = console.view();
    assert!(console.is_paused());
    assert!(view.paused);
    assert_eq!(view.lines[view.lines.len() - 2], "> pause");
    assert_eq!(view.lines[view.lines.len() - 1], "paused simulation");

    // Invalid arguments report an error and leave the pause flag unchanged.
    submit(&mut console, &mut session, "resume extra");
    let view = console.view();
    assert!(console.is_paused());
    assert_eq!(view.lines[view.lines.len() - 2], "> resume extra");
    assert!(view.lines[view.lines.len() - 1].starts_with("error: "));

    // Unknown commands also leave the pause flag unchanged.
    submit(&mut console, &mut session, "no_such_command_for_pause");
    assert!(console.is_paused());
    assert!(
        console
            .view()
            .lines
            .last()
            .is_some_and(|line| line.starts_with("error: "))
    );

    // Closing while resumed clears paused; reopening starts paused again.
    submit(&mut console, &mut session, "resume");
    assert!(!console.is_paused());
    console.close();
    assert!(!console.is_open());
    assert!(!console.is_paused());
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    assert!(console.is_paused());
    assert!(console.view().paused);
    // Backquote toggle off also clears paused.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false
    ));
    assert!(!console.is_open());
    assert!(!console.is_paused());
}

#[test]
fn step_command_records_pending_request_without_advancing_session() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 208);
    let mut console = DebugConsoleState::new();
    console.open();
    let tick_before = session.game_snapshot().tick;

    // Submitting `step 5` echoes once, reports the backend line once, and
    // queues the tick count without advancing the session.
    submit(&mut console, &mut session, "step 5");
    let view = console.view();
    assert_eq!(view.input, "");
    assert_eq!(view.scroll, 0);
    assert_eq!(view.lines[view.lines.len() - 2], "> step 5");
    assert_eq!(view.lines[view.lines.len() - 1], "Stepping 5 tick(s).");
    assert_eq!(
        view.lines
            .iter()
            .filter(|line| *line == "Stepping 5 tick(s).")
            .count(),
        1
    );
    assert_eq!(session.game_snapshot().tick, tick_before);
    assert_eq!(console.take_step_request(), Some(5));
    assert_eq!(console.take_step_request(), None);
    assert_eq!(console.take_step_request(), None);
    assert_eq!(session.game_snapshot().tick, tick_before);

    // Default step count is one tick and the output line also appears once.
    submit(&mut console, &mut session, "step");
    let lines = console.view().lines;
    assert_eq!(lines[lines.len() - 2], "> step");
    assert_eq!(lines[lines.len() - 1], "Stepping 1 tick(s).");
    assert_eq!(console.take_step_request(), Some(1));
    assert_eq!(console.take_step_request(), None);

    // Multiple Step effects accumulate until the window drains them.
    submit(&mut console, &mut session, "step 4");
    submit(&mut console, &mut session, "step 6");
    let lines = console.view().lines;
    assert_eq!(
        lines
            .iter()
            .filter(|line| *line == "Stepping 4 tick(s).")
            .count(),
        1
    );
    assert_eq!(
        lines
            .iter()
            .filter(|line| *line == "Stepping 6 tick(s).")
            .count(),
        1
    );
    assert_eq!(console.take_step_request(), Some(10));
    assert_eq!(console.take_step_request(), None);
    assert_eq!(session.game_snapshot().tick, tick_before);

    // Pending requests survive close/open and unrelated submits.
    submit(&mut console, &mut session, "step 3");
    console.close();
    console.open();
    assert_eq!(console.take_step_request(), Some(3));
    assert_eq!(console.take_step_request(), None);
    submit(&mut console, &mut session, "step 7");
    submit(&mut console, &mut session, "history 0");
    assert_eq!(console.take_step_request(), Some(7));
    assert_eq!(console.take_step_request(), None);

    // Invalid ticks report backend errors and queue no step request.
    for bad in ["step 0", "step nope", "step 1 2"] {
        submit(&mut console, &mut session, bad);
        let lines = console.view().lines;
        assert_eq!(lines[lines.len() - 2], format!("> {bad}"));
        assert!(
            lines[lines.len() - 1].starts_with("error: "),
            "expected error for {bad}: {:?}",
            lines.last()
        );
        assert_eq!(console.take_step_request(), None);
    }
    assert_eq!(session.game_snapshot().tick, tick_before);
}

#[test]
fn command_submitted_flag_tracks_non_empty_submits_until_drained() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 209);
    let mut console = DebugConsoleState::new();
    console.open();
    assert!(!console.take_command_submitted());

    // Typing, Backspace, repeat Enter, and whitespace-only submits do not set
    // the flag.
    type_text(&mut console, &mut session, "   ");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Backspace,
        None,
        false
    ));
    assert!(!console.take_command_submitted());
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Enter,
        None,
        false
    ));
    assert_eq!(console.view().input, "");
    assert!(!console.take_command_submitted());
    type_text(&mut console, &mut session, "status");
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Enter,
        None,
        true
    ));
    assert!(!console.take_command_submitted());

    // Any non-empty submit sets the flag once; draining clears it.
    assert!(press(
        &mut console,
        &mut session,
        KeyCode::Enter,
        None,
        false
    ));
    assert!(console.take_command_submitted());
    assert!(!console.take_command_submitted());

    // Local history command sets the flag too.
    submit(&mut console, &mut session, "history 0");
    assert!(console.take_command_submitted());
    assert!(!console.take_command_submitted());

    // `clear` sets the flag even though the output becomes empty.
    submit(&mut console, &mut session, "clear");
    assert!(console.view().lines.is_empty());
    assert!(console.take_command_submitted());
    assert!(!console.take_command_submitted());

    // `step` sets both the command flag and the pending step request.
    submit(&mut console, &mut session, "step 2");
    assert!(console.take_command_submitted());
    assert!(!console.take_command_submitted());
    assert_eq!(console.take_step_request(), Some(2));
    assert_eq!(console.take_step_request(), None);

    // An undrained flag survives close/open.
    submit(&mut console, &mut session, "history 0");
    console.close();
    console.open();
    assert!(console.take_command_submitted());
    assert!(!console.take_command_submitted());
}

#[test]
fn representative_backend_commands_run_through_console_input() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 207);
    let mut console = DebugConsoleState::new();
    console.open();

    // help lists commands; scroll to the start to check the echo.
    submit(&mut console, &mut session, "help");
    assert!(console.view().max_scroll > 0 || console.view().lines.len() > 2);
    while console.view().hidden_above > 0 {
        press(&mut console, &mut session, KeyCode::PageUp, None, false);
    }
    let top = console.view();
    assert_eq!(top.lines.first().map(String::as_str), Some("> help"));
    assert!(
        top.lines
            .iter()
            .skip(1)
            .all(|line| !line.starts_with("error: ")),
        "help must not fail: {:?}",
        top.lines
    );

    // status reports the loaded map, tick, and player snapshot.
    submit(&mut console, &mut session, "status");
    let lines = console.view().lines;
    assert!(
        lines.iter().any(|line| line.starts_with("map: level=demo")),
        "missing status map line: {:?}",
        lines
    );
    assert!(lines.iter().any(|line| line.starts_with("tick: ")));
    assert!(lines.iter().any(|line| line.starts_with("player: ")));
    assert!(lines.iter().all(|line| !line.starts_with("error: ")));

    // quest add / complete / show round-trip.
    submit(
        &mut console,
        &mut session,
        "quest add q_console QTitle QBody",
    );
    let lines = console.view().lines;
    assert!(
        lines.last().is_some_and(|line| {
            line.contains("quest 'q_console'") && line.contains("state=active")
        }),
        "unexpected quest add output: {:?}",
        lines.last()
    );
    submit(&mut console, &mut session, "quest complete q_console");
    assert_eq!(
        console.view().lines.last().map(String::as_str),
        Some("completed quest 'q_console'")
    );
    submit(&mut console, &mut session, "quest show q_console");
    let lines = console.view().lines;
    assert!(lines.iter().any(|line| line.contains("state: completed")));
    assert!(
        lines
            .iter()
            .any(|line| line == "title: QTitle" || line.contains("title:"))
    );

    // flag set / get updates and reads the session flag.
    submit(&mut console, &mut session, "flag set dbg_console_flag 7");
    let lines = console.view().lines;
    assert!(
        lines
            .last()
            .is_some_and(|line| { line.contains("dbg_console_flag") && line.contains("-> 7") }),
        "unexpected flag set output: {:?}",
        lines.last()
    );
    submit(&mut console, &mut session, "flag get dbg_console_flag");
    assert_eq!(
        console.view().lines.last().map(String::as_str),
        Some("dbg_console_flag = 7")
    );

    // script dispatches a raw script action through the session host.
    submit(&mut console, &mut session, "script logon");
    let lines = console.view().lines;
    assert!(
        lines.iter().any(|line| line == "ok"),
        "script output missing ok: {:?}",
        lines
    );
    assert!(lines.iter().all(|line| !line.starts_with("error: ")));
}

// -------------------------------------------------------------------------
// Rendering
// -------------------------------------------------------------------------

#[test]
fn console_overlay_renders_deterministically_and_reacts_to_state() {
    let fixture = Fixture::new();
    let asset_dir = write_synthetic_ui_assets(&fixture, "ui_assets", true);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &asset_dir).expect("load synthetic ui assets");

    // Shared panel geometry and colors are exported for window fallback drawing.
    assert_eq!(
        opensoulbringer::text::CONSOLE_PANEL_RECT,
        opensoulbringer::renderer::Rect::new(8.0, 276.0, 624.0, 196.0)
    );
    assert_eq!(
        opensoulbringer::text::CONSOLE_PANEL_FILL,
        Color::rgba(8, 8, 12, 236)
    );
    assert_eq!(
        opensoulbringer::text::CONSOLE_PANEL_BORDER,
        opensoulbringer::text::UI_PLACEHOLDER_BORDER
    );

    // Empty/default view still draws the panel and caret without panicking.
    let empty_view = ConsoleScreenView::default();
    let empty_frame = render_console(&mut renderer, &assets, &empty_view);
    assert!(frame_is_non_empty(&empty_frame));
    assert_eq!(
        empty_frame,
        render_console(&mut renderer, &assets, &empty_view)
    );

    // Input editing changes the frame deterministically.
    let mut console = DebugConsoleState::new();
    let mut session = session(&fixture, 205);
    press(
        &mut console,
        &mut session,
        KeyCode::Backquote,
        Some("`"),
        false,
    );
    let paused_view = console.view();
    assert!(paused_view.paused);
    let paused_frame = render_console(&mut renderer, &assets, &paused_view);
    assert!(frame_is_non_empty(&paused_frame));
    assert_eq!(
        paused_frame,
        render_console(&mut renderer, &assets, &paused_view)
    );

    type_text(&mut console, &mut session, "status");
    let typed_view = console.view();
    let typed_frame = render_console(&mut renderer, &assets, &typed_view);
    assert_ne!(typed_frame, paused_frame);
    assert_eq!(
        typed_frame,
        render_console(&mut renderer, &assets, &typed_view)
    );

    // Long scrolled output with echo and error lines renders deterministically
    // and differs from the empty and typed frames.
    let long_view = ConsoleScreenView {
        lines: (0..CONSOLE_VISIBLE_LINES)
            .map(|index| match index {
                0 => "> help".to_owned(),
                1 => "commands: help status quest flag script item give teleport".to_owned(),
                2 => "error: usage: history [count]".to_owned(),
                other => format!("output line {other}: the quick brown fox jumps"),
            })
            .collect(),
        input: "status".to_owned(),
        paused: true,
        scroll: 4,
        max_scroll: 12,
        hidden_above: 6,
        footer: "Enter run  PgUp/PgDn scroll  Up/Down history  ~/Esc close".to_owned(),
    };
    let long_frame = render_console(&mut renderer, &assets, &long_view);
    assert!(frame_is_non_empty(&long_frame));
    assert_eq!(
        long_frame,
        render_console(&mut renderer, &assets, &long_view)
    );
    assert_ne!(long_frame, empty_frame);
    assert_ne!(long_frame, typed_frame);

    // Paused indicator changes the rendering.
    let mut resumed_view = long_view.clone();
    resumed_view.paused = false;
    let resumed_frame = render_console(&mut renderer, &assets, &resumed_view);
    assert_ne!(resumed_frame, long_frame);
    assert_eq!(
        resumed_frame,
        render_console(&mut renderer, &assets, &resumed_view)
    );

    // Missing font assets skip text without panicking.
    let no_font_dir = write_synthetic_ui_assets(&fixture, "ui_assets_nofont", false);
    let mut bare_renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let bare_assets =
        TextUiAssets::load(&mut bare_renderer, &no_font_dir).expect("load no-font assets");
    assert!(bare_assets.fonts.is_empty());
    let no_font_frame = render_console(&mut bare_renderer, &bare_assets, &long_view);
    assert!(frame_is_non_empty(&no_font_frame));
    assert_eq!(
        no_font_frame,
        render_console(&mut bare_renderer, &bare_assets, &long_view)
    );
    let no_font_empty = render_console(&mut bare_renderer, &bare_assets, &empty_view);
    assert!(frame_is_non_empty(&no_font_empty));
}
