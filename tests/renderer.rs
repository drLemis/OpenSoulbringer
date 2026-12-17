//! Phase 3.2 renderer integration tests.
//!
//! Every test uses small headless output sizes (32x32 to 320x240) so the
//! suite stays fast. PNG captures are written only to temporary directories.

use std::fs;
use std::path::PathBuf;

use opensoulbringer::data::b16;
use opensoulbringer::renderer::{
    BackendKind, BackendPreference, Color, FilterMode, MAX_DIMENSION, Quad, Rect, RenderConfig,
    Renderer, RendererError, TriangleBatch, UvRect, Vertex,
};

fn init_headless(width: u32, height: u32) -> Renderer {
    let config = RenderConfig::headless(width, height);
    Renderer::new(&config).unwrap_or_else(|err| panic!("headless renderer init failed: {err}"))
}

fn assert_pixel_near(
    frame: &opensoulbringer::renderer::RgbaFrame,
    x: u32,
    y: u32,
    expected: [u8; 4],
    tolerance: u8,
    label: &str,
) {
    let actual = frame
        .pixel(x, y)
        .unwrap_or_else(|| panic!("{label}: pixel ({x},{y}) is out of bounds"));
    let ok = actual
        .iter()
        .zip(expected.iter())
        .all(|(a, e)| a.abs_diff(*e) <= tolerance);
    assert!(
        ok,
        "{label}: pixel ({x},{y}) = {actual:?}, expected {expected:?} within +/-{tolerance}"
    );
}

/// 8x8 opaque texture with four solid quadrants:
/// top-left red, top-right green, bottom-left blue, bottom-right yellow.
fn quadrant_texture_rgba() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(8 * 8 * 4);
    for y in 0..8 {
        for x in 0..8 {
            let color = match (x < 4, y < 4) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 0, 255],
            };
            pixels.extend_from_slice(&color);
        }
    }
    pixels
}

/// Synthetic raw 256x256 `.b16` page with four solid quadrants:
/// top-left opaque red, top-right opaque green, bottom-left opaque blue,
/// bottom-right transparent.
fn quadrant_b16_page() -> Vec<u8> {
    let mut bytes = vec![0u8; b16::RAW_FILE_BYTES];
    for y in 0..b16::HEIGHT {
        for x in 0..b16::WIDTH {
            let word: u16 = match (x < 128, y < 128) {
                (true, true) => 0xFC00,   // opaque, r = 31 -> red
                (false, true) => 0x83E0,  // opaque, g = 31 -> green
                (true, false) => 0x801F,  // opaque, b = 31 -> blue
                (false, false) => 0x0000, // transparent black
            };
            let offset = ((y as usize) * (b16::WIDTH as usize) + (x as usize)) * 2;
            bytes[offset..offset + 2].copy_from_slice(&word.to_le_bytes());
        }
    }
    bytes
}

fn solid_b16_page(word: u16) -> Vec<u8> {
    let mut bytes = vec![0u8; b16::RAW_FILE_BYTES];
    for pair in bytes.chunks_exact_mut(2) {
        pair.copy_from_slice(&word.to_le_bytes());
    }
    bytes
}

fn build_b16_container(pages: &[Vec<u8>]) -> Vec<u8> {
    let mut header = vec![b16::SLOT_UNUSED; b16::CONTAINER_HEADER_BYTES];
    header[0] = b16::CONTAINER_PREFIX_BYTE;
    for (index, _) in pages.iter().enumerate() {
        // File byte offset equals the slot index; slots start at file offset 35.
        header[35 + index] = index as u8;
    }
    let mut bytes = header;
    for page in pages {
        bytes.extend_from_slice(page);
    }
    bytes
}

fn temp_png_path(name: &str) -> PathBuf {
    let mut path = std::env::temp_dir();
    path.push("opensoulbringer_renderer_tests");
    path.push(format!("{}_{}.png", name, std::process::id()));
    path
}

