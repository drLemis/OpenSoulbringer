//! Default Phase 5.1 text/UI tests using synthetic fonts, pages, and palettes.
//!
//! These tests do not require the original game data. Real-data tests live in
//! `tests/text_real_data.rs` and are ignored unless `SOULBRINGER_GAME_DIR` is
//! set.

#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use common::Fixture;
use opensoulbringer::app::common::draw_session_overlays;
use opensoulbringer::config::SubtitleContrast;
use opensoulbringer::data::lang::parse_uni;
use opensoulbringer::renderer::{Color, Rect, RenderConfig, Renderer, UvRect};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    DialogueRenderOptions, DialogueView, FNT_RECORD_MARKER, FNT_RECORD_TAIL, FontAtlas, FontRole,
    FontSet, GlyphPage, GlyphPages, HudView, Localizer, MainMenuAction, MainMenuState,
    PAGE_FILE_BYTES, PALETTE_BYTES, Palette, QUAD_PIXEL_BIAS, TextAlign, TextError, TextStyle,
    TextUiAssets, UI_HEIGHT, UI_LAYOUT, UI_WIDTH, UV_TEXEL_BIAS, dialogue_screen_rects, draw_layout,
    draw_dialogue_screen_with_options, layout_text, localize, measure_line, measure_text,
    measure_word, page_uv_biased, page_uv_unbiased, parse_fnt, render_dialogue_frame,
    render_hud_frame, render_main_menu_frame, uv_from_inclusive_pixels,
};

#[derive(Debug, Clone, Copy)]
struct TestGlyph {
    code: u16,
    material: i32,
    u: i32,
    v: i32,
    width: i32,
    height: i32,
    rotated: i32,
    y_offset: i16,
}

impl TestGlyph {
    const fn new(
        code: u16,
        material: i32,
        u: i32,
        v: i32,
        width: i32,
        height: i32,
        y_offset: i16,
    ) -> Self {
        Self {
            code,
            material,
            u,
            v,
            width,
            height,
            rotated: 0,
            y_offset,
        }
    }
}

fn push_record(bytes: &mut Vec<u8>, glyph: &TestGlyph) {
    push_raw_record(
        bytes,
        glyph.code,
        FNT_RECORD_MARKER,
        glyph.material,
        glyph.u,
        glyph.v,
        glyph.width,
        glyph.height,
        glyph.rotated,
        glyph.y_offset,
        FNT_RECORD_TAIL,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_raw_record(
    bytes: &mut Vec<u8>,
    code: u16,
    marker: u16,
    material: i32,
    u: i32,
    v: i32,
    width: i32,
    height: i32,
    rotated: i32,
    y_offset: i16,
    tail: u16,
) {
    bytes.extend_from_slice(&code.to_le_bytes());
    bytes.extend_from_slice(&marker.to_le_bytes());
    bytes.extend_from_slice(&material.to_le_bytes());
    bytes.extend_from_slice(&u.to_le_bytes());
    bytes.extend_from_slice(&v.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&rotated.to_le_bytes());
    bytes.extend_from_slice(&y_offset.to_le_bytes());
    bytes.extend_from_slice(&tail.to_le_bytes());
}

fn build_fnt(glyphs: &[TestGlyph], kerning: Option<&[(u16, &[(u16, i32)])]>) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(glyphs.len() as u16).to_le_bytes());
    for glyph in glyphs {
        push_record(&mut bytes, glyph);
    }
    if let Some(groups) = kerning {
        bytes.extend_from_slice(&(groups.len() as u16).to_le_bytes());
        for (_, pairs) in groups {
            bytes.extend_from_slice(&(pairs.len() as u16).to_le_bytes());
        }
        for &(group_code, pairs) in groups {
            for &(pair_code, adjust) in pairs {
                bytes.extend_from_slice(&group_code.to_le_bytes());
                bytes.extend_from_slice(&pair_code.to_le_bytes());
                bytes.extend_from_slice(&adjust.to_le_bytes());
            }
        }
    }
    bytes
}

fn synthetic_glyphs() -> Vec<TestGlyph> {
    vec![
        // Intentionally unsorted, with duplicate space records.
        TestGlyph::new(b'B' as u16, 0x4E, 8, 0, 5, 7, 1),
        TestGlyph::new(b' ' as u16, 0, 0, 0, 4, 0, 0),
        TestGlyph::new(b'A' as u16, 0x4E, 0, 0, 6, 7, 1),
        TestGlyph::new(b' ' as u16, 0, 0, 0, 8, 0, 0),
        TestGlyph::new(b'C' as u16, 0x4F, 0, 0, 4, 5, 3),
        TestGlyph::new(b'?' as u16, 0x4E, 16, 0, 5, 7, 1),
        TestGlyph::new(b'W' as u16, 0x4E, 24, 0, 10, 7, 1),
    ]
}

fn synthetic_font() -> opensoulbringer::text::Font {
    let kerning: &[(u16, &[(u16, i32)])] = &[
        (b'A' as u16, &[(b'B' as u16, -1), (b'C' as u16, 2)]),
        (b'B' as u16, &[(b'C' as u16, 0)]),
    ];
    parse_fnt(&build_fnt(&synthetic_glyphs(), Some(kerning))).expect("synthetic font parses")
}

fn synthetic_palette_bytes() -> Vec<u8> {
    let mut bytes = vec![0u8; PALETTE_BYTES];
    bytes[0..3].copy_from_slice(&[10, 20, 30]);
    bytes[3..6].copy_from_slice(&[255, 0, 0]);
    bytes[6..9].copy_from_slice(&[0, 255, 0]);
    bytes[9..12].copy_from_slice(&[0, 0, 255]);
    bytes
}

fn synthetic_palette() -> Palette {
    Palette::from_bytes(&synthetic_palette_bytes()).expect("valid palette")
}

fn synthetic_page_indices() -> Vec<u8> {
    let mut page = vec![0u8; PAGE_FILE_BYTES];
    page[0] = 0; // transparent
    page[1] = 1; // red
    page[2] = 2; // green
    page[3] = 3; // blue
    page[4] = 200; // unset palette entry: black opaque
    page
}

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "opensoulbringer_text_{label}_{}_{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

// ---------------------------------------------------------------------
// .fnt parsing and font lookup
// ---------------------------------------------------------------------

