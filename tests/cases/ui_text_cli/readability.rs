//! Opt-in global UI text scaling and contrast readability tests (#133).
//!
//! These tests use synthetic assets and deterministic headless frames. The
//! default options (`scale 1.0`, `contrast false`) are verified separately by
//! all existing pixel/default tests and must remain byte-identical.

use crate::common::Fixture;
use opensoulbringer::app::common::{
    draw_hud_message_overlay, load_ui_assets_for_language_with_options,
    present_options_from_display_and_qol,
};
use opensoulbringer::app::console::DebugConsoleState;
use opensoulbringer::app::screens::{
    GameOverReason, InventoryState, JournalLayout, JournalState, Screen, ScreenStack, ShopMode,
    ShopPage, ShopScreenAction, ShopState, SpellState,
};
use opensoulbringer::config::{
    Config, DisplaySection, EffectiveSettings, LanguageSetting, QolSection, SubtitleContrast,
};
use opensoulbringer::renderer::{Color, Rect, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig, SpellPanelState};
use opensoulbringer::text::{
    CharacterScreenView, CharacterStatRowView, ConsoleScreenView, CreditsScreenView,
    DIALOGUE_LOG_VISIBLE_ROWS, DialogueRenderOptions, DialogueView, FontRole, GameOverItemView,
    GameOverView, HudView, INVENTORY_ACTION_LABELS, InventoryActionButtonView, InventoryRowView,
    InventoryScreenView, JournalEntryRowView, JournalScreenView, MESSAGE_PANEL_RECT, MainMenuState,
    MessagePopupView, OVERWRITE_PANEL_RECT, OptionsLineView, OptionsScreenView,
    PAUSE_CONFIRM_PANEL_RECT, PauseMenuItemView, PauseScreenView, SHOP_STATUS_RECT,
    SPELL_LIST_RECT, ShopActionButtonView, ShopRowView, ShopScreenView, SlotListRowView,
    SlotListScreenView, SlotStatusKind, SpellRowView, SpellScreenView, TextRenderOptions,
    TextStyle, TextUiAssets, UI_LAYOUT, choose_text_role, confirm_prompt_rect,
    console_layout_for_scale, console_visible_lines_for_scale, dialogue_log_layout,
    draw_character_screen, draw_console_overlay, draw_credits_screen, draw_dialogue_log_screen,
    draw_dialogue_screen, draw_dialogue_screen_with_options, draw_game_over_screen,
    draw_inventory_screen, draw_journal_screen, draw_message_popup, draw_options_screen,
    draw_pause_screen, draw_role_text, draw_shop_screen, draw_slot_list_screen, draw_spell_screen,
    inventory_action_button_rect_for, inventory_row_rect_for, inventory_visible_rows,
    journal_vanilla_entry_rect_for, journal_visible_entries, layout_text, main_menu_copyright_rect,
    measure_text, measure_word, message_ok_rect, message_popup_body_rect, message_popup_title_rect,
    name_entry_hint_rect, options_line_rect_for, overlay_close_rect, overwrite_no_rect,
    overwrite_yes_rect, pause_quit_no_rect, pause_quit_yes_rect, render_dialogue_frame,
    render_hud_frame, render_main_menu_frame, scaled_hud_message_box_rects,
    shop_action_button_rect_for, slot_row_rect_for, slot_row_text_rects_for, spell_row_rect_for,
    spell_row_text_rects_for, spell_visible_rows, status_line_rects_for, text_role_fits_layout,
};

const B16_PAGE_BYTES: usize = 256 * 256 * 2;
const PALETTE_BYTES: usize = 768;
const BIN_PAGE_BYTES: usize = 256 * 256;