#[test]
fn renderer_headless_clear_color_readback() {
    let config = RenderConfig::headless(64, 64);
    let mut renderer = Renderer::new(&config).expect("headless init with default backend");
    if cfg!(windows) {
        assert_eq!(
            renderer.resolved_backend(),
            BackendKind::D3D12,
            "default Auto backend must resolve to D3D12 on Windows"
        );
    }
    assert_eq!(renderer.config().backend, BackendPreference::Auto);
    assert_eq!(renderer.output_size(), (64, 64));
    assert_eq!(renderer.ui_canvas_size(), (640, 480));

    assert!(matches!(
        renderer.capture_frame(),
        Err(RendererError::NoFrameAvailable)
    ));

    let color = Color::rgba(0x12, 0x34, 0x56, 0xFF);
    renderer.begin_frame().expect("begin frame");
    renderer.clear(color).expect("clear");
    let frame = renderer.end_frame().expect("end frame");

    assert_eq!((frame.width(), frame.height()), (64, 64));
    assert_eq!(frame.pixels().len(), 64 * 64 * 4);
    for (index, pixel) in frame.pixels().chunks_exact(4).enumerate() {
        assert_eq!(
            pixel,
            color.to_rgba(),
            "pixel {index} must match the clear color"
        );
    }
    assert_eq!(frame.pixel(0, 0), Some([0x12, 0x34, 0x56, 0xFF]));
    assert_eq!(frame.pixel(63, 63), Some([0x12, 0x34, 0x56, 0xFF]));
    assert_eq!(frame.pixel(64, 0), None);
    assert_eq!(renderer.capture_frame().expect("capture"), frame);
    assert_eq!(renderer.last_frame(), Some(&frame));

    // A new frame without an explicit clear() resets to opaque black.
    renderer.begin_frame().expect("begin second frame");
    let frame = renderer.end_frame().expect("end second frame");
    assert_eq!(frame.pixel(32, 32), Some([0, 0, 0, 255]));
}

#[test]
fn renderer_vulkan_backend_is_selectable_headless() {
    let config = RenderConfig::headless(32, 32).with_backend(BackendPreference::Vulkan);
    let mut renderer = Renderer::new(&config).expect("Vulkan headless renderer must initialize");
    assert_eq!(renderer.resolved_backend(), BackendKind::Vulkan);
    assert_eq!(renderer.config().backend, BackendPreference::Vulkan);

    renderer.begin_frame().expect("begin frame");
    renderer
        .clear(Color::rgb(7, 200, 90))
        .expect("clear on Vulkan");
    let frame = renderer.end_frame().expect("end frame on Vulkan");
    assert_eq!((frame.width(), frame.height()), (32, 32));
    for pixel in frame.pixels().chunks_exact(4) {
        assert_eq!(pixel, [7, 200, 90, 255]);
    }
}

#[test]
fn renderer_textured_quad_raw_rgba() {
    let mut renderer = init_headless(64, 64);
    let texture_id = renderer
        .create_texture_rgba(8, 8, &quadrant_texture_rgba())
        .expect("create raw RGBA texture");
    assert_eq!(renderer.texture_size(texture_id).expect("size"), (8, 8));
    assert_eq!(renderer.texture_count(), 1);

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .draw_world_quad(&Quad::textured(texture_id, Rect::new(0.0, 0.0, 64.0, 64.0)))
        .expect("draw textured quad");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(8, 8), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(56, 8), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(8, 56), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(56, 56), Some([255, 255, 0, 255]));

    // UV sub-rectangle: stretch only the top-left 4x4 source quadrant.
    let uv = UvRect::from_pixels(0.0, 0.0, 4.0, 4.0, 8, 8);
    renderer.begin_frame().expect("begin UV frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .draw_world_quad(&Quad::textured(texture_id, Rect::new(0.0, 0.0, 64.0, 64.0)).with_uv(uv))
        .expect("draw UV quad");
    let frame = renderer.end_frame().expect("end UV frame");
    assert_eq!(frame.pixel(8, 8), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(56, 56), Some([255, 0, 0, 255]));
}

