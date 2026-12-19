//! Ignored real-data tests for issue #81 original journal (`qst`) tile layout,
//! completed strike-through, body scrolling, and deterministic rendering.

use std::path::{Path, PathBuf};

use opensoulbringer::app::screens::{
    JournalLayout, JournalState, journal_view_from_session, sync_journal_state,
};
use opensoulbringer::renderer::{Color, Quad, Rect, RenderConfig, Renderer, RgbaFrame, UvRect};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    TextUiAssets, TileBackground, draw_journal_screen, journal_body_scroll_limit,
};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn game_data_dir(root: &Path) -> PathBuf {
    let data = root.join("data");
    if data.is_dir() {
        data
    } else {
        root.to_path_buf()
    }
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

fn non_black_pixels(frame: &RgbaFrame) -> usize {
    frame
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 8 || pixel[1] > 8 || pixel[2] > 8)
        .count()
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_journal_uses_qst_tiles_strike_and_body_scroll_deterministically() {
    let root = game_root();
    let data_dir = game_data_dir(&root);
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(81).without_scripts())
        .expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);

    let long_body = "The ferry path north passes the standing stones and the old milestone. \
        Follow the cart tracks through the treeline, mark the camp on the map, and return \
        with word for Allis Ham before nightfall. "
        .repeat(14);
    session
        .execute_action(
            "QLAdd",
            &["ql_real_active", "Drive Off Brigand", long_body.as_str()],
        )
        .expect("QLAdd active");
    let completed_body = format!(
        "The missing ledger was recovered from the cellar beneath the mill and returned to \
         the miller, who paid the promised reward. This completed quest stays in the journal \
         with its title struck through so the vanilla list and detail strike lines are \
         exercised on the real qst background.\n\n{long_body}\n\n{long_body}"
    );
    session
        .execute_action(
            "QLAdd",
            &[
                "ql_real_done",
                "Recover The Miller's Ledger",
                completed_body.as_str(),
            ],
        )
        .expect("QLAdd completed");
    session
        .execute_action("QLRemove", &["ql_real_done"])
        .expect("QLRemove completed");
    assert_eq!(session.quest_log().active_count(), 1);
    assert_eq!(session.quest_log().completed_count(), 1);

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &data_dir).expect("load real UI assets");
    let journal_texture = assets
        .tile_background(&mut renderer, TileBackground::Journal)
        .expect("journal tile lookup")
        .expect("original qst tiles compose a background texture");

    let mut state = JournalState::with_layout(session.quest_log().len(), JournalLayout::Vanilla);
    sync_journal_state(&session, &mut state);
    assert_eq!(state.entry_count, 2);
    let active_view = journal_view_from_session(&session, &state);
    assert_eq!(active_view.entries.len(), 2);
    assert!(!active_view.entries[0].completed);
    assert!(active_view.entries[1].completed);
    assert!(!active_view.body_completed);
    assert!(
        active_view.subtitle.contains("active: 1  completed: 1"),
        "subtitle = {}",
        active_view.subtitle
    );

    // Background-only corner pixel proves the vanilla path draws the original
    // tile background without the fallback dim overlay/panel.
    let background_frame = render_frame(&mut renderer, |r| {
        let quad = Quad::textured(journal_texture, Rect::new(0.0, 0.0, 640.0, 480.0))
            .with_uv(UvRect::FULL);
        r.draw_ui_quad(&quad)
            .map_err(|error| opensoulbringer::text::TextError::Renderer(error.to_string()))
    });
    let active_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &active_view)
    });
    assert_eq!(
        active_frame,
        render_frame(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &active_view)
        })
    );
    assert_eq!((active_frame.width(), active_frame.height()), (640, 480));
    assert!(
        non_black_pixels(&active_frame) > 10_000,
        "vanilla journal frame should be non-empty"
    );
    assert_eq!(
        active_frame.pixel(0, 0),
        background_frame.pixel(0, 0),
        "vanilla journal frame must keep the original qst background visible"
    );

    // Select the completed long entry: body scroll clamps, completion visuals
    // differ from an uncompleted clone, and scrolling changes the frame.
    state.select_index(1);
    sync_journal_state(&session, &mut state);
    let completed_view = journal_view_from_session(&session, &state);
    assert!(completed_view.body_completed);
    assert!(completed_view.entries[1].completed);
    let limit = journal_body_scroll_limit(&assets, JournalLayout::Vanilla, &completed_view);
    assert!(limit > 0, "long real journal body should scroll");
    state.set_body_max_scroll(limit);
    let completed_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &completed_view)
    });
    assert_eq!(
        completed_frame,
        render_frame(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &completed_view)
        })
    );
    assert_ne!(active_frame, completed_frame);

    let mut uncompleted = completed_view.clone();
    uncompleted.body_completed = false;
    for row in &mut uncompleted.entries {
        row.completed = false;
    }
    let uncompleted_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &uncompleted)
    });
    assert_ne!(
        completed_frame, uncompleted_frame,
        "completed title/row strike-through must be visible on the real journal"
    );

    state.scroll_body(3);
    assert!(state.body_scroll > 0 && state.body_scroll <= limit);
    let scrolled_view = journal_view_from_session(&session, &state);
    let scrolled_frame = render_frame(&mut renderer, |r| {
        draw_journal_screen(r, &assets, &scrolled_view)
    });
    assert_ne!(completed_frame, scrolled_frame);
    assert_eq!(
        scrolled_frame,
        render_frame(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &scrolled_view)
        })
    );

    state.sync_entry_count(0);
    assert_eq!(state.selected, 0);
    assert_eq!(state.body_scroll, 0);

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