#[test]
fn parse_fnt_records_markers_duplicates_and_kerning() {
    let font = synthetic_font();
    assert_eq!(font.record_count(), 7);
    assert_eq!(font.distinct_code_count(), 6);
    assert_eq!(font.line_height, 8);
    assert_eq!(font.line_gap, 1);
    assert_eq!(font.letter_spacing, 0);
    assert_eq!(font.space_width(), 4, "first file-order space wins");
    assert_eq!(font.glyphs(b' ' as u16).count(), 2);
    let space_widths: Vec<i32> = font.glyphs(b' ' as u16).map(|g| g.width).collect();
    assert_eq!(space_widths, vec![4, 8]);
    assert_eq!(font.glyph(b'A' as u16).expect("A exists").width, 6);
    assert!(font.glyph(b'Z' as u16).is_none());

    // Records are sorted by code after parsing.
    let codes: Vec<u16> = font.records().iter().map(|record| record.code).collect();
    assert!(codes.windows(2).all(|pair| pair[0] <= pair[1]));

    // Kerning block: groups sorted by code and pairs stored per group.
    assert_eq!(font.kerning_group_count(), 2);
    assert_eq!(font.kerning_pair_count(), 3);
    assert_eq!(font.kerning(b'A' as u16, b'B' as u16), Some(-1));
    assert_eq!(font.kerning(b'A' as u16, b'C' as u16), Some(2));
    assert_eq!(font.kerning(b'B' as u16, b'C' as u16), Some(0));
    assert_eq!(font.kerning(b'A' as u16, b'A' as u16), None);
    assert_eq!(font.kerning(b'C' as u16, b'A' as u16), None);
}

#[test]
fn parse_fnt_accepts_no_kerning_block_and_empty_font() {
    let raw = build_fnt(&synthetic_glyphs(), None);
    let font = parse_fnt(&raw).expect("no kerning block is valid");
    assert_eq!(font.kerning_group_count(), 0);
    assert_eq!(font.kerning_pair_count(), 0);
    assert_eq!(font.kerning(b'A' as u16, b'B' as u16), None);

    let empty = parse_fnt(&[0, 0]).expect("zero records is structurally valid");
    assert_eq!(empty.record_count(), 0);
    assert_eq!(empty.line_height, 0);
    assert_eq!(empty.space_width(), 10);
}

#[test]
fn parse_fnt_rejects_malformed_data() {
    assert!(matches!(parse_fnt(&[]), Err(TextError::MalformedFnt(_))));
    assert!(matches!(parse_fnt(&[1]), Err(TextError::MalformedFnt(_))));
    assert!(matches!(
        parse_fnt(&[1, 0, 0]),
        Err(TextError::MalformedFnt(_))
    ));

    let glyph = TestGlyph::new(b'A' as u16, 0x4E, 0, 0, 6, 7, 1);

    let mut bad_marker = Vec::new();
    bad_marker.extend_from_slice(&1u16.to_le_bytes());
    push_raw_record(
        &mut bad_marker,
        glyph.code,
        0x1234,
        glyph.material,
        glyph.u,
        glyph.v,
        glyph.width,
        glyph.height,
        glyph.rotated,
        glyph.y_offset,
        FNT_RECORD_TAIL,
    );
    let err = parse_fnt(&bad_marker).expect_err("bad marker");
    assert!(matches!(err, TextError::MalformedFnt(_)));
    assert!(err.to_string().contains("marker"), "{err}");

    let mut bad_tail = Vec::new();
    bad_tail.extend_from_slice(&1u16.to_le_bytes());
    push_raw_record(
        &mut bad_tail,
        glyph.code,
        FNT_RECORD_MARKER,
        glyph.material,
        glyph.u,
        glyph.v,
        glyph.width,
        glyph.height,
        glyph.rotated,
        glyph.y_offset,
        0x0064,
    );
    let err = parse_fnt(&bad_tail).expect_err("bad tail");
    assert!(err.to_string().contains("tail"), "{err}");

    let malformed_glyphs = [
        TestGlyph { width: -1, ..glyph },
        TestGlyph {
            material: 0x52,
            ..glyph
        },
        TestGlyph {
            u: 252,
            width: 6,
            ..glyph
        },
        TestGlyph { v: -1, ..glyph },
    ];
    for bad in malformed_glyphs {
        let bytes = build_fnt(&[bad], None);
        let err = parse_fnt(&bytes).expect_err("invalid record must fail");
        assert!(matches!(err, TextError::MalformedFnt(_)), "{err}");
    }

    // Truncated kerning block.
    let mut bad_kerning = build_fnt(&synthetic_glyphs(), None);
    bad_kerning.push(1);
    assert!(matches!(
        parse_fnt(&bad_kerning),
        Err(TextError::MalformedKerning(_))
    ));

    let mut mismatch_counts = build_fnt(&synthetic_glyphs(), None);
    mismatch_counts.extend_from_slice(&2u16.to_le_bytes());
    mismatch_counts.extend_from_slice(&1u16.to_le_bytes());
    assert!(matches!(
        parse_fnt(&mismatch_counts),
        Err(TextError::MalformedKerning(_))
    ));

    // Group declares one pair but the pair record carries a different group code.
    let mut bad_group = build_fnt(&synthetic_glyphs(), None);
    bad_group.extend_from_slice(&1u16.to_le_bytes()); // group count
    bad_group.extend_from_slice(&2u16.to_le_bytes()); // pair count
    bad_group.extend_from_slice(&(b'A' as u16).to_le_bytes());
    bad_group.extend_from_slice(&(b'B' as u16).to_le_bytes());
    bad_group.extend_from_slice(&(-1i32).to_le_bytes());
    bad_group.extend_from_slice(&(b'C' as u16).to_le_bytes());
    bad_group.extend_from_slice(&(b'C' as u16).to_le_bytes());
    bad_group.extend_from_slice(&(0i32).to_le_bytes());
    let err = parse_fnt(&bad_group).expect_err("mismatched group code");
    assert!(err.to_string().contains("group code"), "{err}");

    let mut trailing = build_fnt(&synthetic_glyphs(), None);
    trailing.extend_from_slice(&[0, 0, 0]);
    assert!(matches!(
        parse_fnt(&trailing),
        Err(TextError::MalformedKerning(_))
    ));
}