fn solid_b16(word: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(B16_PAGE_BYTES);
    for _ in 0..256 * 256 {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out
}

fn synthetic_fnt(glyph_width: i32, glyph_height: i32, y_offset: i16) -> Vec<u8> {
    let codes: Vec<u16> = (0x20u16..=0x7E).collect();
    let mut out = Vec::with_capacity(2 + codes.len() * 32);
    out.extend_from_slice(&(codes.len() as u16).to_le_bytes());
    for code in codes {
        let (material, width, height, offset) = if code == 0x20 {
            (0i32, 4i32, 0i32, 0i16)
        } else {
            (0x4Ei32, glyph_width, glyph_height, y_offset)
        };
        out.extend_from_slice(&code.to_le_bytes());
        out.extend_from_slice(&opensoulbringer::text::FNT_RECORD_MARKER.to_le_bytes());
        out.extend_from_slice(&material.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // u
        out.extend_from_slice(&0i32.to_le_bytes()); // v
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // rotated
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&opensoulbringer::text::FNT_RECORD_TAIL.to_le_bytes());
    }
    out
}

/// Write synthetic fonts, palette, glyph pages, and original `qst` tiles so
/// every screen can render real glyph quads and the journal uses its vanilla
/// parchment layout.
fn synthetic_asset_dir(fixture: &Fixture) -> std::path::PathBuf {
    let mut palette = vec![0u8; PALETTE_BYTES];
    // Index 2: 6-bit warm tan (expanded to ~162,138,82).
    palette[6..9].copy_from_slice(&[40, 34, 20]);
    fixture.write("data/RPG.PAL", &palette);
    for page in ["tpage78.bin", "tpage79.bin", "tpage80.bin", "tpage81.bin"] {
        fixture.write(&format!("data/{page}"), &vec![2u8; BIN_PAGE_BYTES]);
    }
    let font_specs: [(&str, i32, i32, i16); 9] = [
        ("magc.fnt", 9, 15, 4),
        ("hbut.fnt", 7, 13, 4),
        ("5pxy.fnt", 5, 6, 4),
        ("5pxb.fnt", 5, 6, 4),
        ("5pxx.fnt", 5, 6, 4),
        ("5pxr.fnt", 5, 6, 4),
        ("phil.fnt", 7, 11, 6),
        ("cred.fnt", 12, 28, 7),
        ("16xy.fnt", 7, 11, 4),
    ];
    for (name, width, height, y_offset) in font_specs {
        fixture.write(
            &format!("data/{name}"),
            &synthetic_fnt(width, height, y_offset),
        );
    }
    for page in [
        "qsttlu.b16",
        "qsttmu.b16",
        "qsttru.b16",
        "qstblu.b16",
        "qstbmu.b16",
        "qstbru.b16",
    ] {
        fixture.write(&format!("data/{page}"), &solid_b16(0xFFFF));
    }
    let panel = concat!(
        "e_pancop \"Copyright 2000 Infogrames Interactive Games\"\r\n",
        "e_opt0ng \"New Game\"\r\n",
        "e_opt0lg \"Load Game\"\r\n",
        "e_optopt \"Options and Extra Settings\"\r\n",
        "e_optcrd \"Credits\"\r\n",
        "e_optqut \"Quit\"\r\n",
        "e_optqt2 \"Are you sure you want to quit playing right now?\"\r\n",
        "e_optlso \"Yes\"\r\n",
        "e_optlsn \"No\"\r\n",
        "e_pan182 \"Journal\"\r\n",
    );
    fixture.write("data/lang/english/e_panel.uni", &utf16le_bom(panel));
    fixture.path("data")
}

fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn render(renderer: &mut Renderer, draw: impl FnOnce(&mut Renderer)) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    draw(renderer);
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

fn default_options() -> EffectiveSettings {
    Config::default()
        .effective_for_profile("default")
        .expect("default effective settings")
}

fn options_view() -> OptionsScreenView {
    OptionsScreenView {
        title: "Options".to_owned(),
        subtitle: "Original controls: changes apply immediately".to_owned(),
        lines: (0..8)
            .map(|index| OptionsLineView {
                heading: false,
                label: format!("Control {index}"),
                value: if index % 2 == 0 { "On" } else { "Normal" }.to_owned(),
                selected: index == 0,
                hovered: index == 1,
            })
            .collect(),
        footer: "Up/Down: select  Left/Right: change  Esc: return".to_owned(),
    }
}

fn inventory_view() -> InventoryScreenView {
    InventoryScreenView {
        title: "Inventory - P".to_owned(),
        subtitle: "gold: 120  defense: 4  shown: 14/20  sort: original  filter: off".to_owned(),
        rows: (0..14)
            .map(|index| InventoryRowView {
                label: format!("#{:02} Sword x1", index + 1),
                prefix: format!("#{:02}", index + 1),
                display_name: "Sword".to_owned(),
                suffix: "x1 (10)".to_owned(),
                selected: index == 0,
                hovered: index == 1,
            })
            .collect(),
        detail_lines: (0..6)
            .map(|index| format!("Field {index}: verified value"))
            .collect(),
        description: "A sturdy blade recovered from the cellar.".to_owned(),
        equipped_lines: vec!["Sword".to_owned(), "Leather armor".to_owned()],
        action_buttons: INVENTORY_ACTION_LABELS
            .iter()
            .enumerate()
            .map(|(index, label)| InventoryActionButtonView {
                label: (*label).to_owned(),
                hovered: index == 0,
            })
            .collect(),
        footer: "Enter: use  E: equip  U: unequip  G: drop  X: examine  Esc".to_owned(),
        status_line: Some("Examined Sword".to_owned()),
    }
}

fn journal_view() -> JournalScreenView {
    JournalScreenView {
        title: "Journal".to_owned(),
        subtitle: "area: eriv  entries: 3  active: 2  completed: 1".to_owned(),
        entries: vec![
            JournalEntryRowView {
                title: "Drive Off Brigand".to_owned(),
                completed: false,
                selected: true,
                hovered: false,
            },
            JournalEntryRowView {
                title: "Recover The Miller's Ledger".to_owned(),
                completed: true,
                selected: false,
                hovered: false,
            },
            JournalEntryRowView {
                title: "Visit The Standing Stones".to_owned(),
                completed: false,
                selected: false,
                hovered: true,
            },
        ],
        body_title: "Drive Off Brigand".to_owned(),
        body: "Follow the cart tracks through the treeline and mark the camp on the map. \
               The ferry path north passes the old milestone and returns with word for Allis Ham. "
            .repeat(8),
        body_completed: false,
        body_scroll: 0,
        footer: "Up/Down: select  Left/Right: scroll  J/Esc: close".to_owned(),
    }
}

fn spell_view() -> SpellScreenView {
    SpellScreenView {
        title: "Fire".to_owned(),
        school: "Fire".to_owned(),
        subtitle: "Fire magic - 5 spells".to_owned(),
        rows: (0..5)
            .map(|index| SpellRowView {
                action_id: index as i32,
                name: "Greater Fire Bolt".to_owned(),
                cost: 4 + index as u16,
                learned: index != 4,
                enabled: index != 4,
                selected: index == 0,
                hovered: index == 1,
            })
            .collect(),
        selected_name: "Fire Bolt".to_owned(),
        element: "Fire".to_owned(),
        target: "One enemy".to_owned(),
        description: "A dart of flame strikes one target for fire damage.".to_owned(),
        cost_line: "Cost: 6 mana".to_owned(),
        status_line: Some("Spell failed: not enough mana".to_owned()),
        status_name_key: None,
        status_name_fallback: None,
        footer: "Up/Down: select  Enter: cast  Esc/Back: close".to_owned(),
    }
}

fn console_view() -> ConsoleScreenView {
    ConsoleScreenView {
        lines: (0..10)
            .map(|index| format!("output line {index}: command ok"))
            .collect(),
        input: "give item sword".to_owned(),
        paused: true,
        scroll: 2,
        max_scroll: 8,
        hidden_above: 3,
        footer: "Enter: run  Esc: close  PgUp/PgDn: scroll".to_owned(),
    }
}

#[test]
fn config_defaults_validate_set_and_parity_registry_for_readability() {
    let config = Config::default();
    assert_eq!(config.qol.ui_text_scale, 1.0);
    assert!(!config.qol.ui_text_contrast);
    let defaults = default_options();
    assert!(defaults.parity_ok());

    let scale_meta = opensoulbringer::config::option_meta("qol.ui_text_scale")
        .expect("ui_text_scale registry entry");
    assert_eq!(scale_meta.default_value, "1");
    assert!(scale_meta.parity_affecting);
    assert_eq!(scale_meta.parity_impact.as_str(), "medium");
    let contrast_meta = opensoulbringer::config::option_meta("qol.ui_text_contrast")
        .expect("ui_text_contrast registry entry");
    assert_eq!(contrast_meta.default_value, "false");
    assert!(contrast_meta.parity_affecting);

    // Supported scales and contrast CLI/set parsing.
    for value in ["1.0", "1.25", "1.5", "2.0"] {
        let mut effective = defaults.clone();
        opensoulbringer::config::apply_set(&mut effective, "qol.ui_text_scale", value)
            .unwrap_or_else(|error| panic!("scale {value} should parse: {error}"));
        let parsed: f32 = value.parse().unwrap();
        assert!((effective.qol.ui_text_scale - parsed).abs() < 1e-4);
        if parsed > 1.0 {
            assert!(effective.parity_affecting().contains(&format!(
                "qol.ui_text_scale={}",
                effective.qol.ui_text_scale
            )));
        } else {
            assert!(effective.parity_ok(), "scale 1.0 is the default");
        }
    }
    let mut effective = defaults.clone();
    opensoulbringer::config::apply_set(&mut effective, "qol.ui_text_scale", "1.5").unwrap();
    opensoulbringer::config::apply_set(&mut effective, "qol.ui_text_contrast", "true").unwrap();
    assert!(effective.qol.ui_text_contrast);
    assert_eq!(effective.parity_affecting().len(), 2);
    assert!(!effective.parity_ok());

    for (key, bad) in [
        ("qol.ui_text_scale", "0.5"),
        ("qol.ui_text_scale", "2.5"),
        ("qol.ui_text_scale", "not-a-number"),
        ("qol.ui_text_contrast", "maybe"),
    ] {
        let mut effective = defaults.clone();
        let error = opensoulbringer::config::apply_set(&mut effective, key, bad)
            .expect_err("invalid readability option must fail");
        assert!(
            error.to_string().contains(key),
            "error should name {key}: {error}"
        );
    }

    // TOML parsing/roundtrip and validation.
    let loaded = Config::parse_toml(
        "schema_version = 1\n[qol]\nui_text_scale = 1.5\nui_text_contrast = true\n",
    )
    .expect("valid readability TOML");
    assert_eq!(loaded.config.qol.ui_text_scale, 1.5);
    assert!(loaded.config.qol.ui_text_contrast);
    let text = loaded.config.to_toml_string().expect("serialize");
    assert!(text.contains("ui_text_scale = 1.5"));
    assert!(text.contains("ui_text_contrast = true"));
    let reloaded = Config::parse_toml(&text).expect("roundtrip");
    assert_eq!(reloaded.config.qol, loaded.config.qol);
    for bad in [0.5f32, 2.5, f32::NAN, f32::INFINITY] {
        let mut bad_config = Config::default();
        bad_config.qol.ui_text_scale = bad;
        assert!(
            bad_config.validate().is_err(),
            "scale {bad} must fail validation"
        );
    }

    // Profile partial override applies the new options.
    let mut profiled = Config::default();
    let mut override_profile = opensoulbringer::config::Profile::default();
    override_profile.qol = Some(opensoulbringer::config::QolOverride {
        ui_text_scale: Some(2.0),
        ui_text_contrast: Some(true),
        ..Default::default()
    });
    profiled
        .profiles
        .insert("reading".to_owned(), override_profile);
    let resolved = profiled
        .effective_for_profile("reading")
        .expect("profile with readability override");
    assert_eq!(resolved.qol.ui_text_scale, 2.0);
    assert!(resolved.qol.ui_text_contrast);
    assert!(!resolved.parity_ok());

    // `--parity` rejects non-default readability options unless overridden back.
    let fixture = Fixture::new();
    fixture.write_text(
        "config.toml",
        "schema_version = 1\n[qol]\nui_text_scale = 1.5\nui_text_contrast = true\n",
    );
    let blocked = Config::resolve(&opensoulbringer::config::ResolveRequest {
        cli: opensoulbringer::config::CliOverrides {
            config: Some(fixture.path("config.toml")),
            parity: true,
            ..Default::default()
        },
        env: Default::default(),
    })
    .expect_err("--parity must reject readability options");
    assert!(blocked.to_string().contains("qol.ui_text_scale=1.5"));
    assert!(blocked.to_string().contains("qol.ui_text_contrast=true"));

    let allowed = Config::resolve(&opensoulbringer::config::ResolveRequest {
        cli: opensoulbringer::config::CliOverrides {
            config: Some(fixture.path("config.toml")),
            parity: true,
            sets: vec![
                opensoulbringer::config::parse_set_argument("qol.ui_text_scale=1.0").unwrap(),
                opensoulbringer::config::parse_set_argument("qol.ui_text_contrast=false").unwrap(),
            ],
            ..Default::default()
        },
        env: Default::default(),
    })
    .expect("parity passes with defaults restored");
    assert!(allowed.parity_ok());

    // Present options: default linear stretch unchanged; readability enables
    // sharp filtering only when the user did not configure present flags.
    let display = DisplaySection::default();
    assert!(present_options_from_display_and_qol(&display, &QolSection::default()).is_default());
    let mut scale_qol = QolSection::default();
    scale_qol.ui_text_scale = 1.5;
    let scaled_present = present_options_from_display_and_qol(&display, &scale_qol);
    assert!(scaled_present.sharp_bilinear);
    assert!(!scaled_present.keep_aspect && !scaled_present.integer_scale);
    let mut contrast_qol = QolSection::default();
    contrast_qol.ui_text_contrast = true;
    assert!(present_options_from_display_and_qol(&display, &contrast_qol).sharp_bilinear);
    let explicit_display = DisplaySection {
        keep_aspect: true,
        ..DisplaySection::default()
    };
    let combined = present_options_from_display_and_qol(&explicit_display, &scale_qol);
    assert!(combined.keep_aspect && combined.sharp_bilinear);

    // TextRenderOptions normalization.
    assert!(TextRenderOptions::default().is_default());
    let norm = TextRenderOptions::new(9.0, true);
    assert_eq!(norm.scale, 2.0);
    assert!(norm.contrast);
    assert_eq!(TextRenderOptions::new(f32::NAN, false).scale, 1.0);
}

#[test]
fn scaled_layout_metrics_and_destination_quads_keep_source_uv() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");

    let default_assets =
        TextUiAssets::load_with_options(&mut renderer, &data_dir, TextRenderOptions::default())
            .expect("default assets");
    let default_font = default_assets.fonts.role(FontRole::MainMenu, 640).unwrap();
    assert_eq!(default_font.scale(), 1.0);
    assert_eq!(default_font.line_height, 19);
    let rect = Rect::new(10.0, 20.0, 400.0, 120.0);
    let style = TextStyle::left();
    let default_layout = layout_text(default_font, "AB", rect, &style);
    let default_measure = measure_text(default_font, "AB CD", &style, None);
    let default_word = measure_word(default_font, "AB", &style);
    assert_eq!(default_layout.lines.len(), 1);
    assert_eq!(default_layout.glyphs.len(), 2);
    let default_glyph = &default_layout.glyphs[0];
    let default_uv = default_glyph.uv;
    let default_dest = default_glyph.dest;

    let scaled_assets = TextUiAssets::load_with_options(
        &mut renderer,
        &data_dir,
        TextRenderOptions::new(1.5, false),
    )
    .expect("scaled assets");
    assert_eq!(scaled_assets.text_scale(), 1.5);
    let scaled_font = scaled_assets.fonts.role(FontRole::MainMenu, 640).unwrap();
    assert_eq!(scaled_font.scale(), 1.5);
    // Base record metrics stay unchanged; only destination layout scales.
    assert_eq!(scaled_font.line_height, 19);
    assert_eq!(scaled_font.glyph(b'A' as u16).unwrap().width, 9);
    assert_eq!(scaled_font.glyph(b'A' as u16).unwrap().height, 15);
    let scaled_layout = layout_text(scaled_font, "AB", rect, &style);
    let scaled_measure = measure_text(scaled_font, "AB CD", &style, None);
    let scaled_word = measure_word(scaled_font, "AB", &style);
    assert_eq!(scaled_layout.glyphs.len(), 2);
    let scaled_glyph = &scaled_layout.glyphs[0];
    let scale_error = |actual: f32, expected: f32| (actual - expected).abs() < 1e-3;
    assert!(
        scale_error(scaled_layout.line_step, 20.0 * 1.5),
        "scaled line step {}",
        scaled_layout.line_step
    );
    assert!(
        scale_error(scaled_measure.height, default_measure.height * 1.5),
        "scaled wrapped height {} vs {}",
        scaled_measure.height,
        default_measure.height * 1.5
    );
    assert!(scaled_measure.scaled_line_step > default_measure.line_step as f32);
    assert!(
        (scaled_word - default_word * 1.5).abs() < 1e-3,
        "scaled advance {scaled_word} from {default_word}"
    );
    assert!(
        (scaled_glyph.dest.width / default_dest.width - 1.5).abs() < 0.02,
        "dest width {} vs {}",
        scaled_glyph.dest.width,
        default_dest.width
    );
    assert!(
        (scaled_glyph.dest.height / default_dest.height - 1.5).abs() < 0.02,
        "dest height {} vs {}",
        scaled_glyph.dest.height,
        default_dest.height
    );
    // Source UV texels stay on the original 256x256 page region (the tiny
    // difference is only the fixed 1/32-pixel corner guard over a larger glyph).
    assert!((scaled_glyph.uv.u0 - default_uv.u0).abs() < 1e-4);
    assert!((scaled_glyph.uv.v0 - default_uv.v0).abs() < 1e-4);
    assert!((scaled_glyph.uv.u1 - default_uv.u1).abs() < 1e-4);
    assert!((scaled_glyph.uv.v1 - default_uv.v0 - (default_uv.v1 - default_uv.v0)).abs() < 1e-4);
    let texel_width = (scaled_glyph.uv.u1 - scaled_glyph.uv.u0) * 256.0;
    assert!(
        (texel_width - 9.0).abs() < 0.2,
        "scaled UV should still span one original glyph width, got {texel_width}"
    );
    // Clipped quads remain inside the clip rect and keep valid UVs.
    let small = Rect::new(10.0, 20.0, 9.0, 10.0);
    let clipped = layout_text(scaled_font, "AB", small, &style);
    assert!(clipped.overflow);
    for glyph in &clipped.glyphs {
        assert!(glyph.dest.x >= small.x - 1e-3);
        assert!(glyph.dest.y >= small.y - 1e-3);
        assert!(glyph.dest.right() <= small.right() + 1e-3);
        assert!(glyph.dest.bottom() <= small.bottom() + 1e-3);
        assert!(glyph.uv.u0 >= 0.0 && glyph.uv.u1 <= 1.0);
        assert!(glyph.uv.v0 >= 0.0 && glyph.uv.v1 <= 1.0);
    }

    // load_ui_assets_for_language_with_options applies the readability options.
    let loaded = load_ui_assets_for_language_with_options(
        &mut renderer,
        &data_dir,
        LanguageSetting::Auto,
        TextRenderOptions::new(2.0, true),
    )
    .expect("language assets with readability");
    assert_eq!(loaded.text_scale(), 2.0);
    assert!(loaded.text_contrast());
    assert_eq!(
        loaded.fonts.role(FontRole::Journal, 640).unwrap().scale(),
        2.0
    );
    loaded.release(&mut renderer);
    scaled_assets.release(&mut renderer);
    default_assets.release(&mut renderer);
}

