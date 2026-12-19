//! Ignored Phase 5.1 tests against original Soulbringer data.
//!
//! Run with:
//! `SOULBRINGER_GAME_DIR=<game root or data dir> cargo test --test text_real_data -- --ignored --nocapture`

use std::fs;
use std::path::{Path, PathBuf};

use opensoulbringer::renderer::{RenderConfig, Renderer};
use opensoulbringer::text::{
    DialogueView, FontRole, FontSet, GlyphPages, HudView, Localizer, MainMenuAction, MainMenuState,
    TextUiAssets, UI_LAYOUT, layout_text, measure_text, parse_fnt, render_dialogue_frame,
    render_hud_frame, render_main_menu_frame,
};

fn game_data_dir() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var("SOULBRINGER_GAME_DIR").ok()?);
    let data = root.join("data");
    Some(if data.is_dir() { data } else { root })
}

fn find_file_case_insensitive(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let target = name.to_ascii_lowercase();
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let path = entry.path();
            (path.is_file()
                && path
                    .file_name()
                    .and_then(|file_name| file_name.to_str())
                    .is_some_and(|file_name| file_name.to_ascii_lowercase() == target))
            .then_some(path)
        })
}

fn find_stage1_uni(data_dir: &Path) -> Option<PathBuf> {
    let lang_dir = data_dir.join("lang").join("english");
    fs::read_dir(&lang_dir)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?.to_ascii_lowercase();
            (path.is_file() && name.ends_with("stage1.uni") && !name.contains("wavs"))
                .then_some(path)
        })
}