#[test]
fn renderer_textured_quad_b16_page_and_container() {
    let page_bytes = quadrant_b16_page();
    // The synthetic fixture must agree with the Phase 1 decoder.
    let decoded = b16::RawPage::from_bytes(&page_bytes).expect("b16 fixture decodes");
    let decoded_rgba = decoded.rgba8_bytes();
    assert_eq!(&decoded_rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!(&decoded_rgba[4..8], &[255, 0, 0, 255]);

    let mut renderer = init_headless(64, 64);
    let from_bytes = renderer
        .create_texture_b16_page(&page_bytes)
        .expect("create b16 page texture");
    assert_eq!(renderer.texture_size(from_bytes).expect("size"), (256, 256));
    let from_decoded = renderer
        .upload_b16_page(&decoded)
        .expect("upload decoded b16 page");
    assert_eq!(
        renderer.texture_size(from_decoded).expect("size"),
        (256, 256)
    );
    assert_eq!(renderer.texture_count(), 2);

    let draw_page = |renderer: &mut Renderer, texture| {
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::BLACK).expect("clear");
        renderer
            .draw_world_quad(&Quad::textured(texture, Rect::new(0.0, 0.0, 64.0, 64.0)))
            .expect("draw b16 quad");
        renderer.end_frame().expect("end frame")
    };
    let frame = draw_page(&mut renderer, from_bytes);
    assert_eq!(frame.pixel(8, 8), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(56, 8), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(8, 56), Some([0, 0, 255, 255]));
    // Transparent quadrant leaves the black clear color untouched.
    assert_eq!(frame.pixel(56, 56), Some([0, 0, 0, 255]));

    let decor_frame = draw_page(&mut renderer, from_decoded);
    assert_eq!(
        frame, decor_frame,
        "byte and decoded b16 uploads must match"
    );

    // Raw bytes passed to the multi-page helper: one texture.
    let raw_ids = renderer
        .create_textures_b16(&page_bytes)
        .expect("raw b16 via create_textures_b16");
    assert_eq!(raw_ids.len(), 1);
    assert_eq!(renderer.texture_size(raw_ids[0]).expect("size"), (256, 256));

    // Container: page 0 solid blue, page 1 solid red.
    let container = build_b16_container(&[solid_b16_page(0x801F), solid_b16_page(0xFC00)]);
    let container_ids = renderer
        .create_textures_b16(&container)
        .expect("container b16");
    assert_eq!(container_ids.len(), 2);
    assert_eq!(renderer.texture_count(), 2 + 1 + 2);

    renderer.begin_frame().expect("begin container frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .draw_world_quad(&Quad::textured(
            container_ids[0],
            Rect::new(0.0, 0.0, 32.0, 64.0),
        ))
        .expect("draw container page 0");
    renderer
        .draw_world_quad(&Quad::textured(
            container_ids[1],
            Rect::new(32.0, 0.0, 32.0, 64.0),
        ))
        .expect("draw container page 1");
    let frame = renderer.end_frame().expect("end container frame");
    assert_eq!(frame.pixel(8, 8), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(40, 8), Some([255, 0, 0, 255]));
    for id in container_ids
        .into_iter()
        .chain(raw_ids)
        .chain([from_bytes, from_decoded])
    {
        renderer.release_texture(id).expect("release");
    }
    assert_eq!(renderer.texture_count(), 0);
}

#[test]
fn renderer_alpha_blending() {
    let mut renderer = init_headless(64, 64);

    // Solid half-transparent red over opaque blue.
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLUE).expect("clear blue");
    renderer
        .draw_screen_rect(Rect::new(0.0, 0.0, 32.0, 64.0), Color::rgba(255, 0, 0, 128))
        .expect("draw translucent red");
    let frame = renderer.end_frame().expect("end frame");
    assert_pixel_near(
        &frame,
        8,
        8,
        [128, 0, 127, 255],
        2,
        "solid red alpha over blue",
    );
    assert_eq!(frame.pixel(40, 8), Some([0, 0, 255, 255]));

    // Half-transparent textured pixel and fully transparent texel.
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for _ in 0..16 {
        rgba.extend_from_slice(&[255, 0, 0, 128]);
    }
    let translucent = renderer
        .create_texture_rgba(4, 4, &rgba)
        .expect("create translucent texture");
    let mut clear_rgba = Vec::with_capacity(4 * 4 * 4);
    for _ in 0..16 {
        clear_rgba.extend_from_slice(&[0, 255, 0, 0]);
    }
    let invisible = renderer
        .create_texture_rgba(4, 4, &clear_rgba)
        .expect("create transparent texture");

    renderer.begin_frame().expect("begin textured blend frame");
    renderer.clear(Color::BLUE).expect("clear blue");
    renderer
        .draw_screen_quad(&Quad::textured(
            translucent,
            Rect::new(0.0, 0.0, 32.0, 64.0),
        ))
        .expect("draw translucent texture");
    renderer
        .draw_screen_quad(&Quad::textured(invisible, Rect::new(32.0, 0.0, 32.0, 64.0)))
        .expect("draw transparent texture");
    let frame = renderer.end_frame().expect("end textured blend frame");
    assert_pixel_near(
        &frame,
        8,
        8,
        [128, 0, 127, 255],
        2,
        "textured red alpha over blue",
    );
    assert_eq!(frame.pixel(40, 8), Some([0, 0, 255, 255]));

    // Opaque replacement.
    renderer.begin_frame().expect("begin opaque frame");
    renderer.clear(Color::BLUE).expect("clear blue");
    renderer
        .draw_screen_rect(Rect::new(0.0, 0.0, 32.0, 64.0), Color::GREEN)
        .expect("draw opaque green");
    let frame = renderer.end_frame().expect("end opaque frame");
    assert_eq!(frame.pixel(8, 8), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(40, 8), Some([0, 0, 255, 255]));
}