#[test]
fn scaled_and_contrast_screens_render_deterministically_and_reflow() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");

    // Geometry helpers reflow monotonically and stay inside the canvas.
    assert_eq!(
        options_line_rect_for(1.0, 0),
        opensoulbringer::text::options_line_rect(0)
    );
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let rows = 8;
        for index in 0..rows - 1 {
            let a = options_line_rect_for(scale, index);
            let b = options_line_rect_for(scale, index + 1);
            assert!(
                b.y >= a.y + a.height - 1e-3,
                "options rows overlap at {scale}"
            );
        }
        let last = options_line_rect_for(scale, rows - 1);
        assert!(
            last.bottom() < 424.0,
            "options rows fit above footer at {scale}"
        );
        let visible = inventory_visible_rows(scale);
        assert!(visible <= 14 && visible >= 1);
        for index in 0..visible - 1 {
            let a = inventory_row_rect_for(scale, index);
            let b = inventory_row_rect_for(scale, index + 1);
            assert!(
                b.y >= a.bottom() - 1e-3,
                "inventory rows overlap at {scale}"
            );
        }
        let last_inv = inventory_row_rect_for(scale, visible - 1);
        assert!(
            last_inv.bottom() <= 344.0 + 0.01,
            "inventory fits at {scale}"
        );
        for layout in [JournalLayout::Fallback, JournalLayout::Vanilla] {
            let count = journal_visible_entries(scale, layout);
            assert!(count >= 1 && count <= 14);
            for index in 0..count - 1 {
                let a = opensoulbringer::text::journal_entry_rect_for(scale, index);
                let _ = a; // exercised below for each layout
                let (rect_a, rect_b) = match layout {
                    JournalLayout::Fallback => (
                        opensoulbringer::text::journal_entry_rect_for(scale, index),
                        opensoulbringer::text::journal_entry_rect_for(scale, index + 1),
                    ),
                    JournalLayout::Vanilla => (
                        journal_vanilla_entry_rect_for(scale, index),
                        journal_vanilla_entry_rect_for(scale, index + 1),
                    ),
                };
                assert!(
                    rect_b.y >= rect_a.bottom() - 1e-3,
                    "journal rows overlap at {scale} {layout:?}"
                );
            }
        }
        let back = opensoulbringer::text::journal_vanilla_back_rect(scale);
        assert!(back.x >= 0.0 && back.right() <= 640.0 && back.bottom() <= 480.0);
        let close = overlay_close_rect(scale);
        assert!(close.x >= 0.0 && close.right() <= 640.0 && close.bottom() <= 480.0);
    }
    assert!(journal_visible_entries(2.0, JournalLayout::Vanilla) < 14);
    assert!(journal_visible_entries(1.5, JournalLayout::Vanilla) < 14);
    assert!(inventory_visible_rows(2.0) < 14);

    // Pointer hit-testing uses the same scaled rectangles as drawing.
    let effective = default_options();
    let mut stack = ScreenStack::new();
    stack.push(Screen::Options(
        opensoulbringer::app::screens::OptionsState::from_settings(&effective),
    ));
    stack.set_text_scale(2.0);
    let row3 = options_line_rect_for(2.0, 3);
    stack.pointer_click(row3.x + 4.0, row3.y + 4.0);
    match stack.top() {
        Some(Screen::Options(state)) => assert_eq!(state.selected, 3),
        other => panic!("options screen expected, got {other:?}"),
    }
    let mut journal_stack = ScreenStack::new();
    journal_stack.push(Screen::Journal(JournalState::with_layout(
        5,
        JournalLayout::Vanilla,
    )));
    journal_stack.set_text_scale(2.0);
    let entry2 = journal_vanilla_entry_rect_for(2.0, 2);
    journal_stack.pointer_click(entry2.x + 4.0, entry2.y + 4.0);
    match journal_stack.top() {
        Some(Screen::Journal(state)) => {
            assert_eq!(state.selected, 2);
            assert_eq!(
                state.visible_entries(),
                journal_visible_entries(2.0, JournalLayout::Vanilla)
            );
        }
        other => panic!("journal screen expected, got {other:?}"),
    }
    let mut inventory_stack = ScreenStack::new();
    let mut inv_state = InventoryState::new(None, inventory_visible_rows(2.0) + 2);
    inv_state.set_text_scale(2.0);
    inventory_stack.push(Screen::Inventory(inv_state));
    inventory_stack.set_text_scale(2.0);
    let inv_row = inventory_row_rect_for(2.0, 1);
    inventory_stack.pointer_click(inv_row.x + 4.0, inv_row.y + 4.0);
    match inventory_stack.top() {
        Some(Screen::Inventory(state)) => assert_eq!(state.selected, 1),
        other => panic!("inventory screen expected, got {other:?}"),
    }
    let button = inventory_action_button_rect_for(2.0, 0);
    assert!(
        inventory_stack
            .inventory_pointer_action(button.x + 2.0, button.y + 2.0)
            .is_some()
    );

    let options = [
        TextRenderOptions::default(),
        TextRenderOptions::new(1.25, false),
        TextRenderOptions::new(1.5, false),
        TextRenderOptions::new(2.0, false),
        TextRenderOptions::new(1.0, true),
        TextRenderOptions::new(1.5, true),
    ];
    let mut assets_list = Vec::new();
    let mut frames_by_option: Vec<(Vec<(&'static str, RgbaFrame)>, TextRenderOptions)> = Vec::new();
    let menu_state = MainMenuState::new();
    let dialogue = DialogueView::new("Wake up, sir!").with_choices(&["e_optlso", "e_optlsn"]);
    let mut hud = HudView::new(0.6, 0.7);
    hud.enemy_health = Some(0.4);
    hud.message = Some("Empty.".to_owned());
    let options_view = options_view();
    let inventory_view = inventory_view();
    let journal_view = journal_view();
    let spell_view = spell_view();
    let console_view = console_view();

    for text_options in options {
        let assets = TextUiAssets::load_with_options(&mut renderer, &data_dir, text_options)
            .expect("load assets");
        let scale = assets.text_scale();
        let contrast = assets.text_contrast();
        assert_eq!(scale, text_options.scale);
        assert_eq!(contrast, text_options.contrast);

        let mut frames: Vec<(&'static str, RgbaFrame)> = Vec::new();
        frames.push((
            "menu",
            render_main_menu_frame(&mut renderer, &assets, &menu_state).expect("menu frame"),
        ));
        frames.push((
            "dialogue",
            render_dialogue_frame(&mut renderer, &assets, &dialogue).expect("dialogue frame"),
        ));
        frames.push((
            "hud",
            render_hud_frame(&mut renderer, &assets, &hud).expect("hud frame"),
        ));
        frames.push((
            "options",
            render(&mut renderer, |r| {
                draw_options_screen(r, &assets, &options_view).expect("options draw");
            }),
        ));
        frames.push((
            "inventory",
            render(&mut renderer, |r| {
                draw_inventory_screen(r, &assets, &inventory_view).expect("inventory draw");
            }),
        ));
        frames.push((
            "journal",
            render(&mut renderer, |r| {
                draw_journal_screen(r, &assets, &journal_view).expect("journal draw");
            }),
        ));
        frames.push((
            "spell",
            render(&mut renderer, |r| {
                draw_spell_screen(r, &assets, &spell_view).expect("spell draw");
            }),
        ));
        frames.push((
            "console",
            render(&mut renderer, |r| {
                draw_console_overlay(r, &assets, &console_view).expect("console draw");
            }),
        ));
        frames.push((
            "dialogue_log",
            render(&mut renderer, |r| {
                draw_dialogue_log_screen(
                    r,
                    &assets,
                    &[opensoulbringer::dialogue::DialogueHistoryEntry {
                        line_id: "readability_log".to_owned(),
                        speaker: Some("Ash".to_owned()),
                        text: "The ferryman waits by the river.".to_owned(),
                    }],
                )
                .expect("dialogue log draw");
            }),
        ));

        // Every frame is non-empty, deterministic, and repeated draws are
        // byte-identical for nonzero text.
        for (name, frame) in &frames {
            assert!(
                non_black_pixels(frame) > 100,
                "{name} frame should have content at {scale}/{contrast}"
            );
            assert_eq!(frame.width(), 640);
            assert_eq!(frame.height(), 480);
        }
        let repeat_menu =
            render_main_menu_frame(&mut renderer, &assets, &menu_state).expect("repeat menu");
        assert_eq!(frames[0].1, repeat_menu, "menu deterministic");
        let repeat_dialogue =
            render_dialogue_frame(&mut renderer, &assets, &dialogue).expect("repeat dialogue");
        assert_eq!(frames[1].1, repeat_dialogue, "dialogue deterministic");
        let repeat_journal = render(&mut renderer, |r| {
            draw_journal_screen(r, &assets, &journal_view).expect("repeat journal");
        });
        assert_eq!(frames[5].1, repeat_journal, "journal deterministic");

        // Scaled frames differ from the default and preserve text output.
        if text_options.scale > 1.0 || text_options.contrast {
            assert_ne!(
                frames[0].1, frames_by_option[0].0[0].1,
                "menu differs for {text_options:?}"
            );
        }

        frames_by_option.push((frames, text_options));
        assets_list.push(assets);
    }

    // Default is frame 0; compare scales/contrast against it.
    let default_frames = &frames_by_option[0].0;
    let scales = [(1, 1.25f32), (2, 1.5), (3, 2.0), (4, 1.0), (5, 1.5)];
    for &(opt_index, _scale) in &scales {
        let (frames, text_options) = &frames_by_option[opt_index];
        for (index, (name, frame)) in frames.iter().enumerate() {
            if text_options.contrast || text_options.scale != 1.0 {
                assert_ne!(
                    frame, &default_frames[index].1,
                    "{name} frame must differ for {text_options:?}"
                );
            }
        }
    }

    // Scale 2.0 vs 1.5 produce distinct layouts for text screens.
    for index in [0usize, 1, 2, 3, 4, 5, 6, 7] {
        assert_ne!(
            frames_by_option[2].0[index].1, frames_by_option[3].0[index].1,
            "1.5 vs 2.0 should differ for {}",
            frames_by_option[2].0[index].0
        );
    }

    // Journal contrast darkens glyph pixels on the light synthetic parchment.
    let journal_default = &frames_by_option[0].0[5].1;
    let journal_contrast = &frames_by_option[4].0[5].1;
    let dark_default = dark_pixel_count(journal_default, 300);
    let dark_contrast = dark_pixel_count(journal_contrast, 300);
    assert!(
        dark_contrast > dark_default + 200,
        "journal contrast should darken text pixels: default {dark_default}, contrast {dark_contrast}"
    );

    // Dialogue log capacity is derived from scaled metrics and rows stay inside.
    assert_eq!(
        dialogue_log_layout(1.0).visible_rows,
        DIALOGUE_LOG_VISIBLE_ROWS
    );
    for scale in [1.25f32, 1.5, 2.0] {
        let layout = dialogue_log_layout(scale);
        assert!(layout.visible_rows >= 1 && layout.visible_rows <= DIALOGUE_LOG_VISIBLE_ROWS);
        assert_eq!(layout.line_height, 10.0 * scale);
        assert_eq!(layout.row_step, layout.line_height + 2.0);
        let last_bottom = layout.body_top
            + (layout.visible_rows.saturating_sub(1)) as f32 * layout.row_step
            + layout.line_height;
        assert!(
            last_bottom <= 364.0 - 8.0 + 1e-3,
            "dialogue log rows fit inside panel at {scale}: bottom {last_bottom}"
        );
        let panel_bottom = 24.0 + 340.0;
        assert!(layout.title_rect.bottom() <= panel_bottom);
        assert!(layout.title_rect.y >= 24.0);
    }
    // Subtitle contrast options keep their original default plan.
    let contrast_plan = opensoulbringer::text::dialogue_text_contrast_plan(
        SubtitleContrast::Original,
        Rect::new(0.0, 0.0, 10.0, 10.0),
    );
    assert!(contrast_plan.outline_offsets.is_empty() && contrast_plan.backing.is_none());
    let outline_plan = opensoulbringer::text::dialogue_text_contrast_plan(
        SubtitleContrast::Outline,
        Rect::new(0.0, 0.0, 10.0, 10.0),
    );
    assert_eq!(outline_plan.outline_offsets.len(), 8);
    // Dialogue with SubtitleContrast::Backing still works when global contrast is on.
    let mut backing_dialogue = dialogue.clone();
    backing_dialogue.hovered_choice = Some(1);
    let assets = &assets_list[5];
    let frame = render(&mut renderer, |r| {
        draw_dialogue_screen(r, assets, &backing_dialogue).expect("dialogue default options");
    });
    assert!(non_black_pixels(&frame) > 100);

    // Remaining modal screens render at both large scales without panicking.
    let extra_views = [1.5f32, 2.0f32];
    for scale in extra_views {
        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("scaled extra assets");
        let slot_view = SlotListScreenView {
            title: "Load Game".to_owned(),
            subtitle: "Select a save slot".to_owned(),
            rows: (0..6)
                .map(|index| SlotListRowView {
                    slot_label: format!("slot {index}"),
                    name: format!("Saved Game {index}"),
                    details: "level eriv  time 01:02".to_owned(),
                    status: if index == 0 { "Valid" } else { "Empty" }.to_owned(),
                    status_kind: if index == 0 {
                        SlotStatusKind::Valid
                    } else {
                        SlotStatusKind::Empty
                    },
                    selected: index == 0,
                    hovered: index == 1,
                })
                .collect(),
            footer: "Up/Down: select  Enter: confirm  Esc: return".to_owned(),
            footer_warning: false,
            overwrite: Some(opensoulbringer::text::OverwriteConfirmView {
                prompt: "Load this slot?".to_owned(),
                yes_selected: true,
            }),
            name_entry: None,
        };
        let character_view = CharacterScreenView {
            title: "Character - P".to_owned(),
            subtitle: "Stats and vitals".to_owned(),
            stat_rows: (0..5)
                .map(|index| CharacterStatRowView {
                    label: format!("Stat {index}"),
                    value: 10 + index as u16,
                    pending_spent: 0,
                    selected: index == 0,
                    hovered: index == 1,
                    can_increment: true,
                    can_decrement: false,
                    effect: "Improves combat effectiveness in melee.".to_owned(),
                })
                .collect(),
            level_text: "3".to_owned(),
            experience_text: "120".to_owned(),
            points_text: "2".to_owned(),
            hp_text: "45/50".to_owned(),
            mana_text: "12/20".to_owned(),
            defense: 7,
            gold: 123,
            seculorum_text: Some("4".to_owned()),
            status_line: Some("Spent 1 point on Stat 0".to_owned()),
            footer: "Up/Down: select  Left/Right: adjust  Esc: close".to_owned(),
        };
        let game_over_view = GameOverView {
            title: "GAME OVER".to_owned(),
            body: GameOverReason::PlayerDied.body().to_owned(),
            items: ["Retry", "Load Game", "Quit"]
                .iter()
                .enumerate()
                .map(|(index, label)| GameOverItemView {
                    label: (*label).to_owned(),
                    selected: index == 0,
                    hovered: false,
                })
                .collect(),
            footer: "Up/Down: select  Enter: confirm".to_owned(),
        };
        let pause_view = PauseScreenView {
            title: "PAUSED".to_owned(),
            items: [
                ("Resume", true),
                ("Save", false),
                ("Options", false),
                ("Quit", false),
            ]
            .iter()
            .map(|(label, selected)| PauseMenuItemView {
                label: (*label).to_owned(),
                selected: *selected,
                hovered: false,
            })
            .collect(),
            footer: "Up/Down: select  Enter: activate  Esc: resume".to_owned(),
            confirm_quit: Some(opensoulbringer::text::PauseConfirmView {
                prompt: "Save and quit?".to_owned(),
                yes_selected: true,
            }),
        };
        let message_view = MessagePopupView {
            title: "Error loading game!".to_owned(),
            body: "slot 1: missing save slot".to_owned(),
            ok_label: "Ok".to_owned(),
            ok_hovered: true,
        };
        let credits_view = CreditsScreenView {
            title: "Credits & About".to_owned(),
            lines: (0..12)
                .map(|index| format!("Credits line {index}"))
                .collect(),
            footer: "Enter/Esc: back".to_owned(),
        };
        let shop_view = ShopScreenView {
            title: "Buy".to_owned(),
            page_title: "General".to_owned(),
            gold: 420,
            portrait: None,
            rows: (0..25)
                .map(|index| ShopRowView {
                    display_name: format!("Item {index}"),
                    suffix: "12 gp".to_owned(),
                    selected: index == 0,
                    hovered: index == 1,
                    disabled: false,
                })
                .collect(),
            action_buttons: (0..4)
                .map(|index| ShopActionButtonView {
                    label: format!("Action {index}"),
                    selected: index == 0,
                    hovered: false,
                })
                .collect(),
            status_line: Some("Welcome".to_owned()),
        };
        let draws: Vec<(&str, Box<dyn FnOnce(&mut Renderer) + '_>)> = vec![
            (
                "slot_list",
                Box::new(|r| draw_slot_list_screen(r, &assets, &slot_view).expect("slot draw")),
            ),
            (
                "character",
                Box::new(|r| {
                    draw_character_screen(r, &assets, &character_view).expect("char draw")
                }),
            ),
            (
                "game_over",
                Box::new(|r| draw_game_over_screen(r, &assets, &game_over_view).expect("go draw")),
            ),
            (
                "pause",
                Box::new(|r| draw_pause_screen(r, &assets, &pause_view).expect("pause draw")),
            ),
            (
                "message",
                Box::new(|r| draw_message_popup(r, &assets, &message_view).expect("message draw")),
            ),
            (
                "credits",
                Box::new(|r| draw_credits_screen(r, &assets, &credits_view).expect("credits draw")),
            ),
            (
                "shop",
                Box::new(|r| draw_shop_screen(r, &assets, &shop_view).expect("shop draw")),
            ),
        ];
        for (name, draw) in draws {
            let frame = render(&mut renderer, draw);
            assert!(
                non_black_pixels(&frame) > 100,
                "{name} should render at {scale}"
            );
        }
        assets.release(&mut renderer);
    }

    for assets in assets_list {
        assets.release(&mut renderer);
    }
}

#[test]
fn profile_commit_persists_readability_fields_and_default_base() {
    let mut config = Config::parse_toml(
        "schema_version = 1\nprofile = \"default\"\n[profiles.run]\n[profiles.run.qol]\ndialogue_log = false\n",
    )
    .expect("parse")
    .config;
    let before = config.effective_for_profile("run").expect("run before");
    let mut edited = before.clone();
    edited.qol.ui_text_scale = 1.5;
    edited.qol.ui_text_contrast = true;
    config
        .commit_effective_changes("run", &before, &edited)
        .expect("commit profile");
    let run_qol = config
        .profiles
        .get("run")
        .expect("run profile")
        .qol
        .as_ref()
        .expect("run qol override");
    assert_eq!(run_qol.ui_text_scale, Some(1.5));
    assert_eq!(run_qol.ui_text_contrast, Some(true));
    // Base section remains untouched when committing a profile override.
    assert_eq!(config.qol.ui_text_scale, 1.0);
    assert!(!config.qol.ui_text_contrast);
    let resolved_run = config.effective_for_profile("run").expect("run after");
    assert_eq!(resolved_run.qol.ui_text_scale, 1.5);
    assert!(resolved_run.qol.ui_text_contrast);

    // Default profile commits into the base `[qol]` section.
    let before_default = config
        .effective_for_profile("default")
        .expect("default before");
    let mut edited_default = before_default.clone();
    edited_default.qol.ui_text_scale = 1.25;
    edited_default.qol.ui_text_contrast = true;
    config
        .commit_effective_changes("default", &before_default, &edited_default)
        .expect("commit base");
    assert_eq!(config.qol.ui_text_scale, 1.25);
    assert!(config.qol.ui_text_contrast);
    let round_trip = Config::parse_toml(&config.to_toml_string().expect("toml"))
        .expect("reparse")
        .config
        .effective_for_profile("run")
        .expect("run roundtrip");
    assert_eq!(round_trip.qol.ui_text_scale, 1.5);
    assert!(round_trip.qol.ui_text_contrast);
    assert_eq!(
        round_trip.qol.ui_text_scale, edited.qol.ui_text_scale,
        "profile readability scale persists"
    );
}

#[test]
fn slot_and_spell_rows_contain_text_and_match_scaled_hit_testing() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let spell_panel = SpellPanelState {
        school: "Fire".to_owned(),
        fields: Vec::new(),
        active: true,
        request_count: 1,
    };

    for scale in [1.25f32, 1.5, 2.0] {
        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("scaled assets");
        let name_style = TextStyle::left();
        let detail_style = TextStyle::left();
        for index in 0..6 {
            let row = slot_row_rect_for(scale, index);
            let (name_rect, detail_rect) = slot_row_text_rects_for(scale, index);
            assert!(row.x >= 0.0 && row.right() <= 640.0 && row.y >= 0.0 && row.bottom() <= 480.0);
            for (label, rect) in [("name", name_rect), ("detail", detail_rect)] {
                assert!(
                    rect.x >= row.x - 1e-3
                        && rect.right() <= row.right() + 1e-3
                        && rect.y >= row.y - 1e-3
                        && rect.bottom() <= row.bottom() + 1e-3,
                    "slot {label} {rect:?} leaves row {row:?} at {scale}"
                );
            }
            assert!(
                detail_rect.y >= name_rect.bottom() - 1e-3,
                "slot name/detail overlap at {scale}"
            );
            assert!(
                text_role_fits_layout(
                    &assets,
                    FontRole::MainMenu,
                    "Saved Game 0",
                    name_rect,
                    &name_style
                ),
                "slot name fits at {scale}"
            );
            assert!(
                text_role_fits_layout(
                    &assets,
                    FontRole::Interface,
                    "level eriv  time 01:02",
                    detail_rect,
                    &detail_style
                ),
                "slot detail fits at {scale}"
            );
            if index + 1 < 6 {
                let next = slot_row_rect_for(scale, index + 1);
                assert!(
                    next.y >= row.bottom() - 1e-3,
                    "slot row boxes overlap at {scale}"
                );
            }
        }

        let visible_spells = spell_visible_rows(scale);
        assert!(
            (1..=5).contains(&visible_spells),
            "spell visible rows {visible_spells} at {scale}"
        );
        if scale == 2.0 {
            assert_eq!(visible_spells, 3);
        }
        let spell_name_style = TextStyle::left();
        for index in 0..visible_spells {
            let row = spell_row_rect_for(scale, index);
            let (name_rect, cost_rect) = spell_row_text_rects_for(scale, index);
            assert!(
                row.x >= SPELL_LIST_RECT.x - 1e-3
                    && row.right() <= SPELL_LIST_RECT.right() + 1e-3
                    && row.y >= SPELL_LIST_RECT.y - 1e-3
                    && row.bottom() <= SPELL_LIST_RECT.bottom() + 1e-3,
                "spell row {index} {row:?} leaves list at {scale}"
            );
            assert!(name_rect.y >= row.y - 1e-3);
            assert!(cost_rect.bottom() <= row.bottom() + 1e-3);
            assert!(
                cost_rect.y >= name_rect.bottom() - 1e-3,
                "spell name/cost overlap at {scale}"
            );
            assert!(
                text_role_fits_layout(
                    &assets,
                    FontRole::Interface,
                    "Greater Fire Bolt",
                    name_rect,
                    &spell_name_style
                ),
                "long spell name fits at {scale} in {name_rect:?}"
            );
            let cost = "6 mana (not learned)";
            assert!(
                text_role_fits_layout(
                    &assets,
                    FontRole::Interface,
                    cost,
                    cost_rect,
                    &spell_name_style
                ),
                "spell cost fits at {scale}"
            );
            if index + 1 < visible_spells {
                let next = spell_row_rect_for(scale, index + 1);
                assert!(
                    next.y >= row.bottom() - 1e-3,
                    "spell row boxes overlap at {scale}"
                );
            }
        }

        let mut state = SpellState::new(&spell_panel);
        state.set_row_count(7);
        state.set_text_scale(scale);
        assert_eq!(state.visible_rows(), visible_spells);
        state.select_index(6);
        assert_eq!(state.scroll_top, 7 - visible_spells);
        let mut stack = ScreenStack::new();
        stack.push(Screen::Spell(state));
        stack.set_text_scale(scale);
        let click_row = spell_row_rect_for(scale, 0);
        stack.pointer_click(click_row.x + 2.0, click_row.y + 2.0);
        match stack.top() {
            Some(Screen::Spell(state)) => {
                assert_eq!(state.selected, 7 - visible_spells);
                assert_eq!(state.hovered, Some(7 - visible_spells));
            }
            other => panic!("spell screen expected, got {other:?}"),
        }
        assets.release(&mut renderer);
    }
}

fn console_session(fixture: &Fixture) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(133)
            .without_scripts(),
    )
    .expect("console session");
    session.load_map("demo").expect("load demo");
    session
}