#[test]
fn font_set_loads_case_insensitively_and_applies_width_spacing() {
    let dir = unique_temp_dir("fonts");
    let font_bytes = build_fnt(&synthetic_glyphs(), None);
    fs::write(dir.join("16xX.fnt"), &font_bytes).expect("write 16xX");
    fs::write(dir.join("magc.FNT"), &font_bytes).expect("write magc");
    fs::write(dir.join("5pxy.fnt"), &font_bytes).expect("write 5pxy");

    let set = FontSet::load_dir(&dir).expect("load all fonts");
    assert_eq!(set.len(), 3);
    assert!(set.font("16xx").is_some());
    assert!(set.font("16xX.fnt").is_some());
    assert!(set.font("MAGC").is_some());
    assert_eq!(set.font("16xx").expect("font").letter_spacing, 0);
    assert!(matches!(
        set.require("missing"),
        Err(TextError::MissingFont(_))
    ));

    let mut wide = FontSet::load_dir_with_width(&dir, 1024).expect("load wide");
    assert_eq!(wide.font("16xx").expect("font").letter_spacing, -1);
    assert_eq!(wide.font("magc").expect("font").letter_spacing, 0);
    wide.apply_screen_width(640);
    assert_eq!(wide.font("16xx").expect("font").letter_spacing, -1);

    let selected = FontSet::load_selected(&dir, &["16XX.FNT"]).expect("selected lookup");
    assert_eq!(selected.len(), 1);
    assert!(selected.font("16xx").is_some());

    assert_eq!(FontRole::MainMenu.file_name(640), "magc.fnt");
    assert_eq!(FontRole::Tooltip.file_name(640), "hbut.fnt");
    assert_eq!(FontRole::Interface.file_name(640), "5pxy.fnt");
    assert_eq!(FontRole::Interface.file_name(1000), "16xy.fnt");
    assert_eq!(FontRole::InterfaceSelected.file_name(999), "5pxb.fnt");
    assert_eq!(FontRole::InterfaceSelected.file_name(1000), "16xb.fnt");
    assert_eq!(FontRole::InterfaceAlt.file_name(1000), "16xx.fnt");
    assert_eq!(FontRole::SmallRed.file_name(640), "5pxr.fnt");
    assert_eq!(FontRole::NumbersGreen.file_name(640), "numg.fnt");
    assert_eq!(FontRole::BigBold.file_name(640), "16xB.fnt");
    assert_eq!(FontRole::Credits.file_name(640), "cred.fnt");
    assert_eq!(FontRole::Journal.file_name(640), "phil.fnt");
    assert!(set.role(FontRole::MainMenu, 640).is_some());
    assert!(set.role(FontRole::Credits, 640).is_none());

    fs::remove_dir_all(&dir).expect("remove temp dir");
}

// ---------------------------------------------------------------------
// Metrics, kerning, wrapping, alignment, clipping
// ---------------------------------------------------------------------

#[test]
fn measure_advance_kerning_spacing_and_line_height() {
    let font = synthetic_font();
    // Advance formula: width + spacing + (kerning adjust if found else +1).
    // Material-0 space glyphs advance by their width without the +1 step.
    let plain = TextStyle::left();
    assert!((measure_word(&font, "A", &plain) - 7.0).abs() < 1e-4);
    assert!((measure_word(&font, "AB", &plain) - 11.0).abs() < 1e-4);
    assert!((measure_word(&font, "AC", &plain) - (6.0 + 2.0 + 4.0 + 1.0)).abs() < 1e-4);
    assert!((measure_line(&font, "A B", &plain) - (7.0 + 4.0 + 6.0)).abs() < 1e-4);

    let no_kern = TextStyle::left().with_kerning(false);
    assert!((measure_word(&font, "AB", &no_kern) - 13.0).abs() < 1e-4);

    let spaced = TextStyle::left().with_letter_spacing(2);
    assert!((measure_word(&font, "AB", &spaced) - 15.0).abs() < 1e-4);

    let metrics = measure_text(&font, "AA\nAA", &TextStyle::left(), None);
    assert_eq!(metrics.line_height, 8);
    assert_eq!(metrics.line_step, 9);
    assert_eq!(metrics.line_count, 2);
    assert_eq!(metrics.height, 17.0);
    assert!((metrics.width - 14.0).abs() < 1e-4);

    let extra = TextStyle::left().with_extra_leading(3);
    let metrics_extra = measure_text(&font, "AA\nAA", &extra, None);
    assert_eq!(metrics_extra.line_step, 12);
    assert_eq!(metrics_extra.height, 20.0);
}

#[test]
fn wrapping_breaks_words_and_preserves_paragraphs() {
    let font = synthetic_font();
    let style = TextStyle::left();
    // "AA" = 14, space = 4, "AA" = 14 => 32 total.
    let wide = layout_text(&font, "AA AA", Rect::new(0.0, 0.0, 40.0, 60.0), &style);
    assert_eq!(wide.lines.len(), 1);
    assert_eq!(wide.lines[0].text, "AA AA");
    assert!((wide.width - 32.0).abs() < 1e-4);

    let wrapped = layout_text(&font, "AA AA", Rect::new(0.0, 0.0, 30.0, 60.0), &style);
    assert_eq!(wrapped.lines.len(), 2);
    assert_eq!(wrapped.lines[0].text, "AA");
    assert_eq!(wrapped.lines[1].text, "AA");
    assert_eq!(wrapped.glyphs.len(), 4);
    assert!((wrapped.lines[0].width - 14.0).abs() < 1e-4);
    assert!((wrapped.lines[1].y - wrapped.line_step).abs() < 1e-4);

    // Blank paragraph line and CRLF normalization.
    let paragraphs = layout_text(
        &font,
        "AA\r\n\r\nAA",
        Rect::new(0.0, 0.0, 100.0, 80.0),
        &style,
    );
    assert_eq!(paragraphs.lines.len(), 3);
    assert_eq!(paragraphs.lines[1].text, "");
    assert!(paragraphs.lines[1].visible);
    assert_eq!(paragraphs.visible_lines, 3);

    // Overlong word is placed on its own line rather than split.
    let long = layout_text(&font, "AA WWWW AA", Rect::new(0.0, 0.0, 20.0, 80.0), &style);
    assert!(long.lines.iter().any(|line| line.text == "WWWW"));
    assert!(long.glyphs.iter().all(|glyph| {
        glyph.dest.x >= -1e-3
            && glyph.dest.y >= -1e-3
            && glyph.dest.right() <= 20.0 + 1e-3
            && glyph.dest.bottom() <= 80.0 + 1e-3
    }));
}

#[test]
fn alignment_places_lines_within_text_rect() {
    let font = synthetic_font();
    let rect = Rect::new(100.0, 50.0, 200.0, 40.0);
    let width = measure_line(&font, "AA", &TextStyle::left());
    assert!((width - 14.0).abs() < 1e-4);

    let left = layout_text(&font, "AA", rect, &TextStyle::left());
    assert!((left.lines[0].x - 100.0).abs() < 1e-4);
    let center = layout_text(&font, "AA", rect, &TextStyle::centered());
    assert!((center.lines[0].x - (100.0 + (200.0 - 14.0) * 0.5)).abs() < 1e-4);
    let right = layout_text(&font, "AA", rect, &TextStyle::right());
    assert!((right.lines[0].x - 286.0).abs() < 1e-4);
    for layout in [&left, &center, &right] {
        assert_eq!(layout.glyphs.len(), 2);
        for glyph in &layout.glyphs {
            assert!(glyph.dest.x >= rect.x - 1e-3);
            assert!(glyph.dest.right() <= rect.right() + 1e-3);
            assert!(glyph.dest.y >= rect.y - 1e-3);
            assert!(glyph.dest.bottom() <= rect.bottom() + 1e-3);
        }
    }
    assert_eq!(TextAlign::Left.code(), 0);
    assert_eq!(TextAlign::Right.code(), 1);
    assert_eq!(TextAlign::Center.code(), 2);
}