#[test]
fn renderer_clipping() {
    let mut renderer = init_headless(64, 64);

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .set_clip_rect(Some(Rect::new(16.0, 16.0, 32.0, 32.0)))
        .expect("set clip");
    renderer
        .draw_screen_rect(Rect::new(0.0, 0.0, 64.0, 64.0), Color::WHITE)
        .expect("draw white");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(16, 16), Some([255, 255, 255, 255]));
    assert_eq!(frame.pixel(47, 47), Some([255, 255, 255, 255]));
    for (x, y) in [(0, 0), (15, 16), (16, 15), (48, 16), (16, 48), (63, 63)] {
        assert_eq!(
            frame.pixel(x, y),
            Some([0, 0, 0, 255]),
            "pixel ({x},{y}) must be clipped"
        );
    }

    // Nested push/pop clipping.
    renderer.begin_frame().expect("begin nested clip frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .push_clip_rect(Rect::new(8.0, 8.0, 32.0, 32.0))
        .expect("push outer clip");
    renderer
        .push_clip_rect(Rect::new(24.0, 24.0, 32.0, 32.0))
        .expect("push inner clip");
    renderer
        .draw_screen_rect(Rect::new(0.0, 0.0, 64.0, 64.0), Color::GREEN)
        .expect("draw green");
    renderer.pop_clip_rect().expect("pop inner clip");
    // Clip is now the outer rectangle [8,40).
    renderer
        .draw_screen_rect(Rect::new(8.0, 8.0, 16.0, 16.0), Color::RED)
        .expect("draw red");
    renderer.pop_clip_rect().expect("pop outer clip");
    // Clip is now the full 64x64 frame again.
    renderer
        .draw_screen_rect(Rect::new(0.0, 48.0, 8.0, 8.0), Color::BLUE)
        .expect("draw blue");
    let frame = renderer.end_frame().expect("end nested clip frame");
    // Outer clip [8,40) accepted red at [8,24); the inner clip limited green to
    // the intersection [24,40).
    assert_eq!(frame.pixel(8, 8), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(23, 23), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(24, 24), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(39, 39), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(40, 8), Some([0, 0, 0, 255]));
    assert_eq!(frame.pixel(2, 50), Some([0, 0, 255, 255]));

    // None restores the full frame.
    renderer.begin_frame().expect("begin reset clip frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer.set_clip_rect(None).expect("reset clip");
    renderer
        .draw_screen_rect(Rect::new(0.0, 0.0, 64.0, 64.0), Color::RED)
        .expect("draw red");
    let frame = renderer.end_frame().expect("end reset clip frame");
    assert_eq!(frame.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(63, 63), Some([255, 0, 0, 255]));
}

#[test]
fn renderer_ui_canvas_mapping_4x3_and_16x9() {
    let mut renderer = init_headless(320, 240);
    assert_eq!(
        renderer.ui_to_output_rect(Rect::new(320.0, 240.0, 320.0, 240.0)),
        Rect::new(160.0, 120.0, 160.0, 120.0)
    );

    // 4:3 output (320x240): canvas scale is 0.5 in both axes.
    renderer.begin_frame().expect("begin 4:3 frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::BLUE)
        .expect("draw full UI canvas");
    renderer
        .draw_ui_rect(Rect::new(320.0, 240.0, 320.0, 240.0), Color::GREEN)
        .expect("draw bottom-right quadrant");
    let frame = renderer.end_frame().expect("end 4:3 frame");
    assert_eq!(frame.pixel(0, 0), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(159, 119), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(160, 120), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(319, 239), Some([0, 255, 0, 255]));

    // 16:9 output (320x180): canvas maps x * 320/640, y * 180/480.
    renderer.resize(320, 180).expect("resize to 16:9");
    assert_eq!(renderer.output_size(), (320, 180));
    assert_eq!(
        renderer.ui_to_output_rect(Rect::new(0.0, 0.0, 320.0, 240.0)),
        Rect::new(0.0, 0.0, 160.0, 90.0)
    );

    renderer.begin_frame().expect("begin 16:9 frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::BLUE)
        .expect("draw full canvas 16:9");
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 320.0, 240.0), Color::RED)
        .expect("draw top-left canvas quarter 16:9");
    let frame = renderer.end_frame().expect("end 16:9 frame");
    assert_eq!((frame.width(), frame.height()), (320, 180));
    assert_eq!(frame.pixel(80, 45), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(159, 89), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(160, 45), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(80, 90), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(240, 135), Some([0, 0, 255, 255]));

    // UI clipping rectangle in canvas units: right half of the canvas maps to
    // output x 160..320, y 0..90.
    renderer.begin_frame().expect("begin 16:9 UI clip frame");
    renderer.clear(Color::BLUE).expect("clear");
    renderer
        .set_ui_clip_rect(Some(Rect::new(320.0, 0.0, 320.0, 240.0)))
        .expect("set UI clip");
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::RED)
        .expect("draw clipped UI");
    let frame = renderer.end_frame().expect("end 16:9 UI clip frame");
    assert_eq!(frame.pixel(80, 45), Some([0, 0, 255, 255]));
    assert_eq!(frame.pixel(240, 45), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(240, 100), Some([0, 0, 255, 255]));
}

