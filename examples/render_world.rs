//! Render a loaded world map to a headless PNG through the Phase 3 renderer.
//!
//! Usage:
//!   cargo run --example render_world -- <data-root> <map-id> <output.png> [--width N --height N]
//!
//! Phase 4.1 renderer scope: orthographic top-down cell grid with level
//! `b16s.b16` pages when present, deterministic color-coded fallback cells,
//! and simple markers for `.dat` objects, NWOBJ placements, areas, and the
//! player start. Sprites, HUD, fonts, lighting, and camera parity are later
//! phases.

use std::path::PathBuf;

use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::world::{WorldRenderResources, WorldTilePages, draw_world_snapshot};

fn main() {
    if let Err(message) = run() {
        eprintln!("error: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positionals: Vec<String> = Vec::new();
    let mut width: u32 = 640;
    let mut height: u32 = 480;
    let mut index = 0usize;
    while index < args.len() {
        match args[index].as_str() {
            "--width" if index + 1 < args.len() => {
                width = args[index + 1]
                    .parse()
                    .map_err(|_| format!("invalid --width '{}'", args[index + 1]))?;
                index += 2;
            }
            "--height" if index + 1 < args.len() => {
                height = args[index + 1]
                    .parse()
                    .map_err(|_| format!("invalid --height '{}'", args[index + 1]))?;
                index += 2;
            }
            value if value.starts_with("--") => {
                return Err(format!("unknown option '{value}'"));
            }
            value => {
                positionals.push(value.to_owned());
                index += 1;
            }
        }
    }
    if positionals.len() != 3 {
        return Err(
            "usage: render_world <data-root> <map-id> <output.png> [--width N --height N]"
                .to_owned(),
        );
    }
    let data_root = PathBuf::from(&positionals[0]);
    let map_id = &positionals[1];
    let output = PathBuf::from(&positionals[2]);

    let mut session = GameSession::new(SessionConfig::new(&data_root))
        .map_err(|err| format!("session startup failed: {err}"))?;
    session
        .load_map(map_id)
        .map_err(|err| format!("cannot load map '{map_id}': {err}"))?;
    let world = session.map().expect("map was just loaded");
    let snapshot = session
        .snapshot()
        .map_err(|err| format!("cannot snapshot map: {err}"))?;

    let pages = match WorldTilePages::load_for_world(world) {
        Ok(pages) => pages,
        Err(err) => {
            eprintln!("warning: cannot load level b16 pages, using color-coded tiles: {err}");
            WorldTilePages::empty(world.level_dir())
        }
    };

    let config = RenderConfig::headless(width, height);
    let mut renderer =
        Renderer::new(&config).map_err(|err| format!("renderer init failed: {err}"))?;
    let mut resources = if pages.page_count() > 0 {
        Some(
            WorldRenderResources::upload(&mut renderer, &pages)
                .map_err(|err| format!("texture upload failed: {err}"))?,
        )
    } else {
        None
    };

    renderer
        .begin_frame()
        .map_err(|err| format!("begin_frame failed: {err}"))?;
    renderer
        .clear(Color::rgb(12, 14, 20))
        .map_err(|err| format!("clear failed: {err}"))?;
    draw_world_snapshot(&mut renderer, &snapshot, resources.as_ref())
        .map_err(|err| format!("world draw failed: {err}"))?;
    let frame = renderer
        .end_frame()
        .map_err(|err| format!("end_frame failed: {err}"))?;
    let frame = RgbaFrame::new(frame.width(), frame.height(), frame.into_pixels())
        .map_err(|err| format!("frame validation failed: {err}"))?;
    frame
        .save_png(&output)
        .map_err(|err| format!("cannot write {}: {err}", output.display()))?;

    let texture_count = resources
        .as_ref()
        .map_or(0, WorldRenderResources::page_count);
    if let Some(resources) = resources.as_mut() {
        resources.release(&mut renderer);
    }

    println!(
        "wrote {} ({}x{}, map={} {}x{}, cells={}, textures={}, pages={})",
        output.display(),
        frame.width(),
        frame.height(),
        snapshot.map_id,
        snapshot.width,
        snapshot.height,
        snapshot.cell_count,
        texture_count,
        pages.page_count(),
    );
    Ok(())
}