#[test]
fn layout_clips_quads_to_rect_and_vertical_height() {
    let font = synthetic_font();
    let style = TextStyle::left().with_extra_leading(2);
    let rect = Rect::new(20.0, 30.0, 3.0, 8.0);
    let layout = layout_text(&font, "AA\nAA", rect, &style);
    assert_eq!(layout.lines.len(), 2);
    assert_eq!(layout.visible_lines, 1);
    assert!(layout.overflow);
    assert_eq!(layout.glyphs.len(), 1, "only the clipped first glyph shows");
    assert!(layout.glyphs.iter().all(|glyph| {
        glyph.dest.x >= rect.x - 1e-3
            && glyph.dest.right() <= rect.right() + 1e-3
            && glyph.dest.y >= rect.y - 1e-3
            && glyph.dest.bottom() <= rect.bottom() + 1e-3
    }));
    let clipped = &layout.glyphs[0];
    assert!((clipped.dest.x - rect.x).abs() < 1e-4);
    assert!((clipped.dest.right() - rect.right()).abs() < 1e-4);

    let empty = layout_text(&font, "AA", Rect::new(0.0, 0.0, 0.0, 0.0), &style);
    assert!(empty.glyphs.is_empty());
    assert!(empty.overflow);

    let no_text = layout_text(&font, "", Rect::new(0.0, 0.0, 100.0, 50.0), &style);
    assert_eq!(no_text.lines.len(), 0);
    assert_eq!(no_text.height, 0.0);
    assert!(!no_text.overflow);
}

#[test]
fn missing_glyphs_use_fallback_and_are_reported() {
    let font = synthetic_font();
    let rect = Rect::new(0.0, 0.0, 200.0, 40.0);

    let with_fallback = layout_text(&font, "AZ", rect, &TextStyle::left());
    assert_eq!(with_fallback.missing, vec![b'Z' as u16]);
    assert_eq!(with_fallback.glyphs.len(), 2);
    assert_eq!(with_fallback.glyphs[1].code, b'Z' as u16);
    assert_eq!(with_fallback.glyphs[1].glyph_code, b'?' as u16);
    assert!((with_fallback.lines[0].width - 13.0).abs() < 1e-4);

    let no_fallback = layout_text(&font, "AZ", rect, &TextStyle::left().with_fallback(None));
    assert_eq!(no_fallback.missing, vec![b'Z' as u16]);
    assert_eq!(no_fallback.glyphs.len(), 1);
    // Missing glyph advances by the space width (4) + step (1).
    assert!((no_fallback.lines[0].width - 12.0).abs() < 1e-4);

    let metrics = measure_text(&font, "Z", &TextStyle::left(), None);
    assert_eq!(metrics.missing, vec![b'Z' as u16]);
}

// ---------------------------------------------------------------------
// Palette pages and atlas mapping
// ---------------------------------------------------------------------

#[test]
fn palette_decode_makes_index_zero_transparent() {
    let palette = synthetic_palette();
    let indices = synthetic_page_indices();
    let page = GlyphPage::decode(0x4E, &indices, &palette).expect("decode page");
    assert_eq!(page.material(), 0x4E);
    assert_eq!(page.rgba().len(), 256 * 256 * 4);
    assert_eq!(page.index_at(0, 0), Some(0));
    assert_eq!(page.rgba_at(0, 0), Some([0, 0, 0, 0]));
    assert_eq!(page.rgba_at(1, 0), Some([255, 0, 0, 255]));
    assert_eq!(page.rgba_at(2, 0), Some([0, 255, 0, 255]));
    assert_eq!(page.rgba_at(3, 0), Some([0, 0, 255, 255]));
    assert_eq!(page.rgba_at(4, 0), Some([0, 0, 0, 255]));
    assert_eq!(page.rgba_at(5, 0), Some([0, 0, 0, 0]));
    assert_eq!(page.index_at(256, 0), None);
    assert_eq!(page.rgba_at(0, 256), None);

    assert!(matches!(
        GlyphPage::decode(0x4E, &indices[..10], &palette),
        Err(TextError::MalformedPage(_))
    ));
    assert!(matches!(
        GlyphPage::decode(0x52, &indices, &palette),
        Err(TextError::MalformedPage(_))
    ));
    assert!(matches!(
        Palette::from_bytes(&[0u8; PALETTE_BYTES - 1]),
        Err(TextError::MalformedPalette(_))
    ));

    let pages = GlyphPages::from_raw_pages(palette, &[(0x4E, &indices)]).expect("pages");
    assert_eq!(pages.len(), 1);
    assert!(pages.page(0x4E).is_some());
    assert!(pages.page(0x4F).is_none());
    let uv = pages
        .uv_rect(0x4E, 0, 0, 6, 7)
        .expect("valid biased glyph rect");
    let biased = page_uv_biased(0.0, 0.0, 6.0, 7.0);
    assert_eq!(uv, biased);
    assert!((uv.u0 - (-UV_TEXEL_BIAS / 256.0)).abs() < 1e-7);
    assert!((uv.u1 - (6.0 + UV_TEXEL_BIAS) / 256.0).abs() < 1e-7);
    assert!(pages.uv_rect(0x4F, 0, 0, 6, 7).is_none());
    assert!(pages.uv_rect(0x4E, 255, 0, 2, 7).is_none());
}

#[test]
fn uv_helpers_apply_bias_and_inclusive_bounds() {
    let uv = page_uv_unbiased(10.0, 20.0, 4.0, 5.0);
    assert!((uv.u0 - 10.0 / 256.0).abs() < 1e-7);
    assert!((uv.v1 - 25.0 / 256.0).abs() < 1e-7);
    let biased = page_uv_biased(10.0, 20.0, 4.0, 5.0);
    assert!((biased.u0 - (10.0 - 1.0 / 32.0) / 256.0).abs() < 1e-7);
    assert!((biased.v1 - (25.0 + 1.0 / 32.0) / 256.0).abs() < 1e-7);
    let full = uv_from_inclusive_pixels(0.0, 0.0, 255.0, 255.0);
    assert_eq!(full, UvRect::FULL);
    let half = uv_from_inclusive_pixels(132.0, 0.0, 255.0, 255.0);
    assert!((half.u0 - 132.0 / 256.0).abs() < 1e-7);
    assert!((half.u1 - 1.0).abs() < 1e-7);
    assert!((QUAD_PIXEL_BIAS - 1.0 / 32.0).abs() < 1e-7);
}