fn submit_console_command(
    console: &mut DebugConsoleState,
    session: &mut GameSession,
    command: &str,
) {
    console.handle_key(
        winit::keyboard::KeyCode::KeyA,
        Some(command),
        false,
        session,
    );
    console.handle_key(winit::keyboard::KeyCode::Enter, None, false, session);
}

#[test]
fn console_capacity_and_paging_match_renderer_without_skipped_lines() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut session = console_session(&fixture);
    let mut console = DebugConsoleState::new();
    console.open();
    for index in 0..30 {
        let command = if index % 2 == 0 {
            "history 1"
        } else {
            "history 2"
        };
        submit_console_command(&mut console, &mut session, command);
    }
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    for scale in [1.25f32, 1.5, 2.0] {
        let expected = console_visible_lines_for_scale(scale);
        let layout = console_layout_for_scale(scale);
        assert_eq!(layout.visible_lines, expected);
        assert!(expected >= 1 && expected <= 10);
        if scale == 2.0 {
            assert_eq!(expected, 5);
        }
        console.set_text_scale(scale);
        assert_eq!(console.text_scale(), scale);
        assert_eq!(console.visible_lines(), expected);
        console.open(); // resets scroll to bottom, keeps output
        let bottom = console.view();
        assert_eq!(
            bottom.lines.len(),
            expected,
            "view capacity matches renderer at {scale}"
        );
        let total = bottom.max_scroll + bottom.lines.len();
        assert!(total > expected * 2, "need several pages: total {total}");
        assert_eq!(bottom.scroll, 0);
        assert_eq!(bottom.max_scroll, total - expected);
        assert_eq!(bottom.hidden_above, total - expected);

        // One PageUp/PageDown step moves by exactly the rendered capacity.
        console.handle_key(winit::keyboard::KeyCode::PageUp, None, false, &mut session);
        let paged = console.view();
        assert_eq!(paged.scroll, expected);
        console.handle_key(
            winit::keyboard::KeyCode::PageDown,
            None,
            false,
            &mut session,
        );
        assert_eq!(console.view().scroll, 0);

        // Page through every line from bottom to top; each page is contiguous
        // with the previous page (no gaps/skips).
        let mut view = console.view();
        let mut covered_start = total - view.lines.len();
        let mut pages = 0usize;
        loop {
            assert_eq!(view.lines.len(), expected);
            let page_end = total - view.scroll;
            let page_start = page_end - view.lines.len();
            assert_eq!(view.hidden_above, page_start);
            assert_eq!(view.max_scroll, total - expected);
            assert!(
                page_end >= covered_start,
                "console page skipped lines at {scale}: page_end {page_end} < covered {covered_start}"
            );
            covered_start = covered_start.min(page_start);
            pages += 1;
            assert!(pages < 100, "paging loop must terminate");
            if view.scroll >= view.max_scroll {
                break;
            }
            console.handle_key(winit::keyboard::KeyCode::PageUp, None, true, &mut session);
            let next = console.view();
            assert!(
                next.scroll > view.scroll,
                "PageUp must advance scroll at {scale}: {} -> {}",
                view.scroll,
                next.scroll
            );
            view = next;
        }
        assert_eq!(
            covered_start, 0,
            "all console output lines covered at {scale}"
        );
        assert_eq!(view.scroll, total - expected);
        assert_eq!(view.hidden_above, 0);

        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("console assets");
        let frame = render(&mut renderer, |r| {
            draw_console_overlay(r, &assets, &bottom).expect("console overlay draw");
        });
        assert!(non_black_pixels(&frame) > 100);
        assert_eq!(
            console_layout_for_scale(scale).visible_lines,
            bottom.lines.len()
        );
        assets.release(&mut renderer);
    }
}

