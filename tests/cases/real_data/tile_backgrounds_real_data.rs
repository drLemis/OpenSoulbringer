//! Ignored real-data tests for the original journal and spell tile backgrounds.

use std::fs;
use std::path::{Path, PathBuf};

use crate::common::{Fixture, build_test_font};
use opensoulbringer::renderer::{
    Color, Quad, Rect, RenderConfig, Renderer, RgbaFrame, TextureId, UvRect,
};
use opensoulbringer::text::{PAGE_FILE_BYTES, PALETTE_BYTES, TextUiAssets, TileBackground};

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

fn render_texture_frame(renderer: &mut Renderer, texture: TextureId, dest: Rect) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    let quad = Quad::textured(texture, dest).with_uv(UvRect::FULL);
    renderer.draw_ui_quad(&quad).expect("draw texture");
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

fn synthetic_fixture_without_tiles() -> Fixture {
    let fixture = Fixture::new();
    let dir = fixture.path("ui_assets");
    fs::create_dir_all(&dir).expect("create synthetic ui dir");
    let mut palette = vec![0u8; PALETTE_BYTES];
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    fs::write(dir.join("RPG.PAL"), &palette).expect("write palette");
    let page = vec![0u8; PAGE_FILE_BYTES];
    for number in 78..=81 {
        fs::write(dir.join(format!("tpage{number}.bin")), &page).expect("write page");
    }
    let font = build_test_font();
    for name in ["magc.fnt", "hbut.fnt", "5pxy.fnt", "5pxx.fnt"] {
        fs::write(dir.join(name), &font).expect("write font");
    }
    fixture
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_tile_backgrounds_journal_spell_and_spell_examine_sheet_render() {
    let root = game_root();
    let data_dir = game_data_dir(&root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &data_dir).expect("load real UI assets");

    let journal = assets
        .tile_background(&mut renderer, TileBackground::Journal)
        .expect("journal tile lookup")
        .expect("journal qst tiles compose a texture");
    assert_eq!(
        Some(journal),
        assets
            .tile_background(&mut renderer, TileBackground::Journal)
            .expect("cached journal tile lookup")
    );
    let spell = assets
        .tile_background(&mut renderer, TileBackground::Spell)
        .expect("spell tile lookup")
        .expect("spell tiles compose a texture");
    assert_eq!(
        Some(spell),
        assets
            .tile_background(&mut renderer, TileBackground::Spell)
            .expect("cached spell tile lookup")
    );
    let examine = assets
        .spell_examine_sheet(&mut renderer)
        .expect("SPELLEX.BIN loads through the palette");
    assert_eq!(Some(examine), assets.spell_examine_sheet(&mut renderer));

    for (label, texture) in [("journal", journal), ("spell", spell)] {
        let first = render_texture_frame(&mut renderer, texture, Rect::new(0.0, 0.0, 640.0, 480.0));
        let second =
            render_texture_frame(&mut renderer, texture, Rect::new(0.0, 0.0, 640.0, 480.0));
        assert_eq!(
            first, second,
            "{label} background renders deterministically"
        );
        assert_eq!((first.width(), first.height()), (640, 480));
        let non_black = non_black_pixels(&first);
        assert!(
            non_black > 10_000,
            "{label} background should be non-empty, got {non_black} non-black pixels"
        );
    }

    let examine_first =
        render_texture_frame(&mut renderer, examine, Rect::new(0.0, 0.0, 256.0, 256.0));
    let examine_second =
        render_texture_frame(&mut renderer, examine, Rect::new(0.0, 0.0, 256.0, 256.0));
    assert_eq!(examine_first, examine_second);
    assert_eq!((examine_first.width(), examine_first.height()), (640, 480));
    assert!(
        non_black_pixels(&examine_first) > 100,
        "SPELLEX sheet should draw content"
    );

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);

    // Synthetic data without qst/spel/SPELLEX files caches misses and returns None.
    let fixture = synthetic_fixture_without_tiles();
    let synthetic_dir = fixture.path("ui_assets");
    let assets = TextUiAssets::load(&mut renderer, &synthetic_dir).expect("load synthetic assets");
    for _ in 0..2 {
        assert_eq!(
            assets
                .tile_background(&mut renderer, TileBackground::Journal)
                .expect("missing journal lookup"),
            None
        );
        assert_eq!(
            assets
                .tile_background(&mut renderer, TileBackground::Spell)
                .expect("missing spell lookup"),
            None
        );
        assert_eq!(assets.spell_examine_sheet(&mut renderer), None);
    }
    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
