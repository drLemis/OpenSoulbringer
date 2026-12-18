use crate::common::Fixture;
use opensoulbringer::data::nwobj;
use opensoulbringer::renderer::{Color, RenderConfig, Renderer};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::world::{
    WorldMap, WorldRenderResources, WorldTilePages, WorldView, draw_world_snapshot,
};

fn load_demo_world(fixture: &Fixture) -> WorldMap {
    let nwobj = nwobj::parse_file(&fixture.root.join("data").join("nwobj.dat")).expect("nwobj");
    WorldMap::load_identifier(&fixture.root, "demo", Some(&nwobj)).expect("world")
}

#[test]
fn world_view_fits_map_into_frame() {
    let fixture = Fixture::new();
    let world = load_demo_world(&fixture);
    let snapshot = world.snapshot();
    let view = WorldView::fit(&snapshot, 640.0, 480.0);
    assert!((view.scale - 96.0).abs() < 1e-6);
    assert!((view.origin_y - 0.0).abs() < 1e-6);
    assert!((view.origin_x - 80.0).abs() < 1e-6);
    let (x, y) = view.world_to_frame(256.0, 512.0);
    assert!((x - 176.0).abs() < 1e-6);
    assert!((y - 192.0).abs() < 1e-6);
}

#[test]
fn loads_synthetic_b16_pages_and_draws_color_and_textured_frames() {
    let fixture = Fixture::new();
    let world = load_demo_world(&fixture);
    let snapshot = world.snapshot();
    let pages = WorldTilePages::load_for_world(&world).expect("pages");
    assert_eq!(pages.page_count(), 2);
    assert_eq!(pages.sources.len(), 1);

    let config = RenderConfig::headless(64, 48);
    let mut renderer = Renderer::new(&config).expect("renderer");
    let mut resources = WorldRenderResources::upload(&mut renderer, &pages).expect("upload");
    assert_eq!(resources.page_count(), 2);

    renderer.begin_frame().expect("begin");
    renderer.clear(Color::rgb(5, 6, 7)).expect("clear");
    draw_world_snapshot(&mut renderer, &snapshot, Some(&resources)).expect("draw textured");
    let textured = renderer.end_frame().expect("end");
    assert_eq!((textured.width(), textured.height()), (64, 48));
    // Cell (2,0) uses tpage 1, whose synthetic page is solid blue.
    let view = WorldView::fit(&snapshot, 64.0, 48.0);
    let (cx, cy) = view.world_to_frame(2.5 * 256.0, 0.5 * 256.0);
    let pixel = textured
        .pixel(cx as u32, cy as u32)
        .expect("pixel inside frame");
    assert!(
        pixel[2] > pixel[0],
        "expected blue page sample, got {pixel:?}"
    );
    assert_eq!(pixel[3], 255);

    resources.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);

    // Without resources the deterministic color-coded style still renders.
    renderer.begin_frame().expect("begin 2");
    renderer.clear(Color::rgb(5, 6, 7)).expect("clear 2");
    draw_world_snapshot(&mut renderer, &snapshot, None).expect("draw solid");
    let solid = renderer.end_frame().expect("end 2");
    assert_eq!((solid.width(), solid.height()), (64, 48));
    assert_ne!(solid.pixels(), textured.pixels());
    let (cx, cy) = view.world_to_frame(0.5 * 256.0, 0.5 * 256.0);
    let pixel = solid.pixel(cx as u32, cy as u32).expect("pixel");
    assert!(pixel[0] > 0 || pixel[1] > 0 || pixel[2] > 0);
}

#[test]
fn hidden_cells_are_skipped_in_legacy_preview() {
    let fixture = Fixture::new();
    let (hidden_x, hidden_y) = (2usize, 0usize);
    let index = hidden_y * crate::common::DEMO_WIDTH + hidden_x;
    let mut map = crate::common::demo_map_bytes();
    map[index * 56 + 0x34..index * 56 + 0x38]
        .copy_from_slice(&opensoulbringer::world::HIDDEN_CELL_FLAG.to_le_bytes());
    fixture.overwrite("levels/demo/demo.map", &map);

    let world = load_demo_world(&fixture);
    let snapshot = world.snapshot();
    assert!(
        world
            .cell(hidden_x as u32, hidden_y as u32)
            .expect("hidden cell")
            .is_hidden()
    );
    let pages = WorldTilePages::load_for_world(&world).expect("pages");
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut resources = WorldRenderResources::upload(&mut renderer, &pages).expect("upload");
    renderer.begin_frame().expect("begin");
    renderer.clear(Color::rgb(5, 6, 7)).expect("clear");
    draw_world_snapshot(&mut renderer, &snapshot, Some(&resources)).expect("draw textured");
    let frame = renderer.end_frame().expect("end");
    resources.release(&mut renderer);

    let view = WorldView::fit(&snapshot, 640.0, 480.0);
    // The hidden cell (2, 0) used the solid-blue page 1, so its center keeps
    // the clear color instead of drawing a tile.
    let (cx, cy) = view.world_to_frame((hidden_x as f32 + 0.5) * 256.0, 0.5 * 256.0);
    let hidden_pixel = frame.pixel(cx as u32, cy as u32).expect("hidden pixel");
    assert_eq!(hidden_pixel[..3], [5, 6, 7]);
    // Non-hidden cell (1, 0) still draws page 0 (solid red).
    let (nx, ny) = view.world_to_frame(1.5 * 256.0, 0.5 * 256.0);
    let visible_pixel = frame.pixel(nx as u32, ny as u32).expect("visible pixel");
    assert!(visible_pixel[0] > visible_pixel[2]);
}

#[test]
fn example_renders_through_session_snapshot() {
    let fixture = Fixture::new();
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(1)).expect("session");
    session.load_map("demo").expect("load");
    let snapshot = session.snapshot().expect("snapshot");
    let config = RenderConfig::headless(320, 240);
    let mut renderer = Renderer::new(&config).expect("renderer");
    renderer.begin_frame().expect("begin");
    renderer.clear(Color::BLACK).expect("clear");
    draw_world_snapshot(&mut renderer, &snapshot, None).expect("draw");
    let frame = renderer.end_frame().expect("end");
    let path = fixture.root.join("render_world.png");
    frame.save_png(&path).expect("save png");
    assert!(path.is_file());
    assert!(std::fs::metadata(&path).expect("metadata").len() > 0);
}