#[test]
fn main_menu_copyright_and_prompts_fit_at_scales() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    for scale in [1.25f32, 1.5, 2.0] {
        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("prompt assets");
        let font = assets.fonts.role(FontRole::MainMenu, 640).unwrap();
        let copyright = assets.localizer.resolve("e_pancop");
        assert!(copyright.contains("Infogrames"));
        let copyright_rect = main_menu_copyright_rect(font, &copyright, scale);
        assert!(
            copyright_rect.x >= 0.0
                && copyright_rect.y >= 0.0
                && copyright_rect.right() <= 640.0 + 1e-3
                && copyright_rect.bottom() <= 480.0 + 1e-3,
            "copyright rect {copyright_rect:?} leaves canvas at {scale}"
        );
        let copyright_layout = layout_text(font, &copyright, copyright_rect, &TextStyle::right());
        assert_eq!(
            copyright_layout.visible_lines, copyright_layout.total_lines,
            "all copyright lines visible at {scale}"
        );
        assert!(!copyright_layout.overflow);
        assert!(
            copyright_layout.height <= copyright_rect.height + 1e-3,
            "copyright height {} > rect {} at {scale}",
            copyright_layout.height,
            copyright_rect.height
        );
        if scale == 2.0 {
            assert!(
                copyright_layout.total_lines >= 2,
                "long copyright must wrap to multiple lines at 2.0"
            );
        }

        // Quit prompt: long localized prompt fits inside the prompt area and
        // both buttons keep their fitted labels within the base hit rects.
        let mut quit_state = MainMenuState::with_selected(4);
        assert_eq!(quit_state.key_enter(), None);
        assert!(quit_state.quit_confirm_open());
        let quit_frame =
            render_main_menu_frame(&mut renderer, &assets, &quit_state).expect("quit frame");
        assert!(non_black_pixels(&quit_frame) > 100);
        let panel = Rect::from_min_max(200.0, 146.0, 440.0, 296.0);
        let prompt = assets.localizer.resolve("e_optqt2");
        let prompt_rect = Rect::new(
            panel.x + 8.0,
            panel.y + 8.0,
            panel.width - 16.0,
            (UI_LAYOUT.main_menu.quit_yes.y - 4.0 - (panel.y + 8.0)).max(20.0),
        );
        let prompt_style = TextStyle::centered().with_color(Color::WHITE);
        let role = choose_text_role(
            &assets,
            FontRole::MainMenu,
            FontRole::Interface,
            &prompt,
            prompt_rect,
            &prompt_style,
        );
        assert!(
            text_role_fits_layout(&assets, role, &prompt, prompt_rect, &prompt_style),
            "quit prompt fits at {scale} in {prompt_rect:?}"
        );
        assert!(prompt_rect.y >= panel.y && prompt_rect.bottom() < UI_LAYOUT.main_menu.quit_yes.y);
        for (rect, key) in [
            (UI_LAYOUT.main_menu.quit_yes, "e_optlso"),
            (UI_LAYOUT.main_menu.quit_no, "e_optlsn"),
        ] {
            let label = assets.localizer.resolve(key);
            let style = TextStyle::centered().with_color(Color::WHITE);
            let role = choose_text_role(
                &assets,
                FontRole::MainMenu,
                FontRole::Interface,
                &label,
                rect,
                &style,
            );
            assert!(
                text_role_fits_layout(&assets, role, &label, rect, &style),
                "quit button '{label}' fits at {scale} in {rect:?}"
            );
        }

        // Confirmation prompts (overwrite and pause quit) fit above buttons.
        let confirm_cases = [
            (
                OVERWRITE_PANEL_RECT,
                overwrite_yes_rect(scale),
                overwrite_no_rect(scale),
                "Overwrite this save slot with the new game?",
                "save overwrite prompt",
            ),
            (
                PAUSE_CONFIRM_PANEL_RECT,
                pause_quit_yes_rect(scale),
                pause_quit_no_rect(scale),
                "Save and quit?",
                "pause quit prompt",
            ),
        ];
        for (panel, yes, no, prompt, label) in confirm_cases {
            assert!(
                yes.x >= panel.x
                    && yes.right() <= panel.right()
                    && yes.y >= panel.y
                    && yes.bottom() <= panel.bottom(),
                "{label} yes button {yes:?} leaves panel {panel:?} at {scale}"
            );
            assert!(
                no.x >= panel.x
                    && no.right() <= panel.right()
                    && no.y >= panel.y
                    && no.bottom() <= panel.bottom(),
                "{label} no button {no:?} leaves panel {panel:?} at {scale}"
            );
            let prompt_rect = confirm_prompt_rect(scale, panel, yes, no);
            assert!(prompt_rect.y >= panel.y);
            assert!(prompt_rect.bottom() <= yes.y.min(no.y) - 4.0 + 1e-3);
            let style = TextStyle::centered().with_color(Color::WHITE);
            let role = choose_text_role(
                &assets,
                FontRole::MainMenu,
                FontRole::Interface,
                prompt,
                prompt_rect,
                &style,
            );
            assert!(
                text_role_fits_layout(&assets, role, prompt, prompt_rect, &style),
                "{label} fits at {scale} in {prompt_rect:?}"
            );
        }

        // Name-entry hint wraps and fits inside the panel.
        let hint = "Type a name (12 max), Enter: confirm, Backspace: delete, Esc: cancel";
        let name_panel = opensoulbringer::text::name_entry_panel_rect(scale);
        assert!(
            name_panel.x >= 0.0
                && name_panel.right() <= 640.0
                && name_panel.y >= 0.0
                && name_panel.bottom() <= 480.0,
            "name-entry panel {name_panel:?} leaves canvas at {scale}"
        );
        let hint_rect = name_entry_hint_rect(scale);
        assert!(
            hint_rect.x >= name_panel.x
                && hint_rect.right() <= name_panel.right()
                && hint_rect.y >= name_panel.y
                && hint_rect.bottom() <= name_panel.bottom(),
            "name hint rect {hint_rect:?} leaves panel {name_panel:?} at {scale}"
        );
        let hint_style = TextStyle::centered().with_color(Color::WHITE);
        assert!(
            text_role_fits_layout(&assets, FontRole::Interface, hint, hint_rect, &hint_style),
            "name-entry hint fits at {scale} in {hint_rect:?}"
        );
        let hint_layout = layout_text(
            assets.fonts.role(FontRole::Interface, 640).unwrap(),
            hint,
            hint_rect,
            &hint_style,
        );
        if scale == 2.0 {
            assert!(hint_layout.total_lines >= 2);
        }

        // Message popup title/body fit above the Ok button; Ok stays in panel.
        let ok_rect = message_ok_rect(scale);
        assert!(
            ok_rect.x >= MESSAGE_PANEL_RECT.x
                && ok_rect.right() <= MESSAGE_PANEL_RECT.right()
                && ok_rect.y >= MESSAGE_PANEL_RECT.y
                && ok_rect.bottom() <= MESSAGE_PANEL_RECT.bottom(),
            "message Ok button {ok_rect:?} leaves panel at {scale}"
        );
        let title = "Error loading game!";
        let title_rect = message_popup_title_rect(scale);
        let title_style = TextStyle::centered().with_color(Color::WHITE);
        let title_role = choose_text_role(
            &assets,
            FontRole::MainMenu,
            FontRole::Interface,
            title,
            title_rect,
            &title_style,
        );
        assert!(
            text_role_fits_layout(&assets, title_role, title, title_rect, &title_style),
            "message title fits at {scale} in {title_rect:?}"
        );
        let body = "slot 1: missing save slot; the save could not be loaded.";
        let body_rect = message_popup_body_rect(scale);
        assert!(body_rect.y >= title_rect.bottom());
        assert!(body_rect.bottom() <= ok_rect.y - 4.0 + 1e-3);
        let body_style = TextStyle::left().with_color(Color::WHITE);
        assert!(
            text_role_fits_layout(&assets, FontRole::Interface, body, body_rect, &body_style),
            "message body fits at {scale} in {body_rect:?}"
        );
        let sm = MessagePopupView {
            title: title.to_owned(),
            body: body.to_owned(),
            ok_label: "Ok".to_owned(),
            ok_hovered: true,
        };
        let frame = render(&mut renderer, |r| {
            draw_message_popup(r, &assets, &sm).expect("message popup");
        });
        assert!(non_black_pixels(&frame) > 100);
        assets.release(&mut renderer);
    }
}

