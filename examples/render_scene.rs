//! Render a fixed synthetic scene to a headless PNG for renderer validation.
//!
//! Usage:
//!   cargo run --example render_scene -- <output.png> [--variant shifted]
//!
//! The default scene is mirrored by `tools/render_reference.py`. The `shifted`
//! variant moves two elements so `tools/frame_diff.py` has a diffing sample.

use std::path::PathBuf;

use opensoulbringer::data::b16;
use opensoulbringer::renderer::{Color, FilterMode, Quad, Rect, RenderConfig, Renderer, UvRect};

fn quadrant_b16_page() -> Vec<u8> {
    let mut bytes = vec![0u8; b16::RAW_FILE_BYTES];
    for y in 0..b16::HEIGHT {
        for x in 0..b16::WIDTH {
            let word: u16 = match (x < 128, y < 128) {
                (true, true) => 0xFC00,
                (false, true) => 0x83E0,
                (true, false) => 0x801F,
                (false, false) => 0x0000,
            };
            let offset = ((y as usize) * (b16::WIDTH as usize) + (x as usize)) * 2;
            bytes[offset..offset + 2].copy_from_slice(&word.to_le_bytes());
        }
    }
    bytes
}

fn render_scene(shifted: bool) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let page = quadrant_b16_page();
    let config = RenderConfig::headless(640, 480);
    let mut renderer = Renderer::new(&config)?;
    let texture = renderer.create_texture_b16_page(&page)?;

    renderer.begin_frame()?;
    renderer.clear(Color::rgb(18, 22, 30))?;

    // Depth-tested world layer.
    renderer.draw_world_quad(
        &Quad::solid(
            Rect::new(352.0, 64.0, 224.0, 224.0),
            Color::rgb(20, 120, 220),
        )
        .with_z(0.8),
    )?;
    renderer.draw_world_quad(
        &Quad::textured(texture, Rect::new(48.0, 48.0, 256.0, 256.0))
            .with_z(0.5)
            .with_filter(FilterMode::Nearest),
    )?;
    let near_y = if shifted { 190.0 } else { 160.0 };
    renderer.draw_world_quad(
        &Quad::solid(
            Rect::new(448.0, near_y, 120.0, 90.0),
            Color::rgb(240, 180, 40),
        )
        .with_z(0.2),
    )?;

    // Clipped flat layer.
    renderer.push_clip_rect(Rect::new(48.0, 320.0, 160.0, 80.0))?;
    renderer.draw_screen_rect(
        Rect::new(32.0, 300.0, 220.0, 140.0),
        Color::rgb(230, 70, 180),
    )?;
    renderer.pop_clip_rect()?;

    // 640x480 UI canvas.
    renderer.draw_ui_rect(
        Rect::new(0.0, 400.0, 640.0, 80.0),
        Color::rgba(40, 80, 160, 200),
    )?;
    let bar_x = if shifted { 40.0 } else { 20.0 };
    renderer.draw_ui_rect(
        Rect::new(bar_x, 418.0, 200.0, 44.0),
        Color::rgba(200, 60, 60, 220),
    )?;
    renderer.draw_ui_quad(
        &Quad::textured(texture, Rect::new(400.0, 398.0, 64.0, 64.0))
            .with_uv(UvRect::from_pixels(0.0, 0.0, 128.0, 128.0, 256, 256)),
    )?;

    let frame = renderer.end_frame()?;
    Ok(frame.into_pixels())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut output: Option<PathBuf> = None;
    let mut shifted = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--variant" if index + 1 < args.len() => {
                shifted = args[index + 1] == "shifted";
                index += 2;
            }
            value => {
                output = Some(PathBuf::from(value));
                index += 1;
            }
        }
    }
    let output = output.unwrap_or_else(|| PathBuf::from("scene.png"));

    let pixels = match render_scene(shifted) {
        Ok(pixels) => pixels,
        Err(error) => {
            eprintln!("error: {error}");
            std::process::exit(1);
        }
    };
    let frame = opensoulbringer::renderer::RgbaFrame::new(640, 480, pixels)
        .expect("rendered frame must be 640x480 RGBA");
    if let Err(error) = frame.save_png(&output) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
    println!("wrote {}", output.display());
}