#[test]
fn atlas_uploads_page_and_draws_tinted_glyph_through_renderer() {
    let palette = synthetic_palette();
    let indices = synthetic_page_indices();
    let pages = GlyphPages::from_raw_pages(palette, &[(0x4E, &indices)]).expect("pages");
    let glyphs = [TestGlyph::new(b'A' as u16, 0x4E, 1, 0, 3, 3, 0)];
    let font = parse_fnt(&build_fnt(&glyphs, None)).expect("font");

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("headless renderer");
    let atlas = FontAtlas::upload(&mut renderer, &pages).expect("upload atlas");
    assert_eq!(atlas.len(), 1);
    assert!(atlas.texture(0x4E).is_some());
    assert!(atlas.texture(0x4F).is_none());
    assert_eq!(
        atlas.uv_rect(0x4E, 1, 0, 3, 3),
        Some(page_uv_biased(1.0, 0.0, 3.0, 3.0))
    );

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    let layout = layout_text(
        &font,
        "A",
        Rect::new(8.0, 8.0, 20.0, 10.0),
        &TextStyle::left().with_color(Color::WHITE),
    );
    assert_eq!(layout.glyphs.len(), 1);
    let drawn = draw_layout(&mut renderer, &atlas, &layout).expect("draw");
    assert_eq!(drawn, 1);
    let frame = renderer.end_frame().expect("end frame");

    // Glyph texel (1,0) is opaque red; its quad covers pixel around (8,8).
    let pixel = frame.pixel(8, 8).expect("pixel");
    assert_eq!(pixel, [255, 0, 0, 255]);
    // Texel (0,0) is index 0 (transparent), so the leftmost column is not red.
    assert_eq!(frame.pixel(7, 8), Some([0, 0, 0, 255]));
    // A glyph clipped out of its rect records no quad.
    let clipped = layout_text(
        &font,
        "A",
        Rect::new(8.0, 8.0, 0.0, 0.0),
        &TextStyle::left(),
    );
    assert!(clipped.glyphs.is_empty());

    atlas.release(&mut renderer);
    assert!(renderer.texture_count() == 0);
}

// ---------------------------------------------------------------------
// Localization
// ---------------------------------------------------------------------

#[test]
fn localizer_resolves_keys_and_falls_back_to_literal() {
    let text = concat!(
        "e_opt0ng \"New Game\"\r\n",
        "e_pan010 \"Hit Points\"\r\n",
        "e_dup \"First\"\r\n",
        "e_dup \"Second\"\r\n",
    );
    let uni = parse_uni(&utf16le_bom(text)).expect("uni");
    let localizer = Localizer::from_uni(&uni);
    assert_eq!(localizer.resolve("e_opt0ng"), "New Game");
    assert_eq!(localizer.resolve("opt0ng"), "New Game");
    assert_eq!(localizer.resolve("OPT0NG"), "New Game");
    assert_eq!(localizer.resolve("pan010"), "Hit Points");
    assert_eq!(localizer.resolve("e_dup"), "First");
    assert_eq!(localizer.resolve("literal text"), "literal text");
    assert_eq!(localizer.resolve_owned("missing_key"), "missing_key");
    assert_eq!(localizer.lookup("e_opt0ng"), Some("New Game"));

    assert_eq!(localize(Some(&uni), "opt0ng"), "New Game");
    assert_eq!(localize(None, "opt0ng"), "opt0ng");
    assert_eq!(localize(Some(&uni), "plain"), "plain");

    let mut merged = Localizer::new();
    assert!(merged.is_empty());
    assert_eq!(merged.merge_uni(&uni), 3);
    assert_eq!(merged.resolve("pan010"), "Hit Points");
}

// ---------------------------------------------------------------------
// UI layout and main-menu model
// ---------------------------------------------------------------------

fn assert_rect_inside_canvas(rect: Rect, label: &str) {
    assert!(!rect.is_empty(), "{label} must not be empty");
    assert!(
        rect.x >= -1e-3
            && rect.y >= -1e-3
            && rect.right() <= UI_WIDTH + 1e-3
            && rect.bottom() <= UI_HEIGHT + 1e-3,
        "{label} {rect:?} leaves the 640x480 canvas"
    );
}