#[test]
fn shop_buttons_and_hud_message_boxes_reflow_with_scaled_layout() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let message = "The quick brown fox jumps over the lazy dog near the river bank.";
    let shop_view = ShopScreenView {
        title: "Buy".to_owned(),
        page_title: "General".to_owned(),
        gold: 420,
        portrait: None,
        rows: (0..25)
            .map(|index| ShopRowView {
                display_name: format!("Item {index}"),
                suffix: "12 gp".to_owned(),
                selected: index == 0,
                hovered: index == 1,
                disabled: false,
            })
            .collect(),
        action_buttons: ["Buy Item", "Sell Item", "Identify", "Exit"]
            .iter()
            .map(|label| ShopActionButtonView {
                label: (*label).to_owned(),
                selected: false,
                hovered: false,
            })
            .collect(),
        status_line: Some("Welcome".to_owned()),
    };
    for scale in [1.25f32, 1.5, 2.0] {
        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("shop assets");
        let mut previous: Option<Rect> = None;
        for index in 0..4 {
            let rect = shop_action_button_rect_for(scale, index);
            assert!(
                rect.x >= 0.0
                    && rect.right() <= 640.0
                    && rect.y >= 200.0
                    && rect.bottom() <= SHOP_STATUS_RECT.y + 1e-3,
                "shop action button {index} {rect:?} overlaps status/outside at {scale}"
            );
            if let Some(prev) = previous {
                assert!(
                    rect.y >= prev.bottom() + 1.0 - 1e-3,
                    "shop action buttons overlap at {scale}: {prev:?} vs {rect:?}"
                );
            }
            previous = Some(rect);
            let label = ["Buy Item", "Sell Item", "Identify", "Exit"][index];
            let style = TextStyle::centered().with_color(Color::WHITE);
            let role = choose_text_role(
                &assets,
                FontRole::MainMenu,
                FontRole::Interface,
                label,
                rect,
                &style,
            );
            assert!(
                text_role_fits_layout(&assets, role, label, rect, &style),
                "shop action label '{label}' fits at {scale} in {rect:?}"
            );
        }
        let frame = render(&mut renderer, |r| {
            draw_shop_screen(r, &assets, &shop_view).expect("shop screen");
        });
        for index in 0..4 {
            let rect = shop_action_button_rect_for(scale, index);
            let pixel = frame
                .pixel(rect.x.round() as u32, rect.y.round() as u32)
                .expect("button border pixel");
            assert!(
                pixel[0] > pixel[2] + 30 && pixel[1] > pixel[2],
                "fallback shop button border should draw at scaled rect {index} at {scale}: {pixel:?}"
            );
        }
        let mut shop = ShopState {
            shop_id: "test".to_owned(),
            keeper: "keeper".to_owned(),
            portrait: None,
            mode: ShopMode::BuySell,
            page: ShopPage::Buy,
            selected: 0,
            hovered: None,
            hovered_button: None,
            scroll_top: 0,
            row_count: 0,
            status: None,
            request_count: 0,
        };
        let click = shop_action_button_rect_for(scale, 1);
        assert_eq!(
            shop.pointer_click_scaled(click.x + 2.0, click.y + 2.0, scale),
            Some(ShopScreenAction::ActivateButton(1)),
            "shop hit-testing matches scaled action rect at {scale}"
        );

        // HUD/message box heights cover every wrapped line.
        for box_width in [360.0f32, 560.0] {
            let (box_rect, text_rect) =
                scaled_hud_message_box_rects(&assets, message, box_width, 412.0);
            assert!((box_rect.bottom() - 412.0).abs() < 1e-3);
            assert!(box_rect.y >= 0.0 && box_rect.x >= 0.0 && box_rect.right() <= 640.0);
            assert!(
                text_rect.x >= box_rect.x - 1e-3
                    && text_rect.right() <= box_rect.right() + 1e-3
                    && text_rect.y >= box_rect.y - 1e-3
                    && text_rect.bottom() <= box_rect.bottom() + 1e-3
            );
            let font = assets.fonts.role(FontRole::Tooltip, 640).unwrap();
            let style = TextStyle::centered();
            let layout = layout_text(font, message, text_rect, &style);
            assert!(
                layout.total_lines >= 1 && layout.visible_lines == layout.total_lines,
                "HUD message lines visible at {scale}: {:?}",
                layout.lines.len()
            );
            assert!(!layout.overflow);
            assert!(
                layout.height <= text_rect.height + 1e-3,
                "HUD message height {} > text rect {} at {scale}/{box_width}",
                layout.height,
                text_rect.height
            );
            if scale == 2.0 && box_width == 360.0 {
                assert!(layout.total_lines >= 2, "long HUD message wraps at 2.0");
            }
        }
        assets.release(&mut renderer);
    }
}

