//! P8.7.1 scaling tests: HUD, sprite quads, and canvas-authored overlays must
//! stay proportional at 640x480, 1024x768, and non-4:3 output sizes.

use std::collections::BTreeMap;

use crate::common::Fixture;
use opensoulbringer::render3d::camera::{Camera, Projection};
use opensoulbringer::render3d::sprites::{CharacterPages, SpriteCache, SpriteQuad};
use opensoulbringer::render3d::{
    HudAssets, HudClickSparkle, HudMessageState, HudState, click_sparkle_source_pixels, draw_hud,
};
use opensoulbringer::renderer::{
    Color, Rect, RenderConfig, Renderer, RgbaFrame, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH,
};
use opensoulbringer::text::{FNT_RECORD_MARKER, FNT_RECORD_TAIL};

const B16_PAGE_BYTES: usize = 256 * 256 * 2;
const BIN_PAGE_BYTES: usize = 256 * 256;
const PALETTE_BYTES: usize = 768;

fn solid_b16(word: u16) -> Vec<u8> {
    let mut out = Vec::with_capacity(B16_PAGE_BYTES);
    for _ in 0..256 * 256 {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out
}

fn synthetic_fnt() -> Vec<u8> {
    let codes: Vec<u16> = (0x20u16..=0x7E).collect();
    let mut out = Vec::with_capacity(2 + codes.len() * 32);
    out.extend_from_slice(&(codes.len() as u16).to_le_bytes());
    for code in codes {
        let (material, width, height) = if code == 0x20 {
            (0i32, 4i32, 0i32)
        } else {
            (0x4Ei32, 4i32, 6i32)
        };
        out.extend_from_slice(&code.to_le_bytes());
        out.extend_from_slice(&FNT_RECORD_MARKER.to_le_bytes());
        out.extend_from_slice(&material.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // u
        out.extend_from_slice(&0i32.to_le_bytes()); // v
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes()); // rotated
        out.extend_from_slice(&0i16.to_le_bytes()); // y_offset
        out.extend_from_slice(&FNT_RECORD_TAIL.to_le_bytes());
    }
    out
}

fn hud_fixture() -> Fixture {
    let fixture = Fixture::new();
    let mut palette = vec![0u8; PALETTE_BYTES];
    palette[3..6].copy_from_slice(&[63, 63, 63]); // 1: opaque white
    palette[6..9].copy_from_slice(&[63, 0, 0]); // 2: opaque red (cursor)
    fixture.write("data/RPG.PAL", &palette);
    for page in [
        "tpage73.b16",
        "tpage74.b16",
        "tpage75.b16",
        "tpage77.b16",
        "tpage89.b16",
    ] {
        fixture.write(&format!("data/{page}"), &solid_b16(0xFFFF));
    }
    // Cursor page: every texel uses palette index 2 (red).
    fixture.write("data/tpage82.bin", &vec![2u8; BIN_PAGE_BYTES]);
    // Font glyph pages: every texel uses palette index 1 (white).
    for page in ["tpage78.bin", "tpage79.bin", "tpage80.bin", "tpage81.bin"] {
        fixture.write(&format!("data/{page}"), &vec![1u8; BIN_PAGE_BYTES]);
    }
    let fnt = synthetic_fnt();
    for font in ["hbut.fnt", "5pxy.fnt", "5pxb.fnt"] {
        fixture.write(&format!("data/{font}"), &fnt);
    }
    fixture
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bounds {
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
}

impl Bounds {
    fn from_frame(frame: &RgbaFrame, predicate: impl Fn([u8; 4]) -> bool) -> Option<Self> {
        let mut bounds: Option<Self> = None;
        for y in 0..frame.height() {
            for x in 0..frame.width() {
                let pixel = frame.pixel(x, y).expect("frame pixel");
                if !predicate(pixel) {
                    continue;
                }
                bounds = Some(match bounds {
                    None => Self {
                        min_x: x,
                        min_y: y,
                        max_x: x,
                        max_y: y,
                    },
                    Some(mut current) => {
                        current.min_x = current.min_x.min(x);
                        current.min_y = current.min_y.min(y);
                        current.max_x = current.max_x.max(x);
                        current.max_y = current.max_y.max(y);
                        current
                    }
                });
            }
        }
        bounds
    }

    /// Pixel-edge rectangle (`max` is inclusive, so the right/bottom edges are
    /// one past the last lit pixel).
    fn to_rect(self) -> Rect {
        Rect::new(
            self.min_x as f32,
            self.min_y as f32,
            (self.max_x + 1 - self.min_x) as f32,
            (self.max_y + 1 - self.min_y) as f32,
        )
    }
}

fn assert_rect_close(actual: Rect, expected: Rect, tolerance: f32, context: &str) {
    let edge = |a: f32, e: f32| (a - e).abs() <= tolerance;
    assert!(
        edge(actual.x, expected.x)
            && edge(actual.y, expected.y)
            && edge(actual.right(), expected.right())
            && edge(actual.bottom(), expected.bottom()),
        "{context}: expected rect {expected:?}, got {actual:?} (tolerance {tolerance})"
    );
}

fn render_hud_frame(renderer: &mut Renderer, assets: &HudAssets, state: &HudState) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    draw_hud(renderer, assets, state).expect("draw HUD");
    renderer.end_frame().expect("end frame")
}

#[test]
fn hud_and_cursor_scale_proportionally_at_4x3_and_non_4x3_sizes() {
    let fixture = hud_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = HudAssets::load(&mut renderer, &fixture.root).expect("synthetic HUD assets");
    let state = HudState::reference_arrival();

    let sizes = [(640u32, 480u32), (1024, 768), (1024, 600)];
    for (width, height) in sizes {
        renderer.resize(width, height).expect("resize renderer");
        let frame = render_hud_frame(&mut renderer, &assets, &state);
        assert_eq!((frame.width(), frame.height()), (width, height));

        // The software cursor is a solid red 18x18 canvas rect at CURSOR_DEST.
        let cursor_bounds = Bounds::from_frame(&frame, |pixel| {
            pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40
        })
        .expect("cursor pixels");
        let expected_cursor = renderer.ui_to_output_rect(Rect::new(310.0, 93.0, 18.0, 18.0));
        assert_rect_close(
            cursor_bounds.to_rect(),
            expected_cursor,
            2.5,
            &format!("cursor at {width}x{height}"),
        );

        // The right-column HUD tile maps from canvas x=600/y=100 to white;
        // an unscaled (640-based) point stays black in open playfield.
        let tile_x = (600.0 * width as f32 / UI_CANVAS_WIDTH as f32) as u32;
        let tile_y = (100.0 * height as f32 / UI_CANVAS_HEIGHT as f32) as u32;
        assert_eq!(
            frame.pixel(tile_x, tile_y),
            Some([255, 255, 255, 255]),
            "right HUD tile must scale to {width}x{height}"
        );
        let field_x = (100.0 * width as f32 / UI_CANVAS_WIDTH as f32) as u32;
        let field_y = (100.0 * height as f32 / UI_CANVAS_HEIGHT as f32) as u32;
        assert_eq!(
            frame.pixel(field_x, field_y),
            Some([0, 0, 0, 255]),
            "open playfield must stay black at {width}x{height}"
        );
        if (width, height) != (640, 480) {
            let old_cursor_center = frame.pixel(319, 102).expect("old cursor pixel");
            assert!(
                !(old_cursor_center[0] > 200
                    && old_cursor_center[1] < 40
                    && old_cursor_center[2] < 40),
                "cursor must not stay at raw 640x480 pixels at {width}x{height}"
            );
        }
    }
    assets.release(&mut renderer);
}

#[test]
fn movement_click_sparkle_uses_cursor_page_frames_and_scales_with_output() {
    assert_eq!(
        click_sparkle_source_pixels(0),
        Some([0.0, 192.0, 31.0, 223.0])
    );
    assert_eq!(
        click_sparkle_source_pixels(7),
        Some([224.0, 192.0, 255.0, 223.0])
    );
    assert_eq!(
        click_sparkle_source_pixels(8),
        Some([0.0, 224.0, 31.0, 255.0])
    );
    assert_eq!(
        click_sparkle_source_pixels(15),
        Some([224.0, 224.0, 255.0, 255.0])
    );
    assert_eq!(click_sparkle_source_pixels(16), None);

    let fixture = hud_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = HudAssets::load(&mut renderer, &fixture.root).expect("synthetic HUD assets");
    let mut state = HudState::reference_arrival();
    state.cursor = None;
    state.sparkle = Some(HudClickSparkle {
        center: [100.0, 80.0],
        frame: 0,
    });
    for (width, height) in [(640u32, 480u32), (1024, 768), (1024, 600)] {
        renderer.resize(width, height).expect("resize renderer");
        let frame = render_hud_frame(&mut renderer, &assets, &state);
        let red = |pixel: [u8; 4]| pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40;
        let bounds = Bounds::from_frame(&frame, red)
            .expect("sparkle pixels")
            .to_rect();
        let expected = renderer.ui_to_output_rect(Rect::new(84.0, 64.0, 32.0, 32.0));
        assert_rect_close(
            bounds,
            expected,
            2.5,
            &format!("sparkle bounds at {width}x{height}"),
        );
    }
    assets.release(&mut renderer);

    // Only the first ring cell is opaque: frame 0 renders it and frame 1
    // samples the next cell (transparent in this synthetic page).
    let fixture = hud_fixture();
    let mut page = vec![0u8; BIN_PAGE_BYTES];
    for y in 192..224 {
        for x in 0..32 {
            page[y * 256 + x] = 2;
        }
    }
    fixture.write("data/tpage82.bin", &page);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = HudAssets::load(&mut renderer, &fixture.root).expect("synthetic HUD assets");
    let mut state = HudState::reference_arrival();
    state.cursor = None;
    state.sparkle = Some(HudClickSparkle {
        center: [100.0, 80.0],
        frame: 0,
    });
    let frame_zero = render_hud_frame(&mut renderer, &assets, &state);
    assert!(
        Bounds::from_frame(&frame_zero, |pixel| pixel[0] > 200
            && pixel[1] < 40
            && pixel[2] < 40)
        .is_some(),
        "frame 0 must sample the first ring cell"
    );
    state.sparkle = Some(HudClickSparkle {
        center: [100.0, 80.0],
        frame: 1,
    });
    let frame_one = render_hud_frame(&mut renderer, &assets, &state);
    assert!(
        Bounds::from_frame(&frame_one, |pixel| pixel[0] > 200
            && pixel[1] < 40
            && pixel[2] < 40)
        .is_none(),
        "frame 1 must sample the next ring cell"
    );
    assets.release(&mut renderer);
}

#[test]
fn hud_message_box_scales_proportionally() {
    let fixture = hud_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = HudAssets::load(&mut renderer, &fixture.root).expect("synthetic HUD assets");
    let mut state = HudState::reference_arrival();
    state.cursor = None;
    state.messages = vec![HudMessageState::new("OK", None)];

    let border = |pixel: [u8; 4]| pixel[0] == 168 && pixel[1] == 138 && pixel[2] == 72;
    let frame_640 = render_hud_frame(&mut renderer, &assets, &state);
    let base_bounds = Bounds::from_frame(&frame_640, border)
        .expect("message box border at 640x480")
        .to_rect();

    for (width, height) in [(1024u32, 768u32), (1024, 600)] {
        renderer.resize(width, height).expect("resize renderer");
        let frame = render_hud_frame(&mut renderer, &assets, &state);
        let bounds = Bounds::from_frame(&frame, border)
            .expect("message box border")
            .to_rect();
        let expected = renderer.ui_to_output_rect(base_bounds);
        assert_rect_close(
            bounds,
            expected,
            2.5,
            &format!("HUD message box at {width}x{height}"),
        );
    }
    assets.release(&mut renderer);
}

#[test]
fn sprite_quads_scale_proportionally_with_output_size() {
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut pages = BTreeMap::new();
    pages.insert(0u8, vec![255u8; 256 * 256 * 4]);
    let mut cache = SpriteCache::from_pages(CharacterPages { pages });
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let world_corners = [
        [-40.0, 0.0, 360.0],
        [40.0, 0.0, 360.0],
        [40.0, 0.0, 160.0],
        [-40.0, 0.0, 160.0],
    ];
    let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

    for (width, height) in [(640u32, 480u32), (1024, 768), (1024, 600)] {
        renderer.resize(width, height).expect("resize renderer");
        let projection = Projection::for_output(camera, width, height);
        let mut screen = [[0.0f32; 2]; 4];
        let mut z = [0.0f32; 4];
        for (index, corner) in world_corners.iter().enumerate() {
            let projected = projection
                .project(corner[0], corner[1], corner[2])
                .expect("projected sprite corner");
            screen[index] = [projected.sx, projected.sy];
            z[index] = projected.z;
        }
        let quad = SpriteQuad {
            part: "test".to_owned(),
            page_slot: 0,
            uv,
            corners: world_corners,
            screen,
            z,
            depth: 1000.0,
            shade: 0,
        };
        let expected = quad.screen_bounds();
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::BLACK).expect("clear frame");
        assert!(cache.draw_quad(&mut renderer, &quad).expect("draw sprite"));
        let frame = renderer.end_frame().expect("end frame");
        let bounds = Bounds::from_frame(&frame, |pixel| {
            pixel[0] > 20 || pixel[1] > 20 || pixel[2] > 20
        })
        .expect("sprite pixels")
        .to_rect();
        assert_rect_close(
            bounds,
            expected,
            2.5,
            &format!("world sprite quad at {width}x{height}"),
        );
    }
    cache.release(&mut renderer);
}
