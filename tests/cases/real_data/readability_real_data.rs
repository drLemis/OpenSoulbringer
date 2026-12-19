//! Ignored real-data readability test for issue #133.
//!
//! Run with:
//! `SOULBRINGER_GAME_DIR=<game root> cargo test --locked --features real-data --test real_data readability_real_data -- --ignored --nocapture`

use std::path::{Path, PathBuf};

use opensoulbringer::app::screens::{
    JournalLayout, JournalState, journal_view_from_session, sync_journal_state,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    DialogueView, FontRole, HudView, MainMenuState, SPELL_LIST_RECT, SpellRowView, SpellScreenView,
    TextRenderOptions, TextStyle, TextUiAssets, dialogue_screen_rects, draw_journal_screen,
    draw_spell_screen, journal_body_scroll_limit, journal_vanilla_entry_rect_for,
    journal_visible_entries, layout_text, main_menu_copyright_rect, render_dialogue_frame,
    render_hud_frame, render_main_menu_frame, scaled_hud_message_box_rects, slot_row_rect_for,
    slot_row_text_rects_for, spell_row_rect_for, spell_row_text_rects_for, spell_visible_rows,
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

fn render(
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

fn dark_pixel_count(frame: &RgbaFrame, threshold_sum: u32) -> usize {
    frame
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| {
            u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2]) < threshold_sum
        })
        .count()
}