#[test]
fn status_line_box_grows_with_wrapped_text_and_preserves_default_rect() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let default_assets = TextUiAssets::load(&mut renderer, &data_dir).expect("default assets");
    let long_text = "Loaded eriv: the old ferryman waits beside the river crossing with a lantern while the party checks the map.";
    for text in ["Saved slot 1", long_text] {
        let (rect, inner) = status_line_rects_for(&default_assets, text);
        assert_eq!(rect, Rect::new(40.0, 430.0, 560.0, 36.0));
        assert_eq!(inner, Rect::new(46.0, 434.0, 548.0, 28.0));
    }
    default_assets.release(&mut renderer);

    for scale in [1.25f32, 1.5, 2.0] {
        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("status assets");
        let short = "Saved slot 1";
        let (short_rect, short_inner) = status_line_rects_for(&assets, short);
        assert_eq!(short_rect, Rect::new(40.0, 430.0, 560.0, 36.0));
        assert_eq!(short_inner, Rect::new(46.0, 434.0, 548.0, 28.0));

        let (rect, inner) = status_line_rects_for(&assets, long_text);
        assert!(rect.x >= 0.0 && rect.right() <= 640.0);
        assert!(rect.y >= 0.0 && rect.bottom() <= 480.0);
        assert!((rect.bottom() - 466.0).abs() < 1e-3);
        assert!(rect.height >= 36.0);
        assert!(inner.x >= rect.x && inner.right() <= rect.right());
        assert!(inner.y >= rect.y && inner.bottom() <= rect.bottom());
        let font = assets.fonts.role(FontRole::Interface, 640).unwrap();
        let style = TextStyle::centered();
        let layout = layout_text(font, long_text, inner, &style);
        if scale == 2.0 {
            assert!(layout.total_lines >= 2, "long status message wraps at 2.0");
        }
        assert_eq!(
            layout.visible_lines, layout.total_lines,
            "status lines visible at {scale}"
        );
        assert!(!layout.overflow);
        assert!(layout.height <= inner.height + 1e-3);

        // Very long text clamps at the canvas top instead of going off-canvas.
        let very_long = long_text.repeat(20);
        let (clamped_rect, clamped_inner) = status_line_rects_for(&assets, &very_long);
        assert!(clamped_rect.y >= 0.0);
        assert!(clamped_rect.bottom() <= 480.0);
        assert!(clamped_rect.height <= 466.0);
        assert!(clamped_inner.y >= clamped_rect.y);
        assert!(clamped_inner.bottom() <= clamped_rect.bottom());
        let frame = render(&mut renderer, |r| {
            r.draw_ui_rect(clamped_rect, Color::BLACK).expect("box");
            draw_role_text(
                r,
                &assets,
                FontRole::Interface,
                640,
                &very_long,
                clamped_inner,
                &TextStyle::centered(),
            )
            .expect("status text");
        });
        assert!(non_black_pixels(&frame) > 100);
        assets.release(&mut renderer);
    }
}