#[test]
fn renderer_world_depth_and_ui_order() {
    let mut renderer = init_headless(64, 64);
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");

    // Near red quad first, then far blue quad over the same pixels: depth test
    // must keep the near red quad.
    renderer
        .draw_world_quad(&Quad::solid(Rect::new(0.0, 0.0, 32.0, 32.0), Color::RED).with_z(0.2))
        .expect("near red");
    renderer
        .draw_world_quad(&Quad::solid(Rect::new(0.0, 0.0, 32.0, 32.0), Color::BLUE).with_z(0.8))
        .expect("far blue");
    // Far green quad with no nearer pixel: visible.
    renderer
        .draw_world_quad(&Quad::solid(Rect::new(32.0, 0.0, 32.0, 32.0), Color::GREEN).with_z(0.8))
        .expect("far green");
    // UI draw at canvas (0,0,160,120) maps to output (0,0,16,16) and ignores
    // depth, so it draws over the world quad even at z = 0.
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 160.0, 120.0), Color::rgb(255, 255, 0))
        .expect("UI overlay");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(24, 24), Some([255, 0, 0, 255]));
    assert_eq!(frame.pixel(40, 8), Some([0, 255, 0, 255]));
    assert_eq!(frame.pixel(8, 8), Some([255, 255, 0, 255]));
    assert_eq!(frame.pixel(50, 50), Some([0, 0, 0, 255]));
}

#[test]
fn renderer_world_triangles_render() {
    let mut renderer = init_headless(64, 64);
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    let batch = TriangleBatch::new(
        None,
        vec![
            Vertex::new(32.0, 8.0, 0.5, 0.5, 0.0, Color::WHITE),
            Vertex::new(56.0, 56.0, 0.5, 1.0, 1.0, Color::WHITE),
            Vertex::new(8.0, 56.0, 0.5, 0.0, 1.0, Color::WHITE),
        ],
    );
    renderer
        .draw_world(&[opensoulbringer::renderer::WorldDraw::Triangles(batch)])
        .expect("draw triangles");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(32, 40), Some([255, 255, 255, 255]));
    assert_eq!(frame.pixel(4, 4), Some([0, 0, 0, 255]));
    assert_eq!(frame.pixel(60, 60), Some([0, 0, 0, 255]));
}