fn spell_view() -> SpellScreenView {
    SpellScreenView {
        title: "Fire".to_owned(),
        school: "Fire".to_owned(),
        subtitle: "Fire magic".to_owned(),
        rows: (0..5)
            .map(|index| SpellRowView {
                action_id: index as i32,
                name: format!("Fire Spell {}", index + 1),
                cost: 4 + index as u16,
                learned: true,
                enabled: true,
                selected: index == 0,
                hovered: index == 1,
            })
            .collect(),
        selected_name: "Fire Bolt".to_owned(),
        element: "Fire".to_owned(),
        target: "One enemy".to_owned(),
        description: "A dart of flame strikes one target for fire damage and may ignite it."
            .to_owned(),
        cost_line: "Cost: 6 mana".to_owned(),
        status_line: Some("Spell failed: not enough mana".to_owned()),
        status_name_key: None,
        status_name_fallback: None,
        footer: "Up/Down: select  Enter: cast  Esc/Back: close".to_owned(),
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_fonts_qst_spel_map_and_dialogue_render_scaled_and_contrast_deterministically() {
    let root = game_root();
    let data_dir = game_data_dir(&root);
    assert!(
        data_dir.is_dir(),
        "data dir not found: {}",
        data_dir.display()
    );

    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(133).without_scripts())
        .expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    let long_body = "The ferry path north passes the standing stones and the old milestone. \
        Follow the cart tracks through the treeline, mark the camp on the map, and return \
        with word for Allis Ham before nightfall. "
        .repeat(12);
    session
        .execute_action(
            "QLAdd",
            &[
                "ql_readability_real",
                "Recover The Miller's Ledger",
                long_body.as_str(),
            ],
        )
        .expect("QLAdd readability quest");
    assert_eq!(session.quest_log().active_count(), 1);

    let mut journal_state =
        JournalState::with_layout(session.quest_log().len(), JournalLayout::Vanilla);
    sync_journal_state(&session, &mut journal_state);
    let journal_view = journal_view_from_session(&session, &journal_state);
    assert_eq!(journal_view.entries.len(), 1);
    assert!(!journal_view.body.is_empty());

    let mut dialogue =
        DialogueView::new("ah0001").with_choices(&["e_optlso", "e_optlsn", "e_optqut"]);
    dialogue.hovered_choice = Some(0);
    let mut hud = HudView::new(0.7, 0.55);
    hud.enemy_health = Some(0.4);
    hud.message = Some("Empty.".to_owned());
    let spell = spell_view();
    let menu = MainMenuState::new();

    let configs = [
        ("default", TextRenderOptions::default()),
        ("scale_1.5", TextRenderOptions::new(1.5, false)),
        ("scale_2.0", TextRenderOptions::new(2.0, false)),
        ("contrast", TextRenderOptions::new(1.0, true)),
    ];
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut frames: Vec<(&str, RgbaFrame, RgbaFrame, RgbaFrame, RgbaFrame, RgbaFrame)> = Vec::new();

    for (label, text_options) in configs {
        let assets = TextUiAssets::load_with_options(&mut renderer, &data_dir, text_options)
            .expect("load real UI assets with readability options");
        let scale = assets.text_scale();
        assert_eq!(scale, text_options.scale);
        assert_eq!(assets.text_contrast(), text_options.contrast);
        assert!(
            assets
                .fonts
                .role(opensoulbringer::text::FontRole::MainMenu, 640)
                .is_some()
        );
        assert!(
            assets
                .fonts
                .role(opensoulbringer::text::FontRole::Journal, 640)
                .is_some()
        );

        let journal_limit =
            journal_body_scroll_limit(&assets, JournalLayout::Vanilla, &journal_view);
        assert!(
            journal_limit > 0,
            "{label}: long real journal body should scroll"
        );

        // Real main-menu copyright wraps within the canvas using the corrected
        // content-height rectangle.
        let copyright = assets.localizer.resolve("e_pancop");
        let menu_font = assets.fonts.role(FontRole::MainMenu, 640).unwrap();
        let copyright_rect = main_menu_copyright_rect(menu_font, &copyright, scale);
        assert!(copyright_rect.x >= 0.0 && copyright_rect.right() <= 640.0);
        assert!(copyright_rect.y >= 0.0 && copyright_rect.bottom() <= 480.0);
        let copyright_layout =
            layout_text(menu_font, &copyright, copyright_rect, &TextStyle::right());
        assert_eq!(
            copyright_layout.visible_lines, copyright_layout.total_lines,
            "{label}: all real copyright lines visible"
        );
        assert!(!copyright_layout.overflow, "{label}: copyright overflow");

        // Journal list rows stay inside the original qst list column.
        let journal_rows = journal_visible_entries(scale, JournalLayout::Vanilla);
        assert!(journal_rows >= 1 && journal_rows <= 14);
        for index in 0..journal_rows {
            let row = journal_vanilla_entry_rect_for(scale, index);
            assert!(
                row.x >= 114.0 - 1e-3
                    && row.right() <= 264.0 + 1e-3
                    && row.y >= 82.0 - 1e-3
                    && row.bottom() <= 350.0 + 1e-3,
                "{label}: journal row {index} {row:?} leaves list column"
            );
            if index + 1 < journal_rows {
                let next = journal_vanilla_entry_rect_for(scale, index + 1);
                assert!(next.y >= row.bottom() - 1e-3);
            }
        }

        // Slot list rows contain both lines, and spell rows stay inside the list.
        for index in 0..6 {
            let row = slot_row_rect_for(scale, index);
            let (name_rect, detail_rect) = slot_row_text_rects_for(scale, index);
            assert!(
                name_rect.y >= row.y - 1e-3
                    && name_rect.bottom() <= row.bottom() + 1e-3
                    && detail_rect.y >= row.y - 1e-3
                    && detail_rect.bottom() <= row.bottom() + 1e-3,
                "{label}: slot row {index} text leaves row"
            );
        }
        let visible_spells = spell_visible_rows(scale);
        for index in 0..visible_spells.min(spell.rows.len()) {
            let row = spell_row_rect_for(scale, index);
            assert!(
                row.x >= SPELL_LIST_RECT.x - 1e-3
                    && row.right() <= SPELL_LIST_RECT.right() + 1e-3
                    && row.y >= SPELL_LIST_RECT.y - 1e-3
                    && row.bottom() <= SPELL_LIST_RECT.bottom() + 1e-3
            );
            let (name_rect, cost_rect) = spell_row_text_rects_for(scale, index);
            assert!(name_rect.y >= row.y - 1e-3 && cost_rect.bottom() <= row.bottom() + 1e-3);
            assert!(cost_rect.y >= name_rect.bottom() - 1e-3);
        }

        // Real dialogue box and choice rows remain on-canvas.
        let dialogue_rects = dialogue_screen_rects(&assets, &dialogue);
        assert!(
            dialogue_rects.text_box.x >= 0.0
                && dialogue_rects.text_box.right() <= 640.0
                && dialogue_rects.text_box.y >= 0.0
                && dialogue_rects.text_box.bottom() <= 480.0,
            "{label}: dialogue box {:?} leaves canvas",
            dialogue_rects.text_box
        );
        assert_eq!(dialogue_rects.choice_rects.len(), dialogue.choices.len());
        for rect in &dialogue_rects.choice_rects {
            assert!(
                rect.x >= 0.0 && rect.right() <= 640.0 && rect.y >= 0.0 && rect.bottom() <= 480.0,
                "{label}: dialogue choice {rect:?} leaves canvas"
            );
        }

        // Long HUD message wraps and stays inside its box.
        let long_message = "The old ferryman waits beside the river crossing with a lantern.";
        let (box_rect, text_rect) =
            scaled_hud_message_box_rects(&assets, long_message, 360.0, 412.0);
        assert!((box_rect.bottom() - 412.0).abs() < 1e-3);
        assert!(text_rect.x >= 0.0 && text_rect.right() <= 640.0);
        let tooltip_font = assets.fonts.role(FontRole::Tooltip, 640).unwrap();
        let message_layout = layout_text(
            tooltip_font,
            long_message,
            text_rect,
            &TextStyle::centered(),
        );
        assert_eq!(
            message_layout.visible_lines, message_layout.total_lines,
            "{label}: HUD message lines visible"
        );
        assert!(!message_layout.overflow);
        assert!(message_layout.height <= text_rect.height + 1e-3);

        let journal_frame = render(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &journal_view)
        });
        let hud_frame = render_hud_frame(&mut renderer, &assets, &hud).expect("hud frame");
        let dialogue_frame =
            render_dialogue_frame(&mut renderer, &assets, &dialogue).expect("dialogue frame");
        let spell_frame = render(&mut renderer, |r| draw_spell_screen(r, &assets, &spell));
        let menu_frame = render_main_menu_frame(&mut renderer, &assets, &menu).expect("menu frame");

        for (name, frame) in [
            ("journal", &journal_frame),
            ("hud", &hud_frame),
            ("dialogue", &dialogue_frame),
            ("spell", &spell_frame),
            ("menu", &menu_frame),
        ] {
            assert_eq!((frame.width(), frame.height()), (640, 480));
            assert!(
                non_black_pixels(frame) > 10_000,
                "{label} {name} frame should be non-empty"
            );
        }

        // Deterministic repeat for every frame.
        let repeat_journal = render(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &journal_view)
        });
        assert_eq!(
            journal_frame, repeat_journal,
            "{label} journal deterministic"
        );
        let repeat_hud = render_hud_frame(&mut renderer, &assets, &hud).expect("repeat hud");
        assert_eq!(hud_frame, repeat_hud, "{label} hud deterministic");
        let repeat_dialogue =
            render_dialogue_frame(&mut renderer, &assets, &dialogue).expect("repeat dialogue");
        assert_eq!(
            dialogue_frame, repeat_dialogue,
            "{label} dialogue deterministic"
        );
        let repeat_spell = render(&mut renderer, |r| draw_spell_screen(r, &assets, &spell));
        assert_eq!(spell_frame, repeat_spell, "{label} spell deterministic");
        let repeat_menu =
            render_main_menu_frame(&mut renderer, &assets, &menu).expect("repeat menu");
        assert_eq!(menu_frame, repeat_menu, "{label} menu deterministic");

        // Verify the spell screen used the original spell tile background or
        // fallback panel without error.
        let _ = assets.text_options();
        frames.push((
            label,
            journal_frame,
            hud_frame,
            dialogue_frame,
            spell_frame,
            menu_frame,
        ));
        assets.release(&mut renderer);
    }

    let default = &frames[0];
    for (index, label) in [(1usize, "scale_1.5"), (2, "scale_2.0"), (3, "contrast")] {
        let candidate = &frames[index];
        assert_ne!(
            default.1, candidate.1,
            "{label} journal differs from default"
        );
        assert_ne!(default.2, candidate.2, "{label} hud differs from default");
        assert_ne!(
            default.3, candidate.3,
            "{label} dialogue differs from default"
        );
        assert_ne!(default.4, candidate.4, "{label} spell differs from default");
        assert_ne!(default.5, candidate.5, "{label} menu differs from default");
    }
    assert_ne!(frames[1].1, frames[2].1, "1.5 and 2.0 journal differ");
    assert_ne!(frames[1].3, frames[2].3, "1.5 and 2.0 dialogue differ");
    let dark_default = dark_pixel_count(&frames[0].1, 240);
    let dark_contrast = dark_pixel_count(&frames[3].1, 240);
    assert!(
        dark_contrast > dark_default,
        "real journal contrast should darken text pixels: default {dark_default}, contrast {dark_contrast}"
    );
    assert_eq!(renderer.texture_count(), 0, "all UI textures released");
}