#[test]
fn session_hud_message_overlay_box_fits_wrapped_text_at_scales() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(133)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    let message = "The old ferryman waits beside the river crossing with a lantern.";
    session
        .execute_action("Message", &[message, "20"])
        .expect("Message action");
    assert!(opensoulbringer::app::common::hud_visible_from_session(
        &session
    ));
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    for scale in [1.25f32, 1.5, 2.0] {
        let assets = TextUiAssets::load_with_options(
            &mut renderer,
            &data_dir,
            TextRenderOptions::new(scale, false),
        )
        .expect("overlay assets");
        let frame = render(&mut renderer, |r| {
            draw_hud_message_overlay(r, &session, Some(&assets)).expect("hud overlay");
        });
        assert!(non_black_pixels(&frame) > 100);
        let (box_rect, text_rect) = scaled_hud_message_box_rects(&assets, message, 360.0, 412.0);
        assert!((box_rect.bottom() - 412.0).abs() < 1e-3);
        let font = assets.fonts.role(FontRole::Tooltip, 640).unwrap();
        let layout = layout_text(font, message, text_rect, &TextStyle::centered());
        assert_eq!(layout.visible_lines, layout.total_lines);
        assert!(!layout.overflow);
        assert!(layout.height <= text_rect.height + 1e-3);
        let repeat = render(&mut renderer, |r| {
            draw_hud_message_overlay(r, &session, Some(&assets)).expect("repeat hud overlay");
        });
        assert_eq!(
            frame, repeat,
            "session HUD overlay deterministic at {scale}"
        );
        assets.release(&mut renderer);
    }
}

#[test]
fn contrast_frames_differ_for_journal_hud_choices_and_options() {
    let fixture = Fixture::new();
    let data_dir = synthetic_asset_dir(&fixture);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let default_assets = TextUiAssets::load(&mut renderer, &data_dir).expect("default assets");
    assert!(default_assets.text_options().is_default());
    let contrast_assets = TextUiAssets::load_with_options(
        &mut renderer,
        &data_dir,
        TextRenderOptions::new(1.0, true),
    )
    .expect("contrast assets");
    assert!(contrast_assets.text_contrast());
    assert_eq!(contrast_assets.text_scale(), 1.0);

    let dialogue = DialogueView::new("Wake up, sir!").with_choices(&["e_optlso", "e_optlsn"]);
    let mut hud = HudView::new(1.0, 0.5);
    hud.message = Some("Empty.".to_owned());
    let journal = journal_view();
    let options = options_view();

    let render_all = |renderer: &mut Renderer, assets: &TextUiAssets| {
        let hud_frame = render_hud_frame(renderer, assets, &hud).expect("hud frame");
        let journal_frame = render(renderer, |r| {
            draw_journal_screen(r, assets, &journal).expect("journal");
        });
        let options_frame = render(renderer, |r| {
            draw_options_screen(r, assets, &options).expect("options");
        });
        let menu_frame =
            render_main_menu_frame(renderer, assets, &MainMenuState::new()).expect("menu frame");
        let dialogue_frame = render(renderer, |r| {
            draw_dialogue_screen(r, assets, &dialogue).expect("dialogue");
        });
        let choices_only = DialogueView {
            text: String::new(),
            speaker_left: false,
            choices: vec!["e_optlso".to_owned(), "e_optlsn".to_owned()],
            hovered_choice: Some(0),
            portrait_texture: None,
        };
        let choice_frame = render(renderer, |r| {
            draw_dialogue_screen(r, assets, &choices_only).expect("choices");
        });
        (
            hud_frame,
            journal_frame,
            options_frame,
            menu_frame,
            dialogue_frame,
            choice_frame,
        )
    };
    let default_frames = render_all(&mut renderer, &default_assets);
    let contrast_frames = render_all(&mut renderer, &contrast_assets);
    // Default repeated render is byte-identical.
    let repeat_default = render_all(&mut renderer, &default_assets);
    assert_eq!(
        default_frames, repeat_default,
        "default contrast path unchanged"
    );

    // With global contrast on, SubtitleContrast::Outline must not add a second
    // 8-pass shadow copy; Backing still adds its rectangle.
    let render_dialogue_options =
        |renderer: &mut Renderer, assets: &TextUiAssets, options: DialogueRenderOptions| {
            renderer.begin_frame().expect("begin frame");
            renderer.clear(Color::BLACK).expect("clear");
            draw_dialogue_screen_with_options(renderer, assets, &dialogue, &options)
                .expect("draw dialogue options");
            renderer.end_frame().expect("end frame")
        };
    let contrast_plain = render_dialogue_options(
        &mut renderer,
        &contrast_assets,
        DialogueRenderOptions::default(),
    );
    let contrast_outline = render_dialogue_options(
        &mut renderer,
        &contrast_assets,
        DialogueRenderOptions::with_contrast(SubtitleContrast::Outline),
    );
    let contrast_backing = render_dialogue_options(
        &mut renderer,
        &contrast_assets,
        DialogueRenderOptions::with_contrast(SubtitleContrast::Backing),
    );
    assert_eq!(
        contrast_plain, contrast_outline,
        "global contrast replaces the subtitle outline pass"
    );
    assert_ne!(
        contrast_plain, contrast_backing,
        "subtitle backing still paints its rectangle"
    );
    let default_plain = render_dialogue_options(
        &mut renderer,
        &default_assets,
        DialogueRenderOptions::default(),
    );
    let default_outline = render_dialogue_options(
        &mut renderer,
        &default_assets,
        DialogueRenderOptions::with_contrast(SubtitleContrast::Outline),
    );
    assert_ne!(
        default_plain, default_outline,
        "default subtitle contrast outline still works"
    );
    for (name, default, contrast) in [
        ("hud", &default_frames.0, &contrast_frames.0),
        ("journal", &default_frames.1, &contrast_frames.1),
        ("options", &default_frames.2, &contrast_frames.2),
        ("menu", &default_frames.3, &contrast_frames.3),
        ("dialogue", &default_frames.4, &contrast_frames.4),
        ("choices", &default_frames.5, &contrast_frames.5),
    ] {
        assert_ne!(default, contrast, "{name} contrast frame should differ");
        assert!(
            non_black_pixels(contrast) > 100,
            "{name} contrast non-empty"
        );
    }
    // Journal facts: the default frame is the vanilla parchment path.
    let mut ordered = journal.clone();
    ordered.body_scroll = 2;
    let limit = opensoulbringer::text::journal_body_scroll_limit(
        &default_assets,
        JournalLayout::Vanilla,
        &journal,
    );
    assert!(limit > 0, "long journal body should scroll");
    let scaled_journal = render(&mut renderer, |r| {
        draw_journal_screen(r, &default_assets, &ordered).expect("scrolled journal");
    });
    let baseline_journal = default_frames.1.clone();
    assert_ne!(baseline_journal, scaled_journal);
    // DialogueRenderOptions default keeps the original plan.
    assert!(DialogueRenderOptions::default().is_default());
    assert!(!DialogueRenderOptions::with_contrast(SubtitleContrast::Outline).is_default());
    // Layout uses documented UI_LAYOUT fallback box; no panic.
    let _ = UI_LAYOUT.dialogue.text_box;
    let _ = TextStyle::left();
    let _ = Color::WHITE;

    default_assets.release(&mut renderer);
    contrast_assets.release(&mut renderer);
}

// Keep the imported view structs exercised even if a future refactor removes
// one screen from the main loop above.
#[allow(dead_code)]
fn _type_checks() {
    let _ = std::mem::size_of::<JournalState>();
    let _ = std::mem::size_of::<JournalScreenView>();
    let _ = std::mem::size_of::<SpellScreenView>();
}
