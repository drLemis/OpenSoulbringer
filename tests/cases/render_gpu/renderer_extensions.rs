//! Tests for the renderer extensions added for the D3d7 adapter:
//! per-draw blend/depth/alpha-test state, in-place texture update, and
//! skip-clear frame persistence.

use std::sync::{Arc, Barrier};
use std::thread;

use opensoulbringer::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, Quad, Rect, RenderConfig, Renderer,
    UvRect,
};

fn init(width: u32, height: u32) -> Renderer {
    Renderer::new(&RenderConfig::headless(width, height)).expect("headless renderer")
}

#[test]
fn renderer_per_draw_additive_and_disabled_blend() {
    let mut renderer = init(32, 32);
    renderer.begin_frame().unwrap();
    renderer.clear(Color::BLUE).unwrap();
    let additive = DrawState::new(
        BlendState::ADDITIVE,
        CompareFunction::Always,
        false,
        AlphaTest::DISABLED,
    );
    renderer
        .draw_screen_quad_with_state(
            &Quad::solid(Rect::new(0.0, 0.0, 16.0, 32.0), Color::RED),
            additive,
        )
        .unwrap();
    // Blending disabled replaces the destination instead of blending.
    let replace = DrawState::new(
        BlendState::NONE,
        CompareFunction::Always,
        false,
        AlphaTest::DISABLED,
    );
    renderer
        .draw_screen_quad_with_state(
            &Quad::solid(
                Rect::new(16.0, 0.0, 16.0, 32.0),
                Color::rgba(0, 255, 0, 128),
            ),
            replace,
        )
        .unwrap();
    let frame = renderer.end_frame().unwrap();
    assert_eq!(frame.pixel(8, 8), Some([255, 0, 255, 255]));
    assert_eq!(frame.pixel(24, 8), Some([0, 255, 0, 128]));
}

#[test]
fn renderer_per_draw_alpha_test_and_reference() {
    let mut renderer = init(32, 32);
    let texture = renderer
        .create_texture_rgba(1, 1, &[255, 0, 0, 100])
        .expect("texture");
    let quad = Quad::textured(texture, Rect::new(0.0, 0.0, 32.0, 32.0))
        .with_uv(UvRect::FULL)
        .with_filter(opensoulbringer::renderer::FilterMode::Nearest);
    let discard = DrawState::new(
        BlendState::STRAIGHT_ALPHA,
        CompareFunction::Always,
        false,
        AlphaTest::new(true, CompareFunction::Greater, 128),
    );
    renderer.begin_frame().unwrap();
    renderer.clear(Color::BLUE).unwrap();
    renderer
        .draw_screen_quad_with_state(&quad, discard)
        .unwrap();
    let frame = renderer.end_frame().unwrap();
    assert_eq!(frame.pixel(8, 8), Some([0, 0, 255, 255]));

    let pass = DrawState::new(
        BlendState::STRAIGHT_ALPHA,
        CompareFunction::Always,
        false,
        AlphaTest::new(true, CompareFunction::Greater, 50),
    );
    renderer.begin_frame().unwrap();
    renderer.clear(Color::BLUE).unwrap();
    renderer.draw_screen_quad_with_state(&quad, pass).unwrap();
    let frame = renderer.end_frame().unwrap();
    let pixel = frame.pixel(8, 8).unwrap();
    assert!(pixel[0] > 80 && pixel[2] > 100, "pixel {pixel:?}");
}

#[test]
fn renderer_update_texture_rgba_in_place() {
    let mut renderer = init(16, 16);
    let texture = renderer
        .create_texture_rgba(2, 2, &[255, 0, 0, 255].repeat(4))
        .unwrap();
    renderer
        .update_texture_rgba(texture, 2, 2, &[0, 255, 0, 255].repeat(4))
        .unwrap();
    assert_eq!(renderer.texture_count(), 1);
    renderer.begin_frame().unwrap();
    renderer.clear(Color::BLACK).unwrap();
    renderer
        .draw_screen_quad(&Quad::textured(texture, Rect::new(0.0, 0.0, 16.0, 16.0)))
        .unwrap();
    let frame = renderer.end_frame().unwrap();
    assert_eq!(frame.pixel(8, 8), Some([0, 255, 0, 255]));

    assert!(matches!(
        renderer.update_texture_rgba(texture, 4, 4, &[0u8; 64]),
        Err(opensoulbringer::renderer::RendererError::InvalidTexture(_))
    ));
    assert!(
        renderer
            .update_texture_rgba(texture, 2, 2, &[0u8; 3])
            .is_err()
    );
}

#[test]
fn renderer_skip_clear_preserves_previous_target() {
    let mut renderer = init(16, 16);
    renderer.begin_frame().unwrap();
    renderer.clear(Color::RED).unwrap();
    let first = renderer.end_frame().unwrap();
    assert_eq!(first.pixel(8, 8), Some([255, 0, 0, 255]));

    // skip_clear loads the previous target contents.
    renderer.begin_frame().unwrap();
    renderer.skip_clear().unwrap();
    let second = renderer.end_frame().unwrap();
    assert_eq!(second.pixel(8, 8), Some([255, 0, 0, 255]));

    // Default next frame clears to opaque black again.
    renderer.begin_frame().unwrap();
    let third = renderer.end_frame().unwrap();
    assert_eq!(third.pixel(8, 8), Some([0, 0, 0, 255]));

    // First frame with skip_clear initializes deterministically to black.
    let mut fresh = init(16, 16);
    fresh.begin_frame().unwrap();
    fresh.skip_clear().unwrap();
    let frame = fresh.end_frame().unwrap();
    assert_eq!(frame.pixel(8, 8), Some([0, 0, 0, 255]));
}

#[test]
fn renderers_can_be_created_and_dropped_concurrently() {
    // Regression coverage for the D3D12 debug-layer concurrency crash: several
    // renderers each own a separate device, and parallel tests create and drop
    // them at the same time. The process-global debug layer must stay disabled.
    let threads = 4;
    let barrier = Arc::new(Barrier::new(threads));
    let handles: Vec<_> = (0..threads)
        .map(|index| {
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                barrier.wait();
                let mut renderer = init(32, 32);
                renderer.begin_frame().unwrap();
                renderer.clear(Color::rgb(10, 20, 30)).unwrap();
                let color = Color::rgb((index * 40) as u8, 60, 90);
                renderer
                    .draw_screen_rect(Rect::new(0.0, 0.0, 16.0, 16.0), color)
                    .unwrap();
                let frame = renderer.end_frame().unwrap();
                assert_eq!(frame.pixel(8, 8), Some(color.to_rgba()));
                assert_eq!(frame.pixel(24, 24), Some([10, 20, 30, 255]));
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("renderer thread");
    }
}