fn draw_deterministic_scene(
    renderer: &mut Renderer,
    texture: opensoulbringer::renderer::TextureId,
) -> opensoulbringer::renderer::RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::rgb(12, 24, 36)).expect("clear");
    renderer
        .draw_screen_rect(Rect::new(2.0, 2.0, 20.0, 10.0), Color::rgb(180, 60, 30))
        .expect("screen rect");
    renderer
        .draw_world_quad(
            &Quad::textured(texture, Rect::new(10.0, 10.0, 32.0, 32.0))
                .with_z(0.6)
                .with_uv(UvRect::from_pixels(0.0, 0.0, 4.0, 4.0, 8, 8)),
        )
        .expect("world textured quad");
    renderer
        .draw_world_triangles(&TriangleBatch::new(
            None,
            vec![
                Vertex::new(32.0, 4.0, 0.2, 0.0, 0.0, Color::rgba(255, 255, 255, 200)),
                Vertex::new(60.0, 30.0, 0.2, 1.0, 0.0, Color::rgba(255, 255, 255, 200)),
                Vertex::new(20.0, 60.0, 0.2, 0.0, 1.0, Color::rgba(255, 255, 255, 200)),
            ],
        ))
        .expect("world triangles");
    renderer
        .push_clip_rect(Rect::new(0.0, 0.0, 64.0, 48.0))
        .expect("push clip");
    renderer
        .draw_ui_quad(
            &Quad::textured(texture, Rect::new(320.0, 0.0, 320.0, 240.0))
                .with_color(Color::rgba(255, 255, 255, 220))
                .with_filter(FilterMode::Nearest),
        )
        .expect("UI quad");
    renderer.pop_clip_rect().expect("pop clip");
    renderer
        .draw_screen_rect(
            Rect::new(0.0, 0.0, 64.0, 64.0),
            Color::rgba(0, 255, 255, 48),
        )
        .expect("screen tint");
    renderer.end_frame().expect("end frame")
}

#[test]
fn renderer_deterministic_identical_frames_for_same_draw_stream() {
    let mut renderer = init_headless(64, 64);
    let texture = renderer
        .create_texture_rgba(8, 8, &quadrant_texture_rgba())
        .expect("create texture");
    let frame_a = draw_deterministic_scene(&mut renderer, texture);
    let frame_b = draw_deterministic_scene(&mut renderer, texture);
    assert_eq!(
        frame_a.pixels(),
        frame_b.pixels(),
        "replaying the same draw stream on one renderer must be byte-identical"
    );

    let mut fresh = init_headless(64, 64);
    let fresh_texture = fresh
        .create_texture_rgba(8, 8, &quadrant_texture_rgba())
        .expect("create texture");
    let frame_c = draw_deterministic_scene(&mut fresh, fresh_texture);
    assert_eq!(
        frame_a.pixels(),
        frame_c.pixels(),
        "the same draw stream on a fresh renderer must be byte-identical"
    );
    assert_eq!(frame_a, frame_b);
    assert_eq!(frame_a, frame_c);
}

#[test]
fn renderer_texture_release_invalidates_handle_and_reuses_slot() {
    let mut renderer = init_headless(32, 32);
    let old_id = renderer
        .create_texture_rgba(2, 2, &[255, 0, 0, 255].repeat(4))
        .expect("create texture");
    assert_eq!(renderer.texture_count(), 1);
    assert_eq!(renderer.texture_size(old_id).expect("size"), (2, 2));

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer
        .draw_screen_quad(&Quad::textured(old_id, Rect::new(0.0, 0.0, 32.0, 32.0)))
        .expect("draw with live texture");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(8, 8), Some([255, 0, 0, 255]));

    renderer.release_texture(old_id).expect("release texture");
    assert_eq!(renderer.texture_count(), 0);
    assert!(matches!(
        renderer.release_texture(old_id),
        Err(RendererError::InvalidTexture(_))
    ));
    assert!(matches!(
        renderer.texture_size(old_id),
        Err(RendererError::InvalidTexture(_))
    ));

    // New texture reuses the slot with a new generation.
    let new_id = renderer
        .create_texture_rgba(2, 2, &[0, 255, 0, 255].repeat(4))
        .expect("create replacement texture");
    assert_ne!(old_id, new_id);
    assert_eq!(renderer.texture_count(), 1);
    assert_eq!(renderer.texture_size(new_id).expect("size"), (2, 2));

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    assert!(matches!(
        renderer.draw_screen_quad(&Quad::textured(old_id, Rect::new(0.0, 0.0, 32.0, 32.0))),
        Err(RendererError::InvalidTexture(_))
    ));
    renderer
        .draw_screen_quad(&Quad::textured(new_id, Rect::new(0.0, 0.0, 32.0, 32.0)))
        .expect("draw replacement");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(8, 8), Some([0, 255, 0, 255]));
}