fn temp_png_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("opensoulbringer_text_real_tests");
    fs::create_dir_all(&dir).expect("create temp png dir");
    dir
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn real_fonts_pages_localization_and_layout() {
    let Some(data_dir) = game_data_dir() else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    assert!(
        data_dir.is_dir(),
        "data dir not found: {}",
        data_dir.display()
    );

    // File sizes from the note.
    for name in [
        "16xB.fnt", "16xX.fnt", "16xY.fnt", "5PxB.fnt", "5PxG.fnt", "5PxR.fnt", "5PxX.fnt",
        "5PxY.fnt", "cred.fnt", "hbut.fnt", "magc.fnt", "mgrn.fnt", "mred.fnt", "phil.fnt",
    ] {
        let path =
            find_file_case_insensitive(&data_dir, name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(
            fs::metadata(&path).expect("metadata").len(),
            110_664,
            "{name} size"
        );
    }
    for name in ["numg.fnt", "numr.fnt"] {
        let path =
            find_file_case_insensitive(&data_dir, name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(
            fs::metadata(&path).expect("metadata").len(),
            770,
            "{name} size"
        );
    }

    let fonts = FontSet::load_dir(&data_dir).expect("load real .fnt files");
    assert_eq!(fonts.len(), 16, "expected 16 .fnt files");
    let expected_line_heights = [
        ("5pxb", 10),
        ("5pxg", 10),
        ("5pxr", 10),
        ("5pxx", 10),
        ("5pxy", 10),
        ("16xb", 15),
        ("16xx", 15),
        ("16xy", 15),
        ("cred", 35),
        ("hbut", 17),
        ("magc", 19),
        ("mgrn", 17),
        ("mred", 17),
        ("phil", 17),
        ("numg", 13),
        ("numr", 13),
    ];
    for (name, line_height) in expected_line_heights {
        let font = fonts.font(name).unwrap_or_else(|| panic!("font {name}"));
        assert_eq!(font.line_height, line_height, "{name} line height");
        assert_eq!(font.line_gap, 1, "{name} line gap");
        let expected_records = if name.starts_with("num") { 24 } else { 202 };
        assert_eq!(font.record_count(), expected_records, "{name} records");
        assert!(
            font.records().iter().all(|record| record.rotated == 0),
            "{name} rotated flags"
        );
    }

    let magc = fonts.font("magc").expect("magc");
    assert_eq!(magc.distinct_code_count(), 192);
    assert_eq!(magc.glyphs(b' ' as u16).count(), 11);
    assert_eq!(magc.space_width(), 4);
    assert_eq!(magc.kerning_group_count(), 114);
    assert_eq!(magc.kerning_pair_count(), 12_996);
    assert_eq!(magc.kerning(b'A' as u16, b'A' as u16), Some(1));
    assert_eq!(magc.kerning(b'A' as u16, b'B' as u16), Some(0));
    assert_eq!(magc.kerning(b'A' as u16, b'C' as u16), Some(-1));
    assert_eq!(magc.kerning(b'A' as u16, b'D' as u16), Some(-2));
    assert_eq!(magc.kerning(b' ' as u16, b'A' as u16), None);

    let numg = fonts.font("numg").expect("numg");
    assert_eq!(numg.distinct_code_count(), 14);
    assert_eq!(numg.kerning_group_count(), 0);
    assert_eq!(numg.kerning_pair_count(), 0);
    assert!(numg.glyph(b'0' as u16).is_some());
    assert!(numg.glyph(b'+' as u16).is_some());
    assert!(numg.glyph(b'A' as u16).is_none());

    let magc_path = find_file_case_insensitive(&data_dir, "magc.fnt").expect("magc path");
    let parsed = parse_fnt(&fs::read(&magc_path).expect("magc bytes")).expect("parse magc");
    assert_eq!(parsed, *magc);

    let wide = FontSet::load_dir_with_width(&data_dir, 1024).expect("load wide");
    assert_eq!(wide.font("16xy").expect("16xy").letter_spacing, -1);
    assert_eq!(wide.font("16xb").expect("16xb").letter_spacing, -1);
    assert_eq!(wide.font("16xx").expect("16xx").letter_spacing, -1);
    assert_eq!(wide.font("magc").expect("magc").letter_spacing, 0);
    assert!(fonts.role(FontRole::MainMenu, 640).is_some());
    assert_eq!(
        fonts
            .role(FontRole::Interface, 640)
            .expect("5pxy")
            .line_height,
        10
    );
    assert_eq!(
        fonts
            .role(FontRole::Interface, 1000)
            .expect("16xy")
            .line_height,
        15
    );

    // Glyph pages and 6-bit palette expansion.
    let raw_palette = fs::read(find_file_case_insensitive(&data_dir, "RPG.PAL").expect("pal"))
        .expect("read palette");
    assert!(
        raw_palette.iter().all(|&value| value <= 63),
        "RPG.PAL must be 6-bit"
    );
    let pages = GlyphPages::load(&data_dir).expect("load glyph pages");
    assert_eq!(pages.len(), 4);
    let expected_zero = [
        (0x4E, 35_989usize),
        (0x4F, 30_535),
        (0x50, 31_012),
        (0x51, 59_673),
    ];
    for (material, zeros) in expected_zero {
        let page = pages.page(material).expect("page present");
        let actual_zeros = page.indices().iter().filter(|&&index| index == 0).count();
        assert_eq!(actual_zeros, zeros, "zero texels on page {material:#X}");
        assert!(
            actual_zeros > 30_000,
            "page {material:#X} has transparent texels"
        );
        // A zero index texel decodes to fully transparent.
        let (zero_offset, _) = page
            .indices()
            .iter()
            .copied()
            .enumerate()
            .find(|(_, index)| *index == 0)
            .expect("page has transparent texels");
        let zero_x = (zero_offset % 256) as u32;
        let zero_y = (zero_offset / 256) as u32;
        assert_eq!(page.rgba_at(zero_x, zero_y), Some([0, 0, 0, 0]));
        // Find the first nonzero texel and verify it is opaque with palette color.
        let (offset, index) = page
            .indices()
            .iter()
            .copied()
            .enumerate()
            .find(|(_, index)| *index != 0)
            .expect("page has nonzero texels");
        let x = (offset % 256) as u32;
        let y = (offset / 256) as u32;
        let rgba = page.rgba_at(x, y).expect("rgba in bounds");
        let [r, g, b] = pages.palette().rgb(index);
        assert_eq!(rgba, [r, g, b, 255]);
    }
    // Index 232 in the magc glyph 'N' region is (57, 57, 10) in 6-bit DAC
    // values, which expands to bright gold.
    let palette = pages.palette();
    assert_eq!(palette.rgb(232), [231, 231, 40]);

    // Localized strings from e_panel.uni and Stage1.uni.
    let panel_uni =
        find_file_case_insensitive(&data_dir.join("lang").join("english"), "e_panel.uni")
            .expect("e_panel.uni");
    let mut localizer = Localizer::new();
    localizer.load_uni(&panel_uni).expect("load e_panel.uni");
    assert_eq!(localizer.resolve("opt0ng"), "New Game");
    assert_eq!(localizer.resolve("e_optqut"), "Quit");
    let copyright = localizer.resolve("pancop");
    assert!(
        copyright.contains("Copyright 2000 Infogrames"),
        "copyright = {copyright:?}"
    );
    let stage1 = find_stage1_uni(&data_dir).expect("Stage1.uni");
    localizer.load_uni(&stage1).expect("load Stage1.uni");
    assert_eq!(localizer.resolve("ah0001"), "Wake up, sir!");
    let as0001 = localizer.resolve("as0001");
    assert!(
        as0001.contains("I'm Ash, by the way"),
        "as0001 = {as0001:?}"
    );
    assert_eq!(localizer.resolve("no_such_key"), "no_such_key");

    // Measure and lay out real strings in their documented rectangles.
    let new_game = layout_text(
        magc,
        "New Game",
        UI_LAYOUT.main_menu.buttons[0],
        &opensoulbringer::text::TextStyle::centered(),
    );
    assert_eq!(new_game.lines.len(), 1);
    assert!(
        new_game.missing.is_empty(),
        "missing: {:?}",
        new_game.missing
    );
    assert_eq!(new_game.glyphs.len(), 7, "space has no visible quad");
    assert!(new_game.width > 40.0 && new_game.width < 150.0);
    let button = UI_LAYOUT.main_menu.buttons[0];
    assert!(new_game.glyphs.iter().all(|glyph| {
        glyph.material >= 0x4E
            && glyph.material <= 0x51
            && glyph.dest.x >= button.x - 1e-3
            && glyph.dest.right() <= button.right() + 1e-3
            && glyph.dest.y >= button.y - 1e-3
            && glyph.dest.bottom() <= button.bottom() + 1e-3
    }));
    let metrics = measure_text(
        magc,
        "New Game",
        &opensoulbringer::text::TextStyle::left(),
        None,
    );
    assert_eq!(metrics.line_count, 1);
    assert_eq!(metrics.line_height, 19);
    assert_eq!(metrics.height, 19.0);
    assert!(metrics.missing.is_empty());

    let line_layout = layout_text(
        magc,
        &localizer.resolve("ah0001"),
        UI_LAYOUT.dialogue.text_box,
        &opensoulbringer::text::TextStyle::right(),
    );
    assert_eq!(line_layout.lines.len(), 1);
    assert_eq!(
        line_layout.glyphs.len(),
        "Wake up, sir!".replace(' ', "").len()
    );
    assert!(line_layout.missing.is_empty());
    let box_rect = UI_LAYOUT.dialogue.text_box;
    assert!(line_layout.glyphs.iter().all(|glyph| {
        glyph.dest.x >= box_rect.x - 1e-3
            && glyph.dest.right() <= box_rect.right() + 1e-3
            && glyph.dest.y >= box_rect.y - 1e-3
            && glyph.dest.bottom() <= box_rect.bottom() + 1e-3
    }));

    let long_line = layout_text(
        magc,
        &as0001,
        UI_LAYOUT.dialogue.text_box,
        &opensoulbringer::text::TextStyle::right(),
    );
    assert!(long_line.total_lines > 2, "long Stage1 line wraps");
    assert!(
        long_line.glyphs.iter().all(|glyph| {
            glyph.dest.x >= box_rect.x - 1e-3
                && glyph.dest.right() <= box_rect.right() + 1e-3
                && glyph.dest.y >= box_rect.y - 1e-3
                && glyph.dest.bottom() <= box_rect.bottom() + 1e-3
        }),
        "clipped long line stays inside the dialogue box"
    );
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn real_assets_render_main_menu_hud_and_dialogue_to_temp_pngs() {
    let Some(data_dir) = game_data_dir() else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    assert!(
        data_dir.is_dir(),
        "data dir not found: {}",
        data_dir.display()
    );

    let config = RenderConfig::headless(640, 480);
    let mut renderer = Renderer::new(&config).expect("headless renderer");
    let assets = TextUiAssets::load(&mut renderer, &data_dir).expect("load text/UI assets");
    assert_eq!(assets.fonts.len(), 16);
    assert_eq!(assets.atlas.len(), 4);
    assert_eq!(assets.pages.len(), 4);
    assert_eq!(assets.textures.len(), 12, "6 menu tiles + 6 HUD pages");
    for material in [0x66, 0x67, 0x68, 0x69, 0x6A, 0x6B] {
        assert!(
            assets.texture(material).is_some(),
            "menu tile {material:#X}"
        );
    }
    for material in [0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x59] {
        assert!(assets.texture(material).is_some(), "HUD page {material:#X}");
    }
    assert_eq!(assets.localizer.resolve("opt0ng"), "New Game");
    assert_eq!(assets.localizer.resolve("ah0001"), "Wake up, sir!");
    assert!(
        assets.main_menu_background.is_some(),
        "composed main-menu background texture"
    );
    assert!(
        assets.trade_background.is_some(),
        "composed trade background texture"
    );
    assert_eq!(renderer.texture_count(), 18);

    let out_dir = temp_png_dir();
    let pid = std::process::id();

    // Main menu default frame.
    let state = MainMenuState::new();
    let menu_frame = render_main_menu_frame(&mut renderer, &assets, &state).expect("menu frame");
    assert_eq!((menu_frame.width(), menu_frame.height()), (640, 480));
    let non_black = menu_frame
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 8 || pixel[1] > 8 || pixel[2] > 8)
        .count();
    assert!(non_black > 100_000, "main menu tile frame has content");
    let menu_path = out_dir.join(format!("main_menu_{pid}.png"));
    menu_frame.save_png(&menu_path).expect("save menu png");
    println!("wrote {}", menu_path.display());

    // Hovered/selected Quit prompt frame.
    let mut quit_state = MainMenuState::with_selected(MainMenuAction::Quit.index());
    assert_eq!(quit_state.key_enter(), None);
    assert!(quit_state.quit_confirm_open());
    let quit_frame =
        render_main_menu_frame(&mut renderer, &assets, &quit_state).expect("quit confirm frame");
    assert_ne!(menu_frame, quit_frame, "quit prompt changes the frame");
    let quit_path = out_dir.join(format!("main_menu_quit_{pid}.png"));
    quit_frame.save_png(&quit_path).expect("save quit png");
    println!("wrote {}", quit_path.display());

    // HUD frame with health, mana, enemy health, and a message box.
    let mut hud = HudView::new(1.0, 0.75);
    hud.enemy_health = Some(0.5);
    hud.message = Some("Empty.".to_owned());
    let hud_frame = render_hud_frame(&mut renderer, &assets, &hud).expect("hud frame");
    assert_eq!((hud_frame.width(), hud_frame.height()), (640, 480));
    let mut red_pixels = 0usize;
    for y in 432..447 {
        for x in 163..285 {
            let pixel = hud_frame.pixel(x, y).expect("health pixel");
            if pixel[0] > pixel[1] + 8 && pixel[0] > pixel[2] + 8 {
                red_pixels += 1;
            }
        }
    }
    assert!(red_pixels > 100, "health fill should contain red pixels");
    let mut blue_pixels = 0usize;
    for y in 456..471 {
        for x in 163..254 {
            let pixel = hud_frame.pixel(x, y).expect("mana pixel");
            if pixel[2] > pixel[0] && pixel[2] >= pixel[1] && pixel[2] > 0 {
                blue_pixels += 1;
            }
        }
    }
    assert!(blue_pixels > 100, "mana fill should contain blue pixels");
    let hud_path = out_dir.join(format!("hud_{pid}.png"));
    hud_frame.save_png(&hud_path).expect("save hud png");
    println!("wrote {}", hud_path.display());

    // Dialogue frame with the real English line, choices, and Ash portrait.
    let mut dialogue =
        DialogueView::new("ah0001").with_choices(&["e_optlso", "e_optlsn", "e_optqut"]);
    dialogue.hovered_choice = Some(0);
    let portrait_path =
        find_file_case_insensitive(&data_dir.join("ports"), "ash.bin").expect("ports/ASH.bin");
    let portrait = assets
        .upload_palette_page(&mut renderer, &portrait_path)
        .expect("upload portrait page");
    dialogue.portrait_texture = Some(portrait);
    let dialogue_frame =
        render_dialogue_frame(&mut renderer, &assets, &dialogue).expect("dialogue frame");
    assert_eq!(
        (dialogue_frame.width(), dialogue_frame.height()),
        (640, 480)
    );
    // The portrait region contains real image pixels rather than the fallback
    // placeholder color (26, 24, 34).
    let portrait_rect = UI_LAYOUT.dialogue.portrait;
    let mut portrait_colored = 0usize;
    for y in (portrait_rect.y as u32 + 8)..(portrait_rect.bottom() as u32 - 8) {
        for x in (portrait_rect.x as u32 + 8)..(portrait_rect.right() as u32 - 8) {
            let pixel = dialogue_frame.pixel(x, y).expect("portrait pixel");
            if pixel != [26, 24, 34, 255] && pixel[3] == 255 {
                portrait_colored += 1;
            }
        }
    }
    assert!(portrait_colored > 2_000, "portrait page drew pixels");
    let dialogue_path = out_dir.join(format!("dialogue_{pid}.png"));
    dialogue_frame
        .save_png(&dialogue_path)
        .expect("save dialogue png");
    println!("wrote {}", dialogue_path.display());

    renderer
        .release_texture(portrait)
        .expect("release portrait");
    assert_eq!(renderer.texture_count(), 18);
    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