#[test]
fn ui_layout_rectangles_are_documented_and_contained() {
    let layout = UI_LAYOUT;
    let main_menu = layout.main_menu;
    assert_eq!(
        main_menu.buttons[0],
        Rect::from_min_max(240.83, 75.94, 398.33, 121.88)
    );
    assert_eq!(
        main_menu.buttons[4],
        Rect::from_min_max(240.83, 357.19, 398.33, 403.12)
    );
    for (index, rect) in main_menu.buttons.iter().copied().enumerate() {
        assert_rect_inside_canvas(rect, &format!("main menu button {index}"));
        assert_eq!(main_menu.hit_test(rect.x + 1.0, rect.y + 1.0), Some(index));
    }
    for (label, rect) in [
        ("copyright", main_menu.copyright),
        ("quit prompt", main_menu.quit_prompt),
        ("quit yes", main_menu.quit_yes),
        ("quit no", main_menu.quit_no),
    ] {
        assert_rect_inside_canvas(rect, label);
    }
    assert_eq!(main_menu.copyright.right(), 640.0);
    assert_eq!(main_menu.copyright.y, 460.0);
    assert_eq!(main_menu.items().len(), 5);
    assert_eq!(main_menu.items()[0].key, "e_opt0ng");
    assert_eq!(main_menu.items()[4].action, MainMenuAction::Quit);
    assert!(main_menu.hit_test(0.0, 0.0).is_none());

    let hud = layout.hud;
    assert_eq!(hud.column_top.material, 0x49);
    assert_eq!(hud.column_top.uv_pixels, [132.0, 0.0, 255.0, 255.0]);
    assert_eq!(
        hud.column_top.uv(),
        uv_from_inclusive_pixels(132.0, 0.0, 255.0, 255.0)
    );
    assert_eq!(hud.bar_left.material, 0x4A);
    assert_eq!(hud.compass.material, 0x59);
    for (index, tile) in hud.tiles().iter().enumerate() {
        assert_rect_inside_canvas(tile.dest, &format!("HUD tile {index}"));
    }
    let mut hud_rects: Vec<(String, Rect)> = vec![
        ("hit_compass".to_owned(), hud.hit_compass),
        ("hit_inventory".to_owned(), hud.hit_inventory),
        ("hit_hit_points".to_owned(), hud.hit_hit_points),
        ("hit_mana".to_owned(), hud.hit_mana),
        ("hit_options".to_owned(), hud.hit_options),
        ("hit_enemy".to_owned(), hud.hit_enemy),
        ("hit_enemy_hp".to_owned(), hud.hit_enemy_hp),
        ("hit_character".to_owned(), hud.hit_character),
        ("hit_right_orb".to_owned(), hud.hit_right_orb),
        ("hit_combo".to_owned(), hud.hit_combo),
        ("cut_row".to_owned(), hud.cut_row),
        ("cut_low_row".to_owned(), hud.cut_low_row),
        ("combo_row".to_owned(), hud.combo_row),
    ];
    for (index, rect) in hud.hit_weapon.iter().copied().enumerate() {
        hud_rects.push((format!("hit_weapon {index}"), rect));
    }
    for (index, rect) in hud.hit_icons.iter().copied().enumerate() {
        hud_rects.push((format!("hit_icons {index}"), rect));
    }
    for (index, rect) in hud.hit_move_slots.iter().copied().enumerate() {
        hud_rects.push((format!("hit_move_slots {index}"), rect));
    }
    for (index, rect) in hud.hit_slots.iter().copied().enumerate() {
        hud_rects.push((format!("hit_slots {index}"), rect));
    }
    for (label, rect) in &hud_rects {
        assert_rect_inside_canvas(*rect, label);
    }

    let health = hud.health_fill_for(1.0).expect("full health fill");
    assert_eq!(health.material, 0x4D);
    assert!(health.dest.x >= hud.hit_hit_points.x - 1.0);
    assert!(health.dest.right() <= hud.hit_hit_points.right() + 1.0);
    assert!(health.dest.y >= hud.hit_hit_points.y - 0.1);
    assert!(health.dest.bottom() <= hud.hit_hit_points.bottom() + 0.1);
    let half = hud.health_fill_for(0.5).expect("half health");
    assert!((half.dest.width - health.dest.width * 0.5).abs() < 1e-4);
    assert!((half.uv.u1 - half.uv.u0).abs() < (health.uv.u1 - health.uv.u0));
    assert!(hud.health_fill_for(0.0).is_none());
    assert_eq!(hud.health_fill_for(2.0).expect("clamped").dest, health.dest);
    let mana = hud.mana_fill_for(1.0).expect("mana fill");
    assert!(mana.dest.y >= hud.hit_mana.y - 0.1);
    assert!(mana.dest.bottom() <= hud.hit_mana.bottom() + 0.1);
    assert!(mana.uv.v0 > 0.0);
    let enemy = hud.enemy_health_fill_for(0.75).expect("enemy fill");
    assert!(enemy.dest.x >= hud.hit_enemy_hp.x);
    assert!(enemy.dest.right() <= hud.hit_enemy_hp.right());
    assert!(enemy.dest.y >= hud.hit_enemy_hp.y);
    assert!(enemy.dest.bottom() <= hud.hit_enemy_hp.bottom());

    let dialogue = layout.dialogue;
    assert_eq!(
        dialogue.portrait,
        Rect::from_min_max(470.5, 19.1, 614.5, 163.1)
    );
    assert_eq!(
        dialogue.text_box,
        Rect::from_min_max(353.0, 65.8, 467.2, 116.4)
    );
    for (label, rect) in [
        ("dialogue overlay", dialogue.overlay),
        ("dialogue letterbox top", dialogue.letterbox_top),
        ("dialogue letterbox bottom", dialogue.letterbox_bottom),
        ("dialogue portrait", dialogue.portrait),
        ("dialogue portrait left", dialogue.portrait_left),
        ("dialogue text box", dialogue.text_box),
    ] {
        assert_rect_inside_canvas(rect, label);
    }
    assert_eq!(dialogue.overlay, Rect::new(0.0, 0.0, 640.0, 480.0));
    assert_eq!(dialogue.letterbox_top.height, 60.0);
    assert_eq!(dialogue.letterbox_bottom.y, 420.0);
    for index in 0..16 {
        let row = dialogue.choice_row(index);
        assert_rect_inside_canvas(row, &format!("choice row {index}"));
        assert!(row.y >= dialogue.text_box.bottom());
        assert_eq!(row.x, 1.0);
    }
    assert!(dialogue.choice_row(16).bottom() <= UI_HEIGHT);
    assert!(dialogue.choice_row(17).bottom() > UI_HEIGHT);
}

#[test]
fn main_menu_state_handles_hover_click_and_keyboard() {
    let layout = UI_LAYOUT.main_menu;
    let mut state = MainMenuState::new();
    assert_eq!(state.selected_index(), None);
    assert_eq!(state.hovered_index(), None);
    assert_eq!(state.selected_action(), None);
    assert_eq!(state.hover_rect(), None);

    let new_game = layout.buttons[0];
    let hover_point = (new_game.x + 10.0, new_game.y + 10.0);
    assert_eq!(state.pointer_move(hover_point.0, hover_point.1), Some(0));
    assert_eq!(state.hovered_index(), Some(0));
    assert_eq!(state.hovered_action(), Some(MainMenuAction::NewGame));
    assert_eq!(state.hover_rect(), Some(new_game));
    assert_eq!(state.pointer_move(1.0, 1.0), None);
    assert!(state.hover_rect().is_none());

    assert_eq!(
        state.pointer_click(hover_point.0, hover_point.1),
        Some(MainMenuAction::NewGame)
    );
    assert_eq!(state.selected_index(), Some(0));
    assert_eq!(state.selected_action(), Some(MainMenuAction::NewGame));
    assert_eq!(state.selected_rect(), Some(new_game));

    assert_eq!(state.pointer_click(1.0, 1.0), None);
    assert_eq!(state.selected_index(), Some(0));

    // Keyboard wraps and activates.
    let mut keyboard = MainMenuState::new();
    assert_eq!(keyboard.key_down(), Some(0));
    assert_eq!(keyboard.key_down(), Some(1));
    assert_eq!(keyboard.key_up(), Some(0));
    assert_eq!(keyboard.key_enter(), Some(MainMenuAction::NewGame));
    assert_eq!(keyboard.key_up(), Some(4));
    assert_eq!(keyboard.selected_action(), Some(MainMenuAction::Quit));

    // Quit requires confirmation.
    assert_eq!(keyboard.key_enter(), None);
    assert!(keyboard.quit_confirm_open());
    assert!(keyboard.quit_confirm_yes_selected());
    assert!(keyboard.key_left_right() == Some(false));
    assert_eq!(keyboard.key_enter(), None);
    assert!(!keyboard.quit_confirm_open());
    assert_eq!(keyboard.selected_index(), Some(4));

    assert_eq!(keyboard.key_enter(), None);
    assert!(keyboard.quit_confirm_open());
    assert_eq!(keyboard.key_enter(), Some(MainMenuAction::Quit));
    assert!(!keyboard.quit_confirm_open());
    assert_eq!(keyboard.selected_index(), None);

    // Mouse path through Quit prompt Yes and No.
    let quit_rect = layout.buttons[4];
    let quit_point = (quit_rect.x + 5.0, quit_rect.y + 5.0);
    assert_eq!(state.pointer_click(quit_point.0, quit_point.1), None);
    assert!(state.quit_confirm_open());
    let yes_center = (
        layout.quit_yes.x + layout.quit_yes.width * 0.5,
        layout.quit_yes.y + layout.quit_yes.height * 0.5,
    );
    assert_eq!(
        state.pointer_click(yes_center.0, yes_center.1),
        Some(MainMenuAction::Quit)
    );
    assert!(!state.quit_confirm_open());

    assert_eq!(state.pointer_click(quit_point.0, quit_point.1), None);
    assert!(state.quit_confirm_open());
    let no_center = (
        layout.quit_no.x + layout.quit_no.width * 0.5,
        layout.quit_no.y + layout.quit_no.height * 0.5,
    );
    assert_eq!(state.pointer_click(no_center.0, no_center.1), None);
    assert!(!state.quit_confirm_open());

    // Builder and reset helpers.
    let selected = MainMenuState::with_selected(2);
    assert_eq!(selected.selected_action(), Some(MainMenuAction::Options));
    assert_eq!(MainMenuState::with_selected(99).selected_index(), None);
    let mut reset = selected;
    reset.reset();
    assert_eq!(reset.selected_index(), None);
    assert_eq!(reset.hovered_index(), None);
    assert!(reset.cancel_quit() == false);
}