#[test]
fn renderer_invalid_config_texture_draw_and_frame_errors() {
    // Invalid config is rejected before GPU initialization.
    for (width, height) in [
        (0, 64),
        (64, 0),
        (MAX_DIMENSION + 1, 64),
        (64, MAX_DIMENSION + 1),
    ] {
        let err = Renderer::new(&RenderConfig::headless(width, height)).expect_err("bad config");
        assert!(matches!(err, RendererError::InvalidConfig(_)), "{err}");
    }

    let mut renderer = init_headless(64, 64);

    // Invalid RGBA texture data.
    assert!(matches!(
        renderer.create_texture_rgba(0, 4, &[]),
        Err(RendererError::InvalidTexture(_))
    ));
    assert!(matches!(
        renderer.create_texture_rgba(4, 4, &[0u8; 10]),
        Err(RendererError::InvalidTexture(_))
    ));
    let err = renderer
        .create_texture_rgba(4, 4, &[0u8; 10])
        .expect_err("short RGBA");
    assert!(err.to_string().contains("expects 64 bytes"));
    assert!(matches!(
        renderer.create_texture_rgba(MAX_DIMENSION + 1, 1, &[]),
        Err(RendererError::InvalidTexture(_))
    ));

    // Invalid .b16 data.
    assert!(matches!(
        renderer.create_texture_b16_page(&[0u8; 16]),
        Err(RendererError::InvalidTexture(_))
    ));
    assert!(matches!(
        renderer.create_textures_b16(&[0u8; 7]),
        Err(RendererError::InvalidTexture(_))
    ));
    let malformed = b16::RawPage {
        width: 2,
        height: 2,
        pixels: vec![b16::Pixel16(0)],
    };
    assert!(matches!(
        renderer.upload_b16_page(&malformed),
        Err(RendererError::InvalidTexture(_))
    ));

    // Frame-state errors outside and inside a frame.
    assert!(matches!(
        renderer.clear(Color::BLACK),
        Err(RendererError::FrameState(_))
    ));
    assert!(matches!(
        renderer.draw_screen_rect(Rect::new(0.0, 0.0, 4.0, 4.0), Color::WHITE),
        Err(RendererError::FrameState(_))
    ));
    assert!(matches!(
        renderer.set_clip_rect(None),
        Err(RendererError::FrameState(_))
    ));
    assert!(matches!(
        renderer.end_frame(),
        Err(RendererError::FrameState(_))
    ));
    assert!(matches!(
        renderer.capture_frame(),
        Err(RendererError::NoFrameAvailable)
    ));

    renderer.begin_frame().expect("begin frame");
    assert!(matches!(
        renderer.begin_frame(),
        Err(RendererError::FrameState(_))
    ));
    assert!(matches!(
        renderer.resize(32, 32),
        Err(RendererError::FrameState(_))
    ));
    assert!(matches!(
        renderer.pop_clip_rect(),
        Err(RendererError::FrameState(_))
    ));

    // Invalid draw parameters.
    assert!(matches!(
        renderer.draw_world_quad(
            &Quad::solid(Rect::new(0.0, 0.0, 8.0, 8.0), Color::WHITE).with_z(f32::NAN)
        ),
        Err(RendererError::InvalidDraw(_))
    ));
    assert!(matches!(
        renderer
            .draw_world_quad(&Quad::solid(Rect::new(0.0, 0.0, 8.0, 8.0), Color::WHITE).with_z(1.5)),
        Err(RendererError::InvalidDraw(_))
    ));
    assert!(matches!(
        renderer.draw_screen_quad(
            &Quad::solid(Rect::new(0.0, 0.0, 8.0, 8.0), Color::WHITE).with_uv(UvRect::new(
                f32::NAN,
                0.0,
                1.0,
                1.0
            ))
        ),
        Err(RendererError::InvalidDraw(_))
    ));
    assert!(matches!(
        renderer.draw_screen_rect(Rect::new(0.0, 0.0, -8.0, 8.0), Color::WHITE),
        Err(RendererError::InvalidDraw(_))
    ));
    assert!(matches!(
        renderer.draw_world_triangles(&TriangleBatch::new(
            None,
            vec![Vertex::new(0.0, 0.0, 0.0, 0.0, 0.0, Color::WHITE); 2]
        )),
        Err(RendererError::InvalidDraw(_))
    ));
    assert!(matches!(
        renderer.set_clip_rect(Some(Rect::new(f32::NAN, 0.0, 8.0, 8.0))),
        Err(RendererError::InvalidDraw(_))
    ));
    assert!(matches!(
        renderer.push_clip_rect(Rect::new(0.0, 0.0, 8.0, -1.0)),
        Err(RendererError::InvalidDraw(_))
    ));
    // The renderer remains usable after rejected calls.
    renderer.clear(Color::rgb(1, 2, 3)).expect("clear");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!(frame.pixel(0, 0), Some([1, 2, 3, 255]));

    // Between frames, an invalid resize is an InvalidConfig error and leaves
    // the existing target intact.
    assert!(matches!(
        renderer.resize(0, 32),
        Err(RendererError::InvalidConfig(_))
    ));
    assert_eq!(renderer.output_size(), (64, 64));
    renderer
        .begin_frame()
        .expect("begin frame after bad resize");
    let frame = renderer.end_frame().expect("frame after bad resize");
    assert_eq!((frame.width(), frame.height()), (64, 64));
}