#[test]
fn text_ui_assets_load_synthetic_dir_and_render_frames_with_fallbacks() {
    let dir = unique_temp_dir("ui_assets");
    fs::write(dir.join("rpg.pal"), synthetic_palette_bytes()).expect("write palette");
    let page = synthetic_page_indices();
    for page_number in 78..=81 {
        fs::write(dir.join(format!("tpage{page_number}.bin")), &page).expect("write page");
    }
    // A tiny shared font with only space, '?', and 'A'. Most UI characters
    // therefore exercise the '?' fallback.
    let glyphs = [
        TestGlyph::new(b' ' as u16, 0, 0, 0, 4, 0, 0),
        TestGlyph::new(b'?' as u16, 0x4E, 1, 0, 3, 3, 0),
        TestGlyph::new(b'A' as u16, 0x4E, 1, 0, 3, 3, 0),
    ];
    let font_bytes = build_fnt(&glyphs, None);
    for name in ["magc.fnt", "hbut.fnt", "5pxy.fnt", "5pxx.fnt"] {
        fs::write(dir.join(name), &font_bytes).expect("write font");
    }
    let lang_dir = dir.join("lang").join("english");
    fs::create_dir_all(&lang_dir).expect("create lang dir");
    let uni_text = concat!(
        "e_opt0ng \"New Game\"\r\n",
        "e_pancop \"Copyright 2000 Test\"\r\n",
        "e_optqt2 \"Quit the game?\"\r\n",
        "e_optlso \"Yes\"\r\n",
        "e_optlsn \"No\"\r\n",
        "e_pan189 \"COMBO\"\r\n",
        "e_pan227 \"Empty.\"\r\n",
    );
    fs::write(lang_dir.join("e_panel.uni"), utf16le_bom(uni_text)).expect("write uni");

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &dir).expect("load synthetic assets");
    assert_eq!(assets.fonts.len(), 4);
    assert_eq!(assets.atlas.len(), 4);
    assert!(assets.textures.is_empty(), "no .b16 files in synthetic dir");
    assert!(
        assets.main_menu_background.is_none(),
        "no pre-composed background without menu tiles"
    );
    assert_eq!(assets.localizer.resolve("opt0ng"), "New Game");
    assert_eq!(assets.localizer.resolve("pan189"), "COMBO");
    assert_eq!(renderer.texture_count(), 4);

    let menu =
        render_main_menu_frame(&mut renderer, &assets, &MainMenuState::new()).expect("menu frame");
    assert_eq!((menu.width(), menu.height()), (640, 480));
    let non_dark = menu
        .pixels()
        .chunks_exact(4)
        .filter(|pixel| pixel[0] > 40 || pixel[1] > 40 || pixel[2] > 40)
        .count();
    assert!(non_dark > 100, "fallback labels and borders drew pixels");

    // Asset-backed selection and hover feedback are visibly distinct.
    let selected_frame =
        render_main_menu_frame(&mut renderer, &assets, &MainMenuState::with_selected(2))
            .expect("selected menu frame");
    assert_ne!(menu, selected_frame, "keyboard selection changes the frame");
    let mut hovered = MainMenuState::new();
    let hover_rect = UI_LAYOUT.main_menu.buttons[1];
    assert_eq!(
        hovered.pointer_move(hover_rect.x + 4.0, hover_rect.y + 4.0),
        Some(1)
    );
    let hovered_frame = render_main_menu_frame(&mut renderer, &assets, &hovered)
        .expect("hovered menu frame");
    assert_ne!(menu, hovered_frame, "pointer hover changes the frame");
    assert_ne!(selected_frame, hovered_frame);

    let mut quit = MainMenuState::with_selected(4);
    assert_eq!(quit.key_enter(), None);
    let quit_frame = render_main_menu_frame(&mut renderer, &assets, &quit).expect("quit frame");
    assert_ne!(menu, quit_frame, "quit prompt overlay changes the frame");

    let mut hud = HudView::new(1.0, 0.5);
    hud.enemy_health = Some(0.5);
    hud.message = Some("Empty.".to_owned());
    let hud_frame = render_hud_frame(&mut renderer, &assets, &hud).expect("hud frame");
    assert_eq!(
        hud_frame.pixel(540, 10),
        Some([30, 26, 20, 255]),
        "missing 0x49 page draws the column placeholder"
    );
    let health = UI_LAYOUT.hud.health_fill_for(1.0).expect("health fill");
    let health_center = (
        (health.dest.x + health.dest.width * 0.5) as u32,
        (health.dest.y + health.dest.height * 0.5) as u32,
    );
    assert_eq!(
        hud_frame.pixel(health_center.0, health_center.1),
        Some([190, 40, 32, 255]),
        "missing 0x4D page draws fallback health fill"
    );

    let mut dialogue = DialogueView::new("ah0001").with_choices(&["e_optlso", "e_optlsn"]);
    dialogue.hovered_choice = Some(0);
    let dialogue_frame =
        render_dialogue_frame(&mut renderer, &assets, &dialogue).expect("dialogue frame");
    assert_eq!(dialogue_frame.pixel(10, 10), Some([0, 0, 0, 255]));
    assert_eq!(
        dialogue_frame.pixel(20, 200),
        Some([12, 14, 20, 255]),
        "dialogue screen draws no darkening scrim outside the box and letterbox"
    );
    assert_eq!(
        dialogue_frame.pixel(20, 470),
        Some([0, 0, 0, 255]),
        "bottom letterbox band stays black"
    );
    // Missing portrait texture uses the documented placeholder border.
    let portrait = UI_LAYOUT.dialogue.portrait;
    let border_pixel = dialogue_frame
        .pixel(portrait.x as u32 + 20, portrait.y as u32)
        .expect("portrait border pixel");
    assert_eq!(border_pixel, [168, 138, 72, 255]);

    // Long dialogue text wraps to multiple lines and grows the box instead of
    // clipping content.
    let long_text = vec!["A"; 400].join(" ");
    let long_view = DialogueView::new(long_text.clone());
    let rects = dialogue_screen_rects(&assets, &long_view);
    assert!(rects.text_box.height > UI_LAYOUT.dialogue.text_box.height);
    assert!(rects.text_box.x < UI_LAYOUT.dialogue.text_box.x);
    assert!((rects.text_box.right() - UI_LAYOUT.dialogue.text_box.right()).abs() < 1e-4);
    assert!(rects.text_box.y >= UI_LAYOUT.dialogue.letterbox_top.bottom() - 2.0 - 1e-4);
    let font = assets
        .fonts
        .role(FontRole::MainMenu, 640)
        .expect("magc font");
    let long_layout = layout_text(
        font,
        &long_text,
        rects.text_rect,
        &TextStyle::right().with_color(Color::WHITE),
    );
    assert!(long_layout.total_lines > 1, "long dialogue text wraps");
    assert!(!long_layout.overflow, "all long dialogue lines fit");
    assert_eq!(long_layout.visible_lines, long_layout.total_lines);
    assert_eq!(
        long_layout.glyphs.len(),
        400,
        "every non-space character is emitted"
    );
    let long_frame =
        render_dialogue_frame(&mut renderer, &assets, &long_view).expect("long dialogue frame");
    assert_eq!((long_frame.width(), long_frame.height()), (640, 480));

    // Long choices wrap and stack without clipping or overlapping.
    let long_choice_view =
        DialogueView::new("ah0001").with_choices(&[long_text.as_str(), "e_optlso"]);
    let choice_rects = dialogue_screen_rects(&assets, &long_choice_view).choice_rects;
    assert_eq!(choice_rects.len(), 2);
    assert!(choice_rects[0].height > UI_LAYOUT.dialogue.choice_row_height);
    assert!(choice_rects[1].y >= choice_rects[0].bottom());
    let first_row = choice_rects[0];
    let first_text_rect = Rect::new(
        first_row.x + 3.0,
        first_row.y,
        (first_row.width - 6.0).max(0.0),
        first_row.height,
    );
    let first_choice_layout = layout_text(
        font,
        &long_text,
        first_text_rect,
        &TextStyle::left().with_color(Color::WHITE),
    );
    assert!(first_choice_layout.total_lines > 1);
    assert!(!first_choice_layout.overflow);
    assert_eq!(
        first_choice_layout.glyphs.len(),
        400,
        "every long choice character is emitted"
    );
    let choice_frame = render_dialogue_frame(&mut renderer, &assets, &long_choice_view)
        .expect("long choice frame");
    assert_eq!((choice_frame.width(), choice_frame.height()), (640, 480));

    // Opt-in subtitle contrast options still alter the rendered dialogue.
    let render_with_options = |renderer: &mut Renderer, options: &DialogueRenderOptions| {
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::rgb(12, 14, 20)).expect("clear");
        draw_dialogue_screen_with_options(renderer, &assets, &dialogue, options)
            .expect("draw dialogue");
        renderer.end_frame().expect("end frame")
    };
    let original_frame = render_with_options(&mut renderer, &DialogueRenderOptions::default());
    assert_eq!(original_frame.pixels(), dialogue_frame.pixels());
    let outline_frame = render_with_options(
        &mut renderer,
        &DialogueRenderOptions::with_contrast(SubtitleContrast::Outline),
    );
    assert_ne!(outline_frame.pixels(), original_frame.pixels());
    let backing_frame = render_with_options(
        &mut renderer,
        &DialogueRenderOptions::with_contrast(SubtitleContrast::Backing),
    );
    assert_ne!(backing_frame.pixels(), original_frame.pixels());

    // The fallback text HUD is hidden during a Widescreen cutscene and while
    // dialogue is active, and returns when they clear.
    let fixture = Fixture::new();
    let mut session = GameSession::new(SessionConfig::new(&fixture.root)).expect("session");
    session.load_map("demo").expect("load demo map");
    let render_overlays = |renderer: &mut Renderer, session: &GameSession| {
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::rgb(12, 14, 20)).expect("clear");
        draw_session_overlays(renderer, session, Some(&assets), None, false)
            .expect("draw session overlays");
        renderer.end_frame().expect("end frame")
    };
    let gameplay_frame = render_overlays(&mut renderer, &session);
    assert_eq!(
        gameplay_frame.pixel(600, 300),
        Some([30, 26, 20, 255]),
        "fallback text HUD draws the right column during gameplay"
    );
    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    let cutscene_frame = render_overlays(&mut renderer, &session);
    assert_eq!(
        cutscene_frame.pixel(600, 300),
        Some([12, 14, 20, 255]),
        "fallback text HUD is hidden during cutscene"
    );
    session
        .execute_action("Widescreen", &["FALSE"])
        .expect("Widescreen FALSE");
    let restored_frame = render_overlays(&mut renderer, &session);
    assert_eq!(restored_frame.pixels(), gameplay_frame.pixels());

    session
        .dialogue_mut()
        .quick_say("as0001", None)
        .expect("quick say");
    let speaking_frame = render_overlays(&mut renderer, &session);
    assert_eq!(
        speaking_frame.pixel(600, 300),
        Some([12, 14, 20, 255]),
        "fallback text HUD is hidden during spoken dialogue"
    );
    session.skip_speech();
    let after_speech = render_overlays(&mut renderer, &session);
    assert_eq!(after_speech.pixels(), gameplay_frame.pixels());

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
    fs::remove_dir_all(&dir).expect("remove temp dir");
}