#[test]
fn renderer_png_capture_to_temp() {
    let mut renderer = init_headless(64, 48);
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::rgb(0, 0, 64)).expect("clear");
    renderer
        .draw_screen_rect(
            Rect::new(8.0, 8.0, 24.0, 16.0),
            Color::rgba(255, 128, 0, 200),
        )
        .expect("draw rect");
    let frame = renderer.end_frame().expect("end frame");

    let path = temp_png_path("capture");
    frame.save_png(&path).expect("save png");
    let bytes = fs::read(&path).expect("read saved png");
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
    );

    let decoder = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(&path).expect("open png"),
    ));
    let mut reader = decoder.read_info().expect("png header");
    let mut pixels = vec![0u8; reader.output_buffer_size().expect("png output size")];
    let info = reader.next_frame(&mut pixels).expect("png frame");
    assert_eq!((info.width, info.height), (64, 48));
    assert_eq!(&pixels[..info.buffer_size()], frame.pixels());

    // Saving to a directory path is an error, not a panic.
    let dir = path.parent().expect("temp parent").to_path_buf();
    assert!(matches!(
        frame.save_png(&dir),
        Err(RendererError::Io { .. })
    ));

    let _ = fs::remove_file(&path);
}

#[test]
#[ignore = "writes a sample PNG to the temp directory"]
fn renderer_sample_png_ignored() {
    // Run with: cargo test --test renderer renderer_sample_png_ignored -- --ignored --nocapture
    let page = quadrant_b16_page();
    let mut renderer = init_headless(320, 240);
    let texture = renderer
        .create_texture_b16_page(&page)
        .expect("create b16 sample texture");

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::rgb(16, 20, 28)).expect("clear");
    renderer
        .draw_world_quad(
            &Quad::textured(texture, Rect::new(16.0, 16.0, 128.0, 128.0))
                .with_z(0.5)
                .with_filter(FilterMode::Nearest),
        )
        .expect("world quad");
    renderer
        .draw_ui_rect(
            Rect::new(0.0, 420.0, 640.0, 60.0),
            Color::rgba(40, 80, 160, 200),
        )
        .expect("UI bar");
    renderer
        .draw_ui_rect(
            Rect::new(16.0, 436.0, 200.0, 28.0),
            Color::rgba(200, 60, 60, 220),
        )
        .expect("UI button");
    let frame = renderer.end_frame().expect("end frame");

    let path = temp_png_path("sample");
    frame.save_png(&path).expect("save sample png");
    println!("sample PNG: {}", path.display());
}
