use std::path::{Path, PathBuf};

use crate::common::{
    Fixture, follow_view, render_scene, session_with_demo, terrain_fixture,
    write_synthetic_palette, write_synthetic_pages,
};
use opensoulbringer::app::terrain::{CameraPreference, CameraSource, TerrainView};
use opensoulbringer::render3d::camera::Projection;
use opensoulbringer::render3d::pages::{TextureCache, PAGE_BYTES};
use opensoulbringer::render3d::{
    build_water_grid, build_water_mesh, default_camera, liquid_record_phase,
    quantize_rgb565_buffer, resolve_liquid_rectangles, synthetic_all_rect, water_anim_rate,
    water_corner_height, water_frame_at, water_frame_uvs, water_time_at, water_vertex_color,
    Camera, WaterGrid, WATER_DRAW_STATE, WATER_FILTER, WATER_PAGE,
};
use opensoulbringer::renderer::{BlendState, Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, LiquidState, SessionConfig};
use opensoulbringer::world::AreaRect;

fn changed_pixels(before: &[u8], after: &[u8], width: usize) -> Vec<(usize, usize)> {
    before
        .chunks_exact(4)
        .zip(after.chunks_exact(4))
        .enumerate()
        .filter_map(|(index, (a, b))| (a != b).then_some((index % width, index / width)))
        .collect()
}

#[test]
fn synthetic_water_grid_marks_clamped_rect_with_bits() {
    // 10x10 fixture: low block x/y <= 4, everything else high.
    let mut grid = WaterGrid::new(10, 10);
    let mut heights = vec![1000i32; 100];
    for y in 0..=4 {
        for x in 0..=4 {
            heights[y * 10 + x] = 0;
        }
    }
    let rect = AreaRect {
        x1: 0,
        y1: 0,
        x2: 10 * 256 - 1,
        y2: 10 * 256 - 1,
    };
    grid.mark_rect(rect, &heights, 80, 20);
    assert_eq!(grid.base_marked_count(), 16);
    assert!(grid.is_base_marked(1, 1));
    assert!(grid.is_base_marked(4, 4));
    assert!(!grid.is_base_marked(0, 0));
    assert!(!grid.is_base_marked(5, 1));
    assert!(!grid.is_base_marked(1, 5));
    assert_eq!(grid.flags[0], 0);
    assert_eq!(grid.flags[99], 0);
    // Wave bit is set on marked cells; interior gets the interior bit.
    assert_ne!(grid.flags[1 * 10 + 1] & 8, 0);
    assert_ne!(grid.flags[3 * 10 + 3] & 2, 0);
    assert_ne!(grid.flags[3 * 10 + 3] & 4, 0);
    // Edge wave cells extend one cell right/down but do not cascade.
    assert_ne!(grid.flags[1 * 10 + 5] & 8, 0);
    assert_eq!(grid.flags[1 * 10 + 5] & 1, 0);
    assert_eq!(grid.flags[7 * 10 + 7], 0);
}

#[test]
fn wave_height_phase_and_animation_formulas_match_research() {
    // Spatial phase at x=1 and cosine height.
    let grid = WaterGrid::new(16, 4);
    let phase_x1 = 0.125 * 6.2825196;
    assert!((grid.phase[1] - phase_x1).abs() < 1e-6);
    assert!((grid.phase[9] - phase_x1).abs() < 1e-6);
    assert_eq!(grid.phase[8], 0.0);
    let height = water_corner_height(80, 20, grid.phase[1], 0.0, true);
    assert!((height - (80.0 + 20.0 * phase_x1.cos())).abs() < 1e-5);
    assert_eq!(water_corner_height(80, 20, grid.phase[1], 0.0, false), 80.0);
    // Cosine range around level.
    for x in 0..grid.width {
        let h = water_corner_height(80, 20, grid.phase[x as usize], 0.0, true);
        assert!((60.0..=100.0).contains(&h));
    }

    // Deterministic tick clock, frame atlas, and wrap.
    assert_eq!(water_anim_rate(None), 0.5);
    assert_eq!(water_anim_rate(Some(0)), 0.0);
    assert_eq!(water_frame_at(0, 0, None), 0);
    assert_eq!(water_frame_at(20, 0, None), 1);
    assert_eq!(water_frame_at(100, 0, None), 5);
    assert_eq!(water_frame_at(100, 0, Some(0)), 0);
    assert!((water_time_at(100, 0, None) - 5.0).abs() < 1e-5);
    assert_eq!(water_frame_uvs(0)[0], [0.0, 0.0]);
    assert_eq!(water_frame_uvs(0)[2], [0.25, 0.25]);
    assert_eq!(water_frame_uvs(15)[2], [1.0, 1.0]);
    let liquid = LiquidState {
        surface: "ALL".to_owned(),
        level: 80,
        depth: 20,
        anim: 5,
        started_tick: 0,
    };
    assert!((liquid_record_phase(&liquid, 100) - 0.5).abs() < 1e-5);
    let later = LiquidState {
        started_tick: 20,
        ..liquid
    };
    assert!((liquid_record_phase(&later, 100) - 0.4).abs() < 1e-5);
}

fn bins_with_slot(slot: u8, page: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; 129];
    for entry in bytes.iter_mut().skip(1) {
        *entry = 0xFF;
    }
    bytes[1 + slot as usize] = 0;
    bytes.extend_from_slice(page);
    bytes
}

#[test]
fn water_page_prefers_level_bins_override_then_global_tpage86() {
    let fixture = terrain_fixture();
    std::fs::create_dir_all(fixture.path("levels/demo")).expect("demo dir");
    fixture.write("data/tpage86.bin", &vec![1u8; PAGE_BYTES]);
    fixture.write(
        "levels/demo/bins.bin",
        &bins_with_slot(WATER_PAGE, &vec![2u8; PAGE_BYTES]),
    );
    let demo_dir = fixture.path("levels/demo");
    let thard_dir = fixture.path("levels/thard");
    let demo_cache = TextureCache::for_level(&fixture.root, &demo_dir, false).expect("demo cache");
    let overridden = demo_cache
        .page_bytes(&fixture.root, WATER_PAGE)
        .expect("override page bytes");
    assert_eq!(overridden, vec![2u8; PAGE_BYTES]);
    let decoded = demo_cache
        .decode_page(&fixture.root, WATER_PAGE)
        .expect("decode override page");
    assert_eq!(decoded.width, 256);
    assert_eq!(decoded.height, 256);
    assert_eq!(decoded.indices, vec![2u8; PAGE_BYTES]);

    let thard_cache =
        TextureCache::for_level(&fixture.root, &thard_dir, false).expect("thard cache");
    let global = thard_cache
        .page_bytes(&fixture.root, WATER_PAGE)
        .expect("global page bytes");
    assert_eq!(global, vec![1u8; PAGE_BYTES]);
}

#[test]
fn water_draw_state_is_bucket4_and_mesh_uses_page86_linear_atlas() {
    assert_eq!(WATER_DRAW_STATE.blend, BlendState::STRAIGHT_ALPHA);
    assert_eq!(
        opensoulbringer::renderer::CompareFunction::LessEqual,
        WATER_DRAW_STATE.depth_compare
    );
    assert!(!WATER_DRAW_STATE.depth_write);
    assert_eq!(WATER_PAGE, 86);
    assert_eq!(WATER_FILTER, opensoulbringer::renderer::FilterMode::Linear);
    assert_eq!(
        water_vertex_color(true, "all", Some(0)),
        Color::rgba(255, 255, 255, 128)
    );
    assert_eq!(
        water_vertex_color(false, "all", Some(0)),
        Color::rgba(42, 112, 196, 128)
    );
    assert_eq!(
        water_vertex_color(false, "newlava", Some(0)),
        Color::rgba(220, 84, 28, 128)
    );
    assert_eq!(
        water_vertex_color(false, "all", Some(2)),
        Color::rgba(220, 84, 28, 128)
    );

    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    session
        .execute_action("SetLiquid", &["ALL", "1200", "20", "5"])
        .expect("SetLiquid");
    let world = session.map().expect("world");
    let presentation = session.presentation();
    let camera = default_camera(world);
    let mesh = build_water_mesh(world, presentation, camera, (640, 480), 0, true);
    assert_eq!(mesh.stats.base_marked_cells, 4);
    assert!(mesh.stats.triangles_emitted > 0);
    assert_eq!(mesh.batches.len(), 1);
    let batch = &mesh.batches[0];
    assert_eq!(batch.page, 86);
    assert_eq!(batch.filter, WATER_FILTER);
    assert_eq!(batch.vertices.len() % 3, 0);
    assert!(!batch.vertices.is_empty());
    for vertex in &batch.vertices {
        assert_eq!(vertex.color, Color::rgba(255, 255, 255, 128));
        assert!(vertex.x.is_finite() && vertex.y.is_finite());
        assert!((0.0..=1.0).contains(&vertex.z));
        assert!((0.0..=0.25).contains(&vertex.u));
        assert!((0.0..=0.25).contains(&vertex.v));
    }

    // Frame/phase animation changes vertices deterministically with tick.
    let later = build_water_mesh(world, presentation, camera, (640, 480), 20, false);
    assert_eq!(
        later.batches[0].vertices[0].color,
        Color::rgba(42, 112, 196, 128)
    );
    assert_ne!(mesh.batches[0].vertices, later.batches[0].vertices);
    assert_eq!(
        later,
        build_water_mesh(world, presentation, camera, (640, 480), 20, false)
    );
    // Output size changes projection coordinates.
    let large = build_water_mesh(world, presentation, camera, (1024, 600), 0, true);
    assert!(large.batches[0].vertices[0].x >= 0.0);
    assert_ne!(
        mesh.batches[0].vertices[0].x,
        large.batches[0].vertices[0].x
    );
}

#[test]
fn setliquid_area_resolution_and_session_reset_semantics() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let all_rect = synthetic_all_rect(session.map().expect("world"));
    assert_eq!(
        all_rect,
        AreaRect {
            x1: 0,
            y1: 0,
            x2: 1279,
            y2: 1279
        }
    );
    {
        let world = session.map().expect("world");
        assert_eq!(
            resolve_liquid_rectangles(world, "OUTSIDE"),
            world.areas()[0].rectangles
        );
        assert_eq!(resolve_liquid_rectangles(world, "ALL"), vec![all_rect]);
        assert_eq!(resolve_liquid_rectangles(world, "unknown"), vec![all_rect]);
    }

    // Tick before SetLiquid records the per-record phase origin.
    session.tick();
    session
        .execute_action("SetLiquid", &["ALL", "1200", "20", "5"])
        .expect("SetLiquid");
    session
        .execute_action("SetWaterType", &["0"])
        .expect("SetWaterType");
    session
        .execute_action("SetWaterAnimSpeed", &["10"])
        .expect("SetWaterAnimSpeed");
    let world = session.map().expect("world");
    let presentation = session.presentation();
    let liquid = presentation.liquids.get("all").expect("ALL liquid");
    assert_eq!((liquid.level, liquid.depth, liquid.anim), (1200, 20, 5));
    assert_eq!(liquid.surface, "ALL");
    assert_eq!(liquid.started_tick, session.tick_count());
    assert_eq!(presentation.water_type, Some(0));
    assert_eq!(presentation.water_anim_speed, Some(10));
    let grid = build_water_grid(world, presentation);
    assert_eq!(grid.base_marked_count(), 4);
    assert!(grid.is_base_marked(1, 1));
    assert!(grid.is_base_marked(2, 2));

    // Exact `outside` area marks only cell (1,1) on the synthetic map.
    let mut outside_session = session_with_demo(&fixture.root);
    outside_session
        .execute_action("SetLiquid", &["outside", "1200", "20", "0"])
        .expect("SetLiquid outside");
    let world = outside_session.map().expect("world");
    let outside_grid = build_water_grid(world, outside_session.presentation());
    assert_eq!(outside_grid.base_marked_count(), 1);
    assert!(outside_grid.is_base_marked(1, 1));

    // Map reload resets water type, animation rate, liquids, and water time.
    session.load_map("thard").expect("load thard");
    let presentation = session.presentation();
    assert!(presentation.liquids.is_empty());
    assert_eq!(presentation.water_type, None);
    assert_eq!(presentation.water_anim_speed, None);
    assert_eq!(presentation.water_started_tick, session.tick_count());
}

#[test]
fn liquid_without_marked_cells_draws_no_bottom_band() {
    let fixture = terrain_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let baseline_session = session_with_demo(&fixture.root);
    let mut view = follow_view(&fixture, &mut renderer, &baseline_session);
    let baseline = render_scene(&mut renderer, &mut view, &baseline_session);

    // level=0 depth=0 leaves every synthetic demo tile unmarked: the old
    // placeholder overlay still drew a band for any liquid state.
    let mut liquid_session = session_with_demo(&fixture.root);
    liquid_session
        .execute_action("SetLiquid", &["ALL", "0", "0", "0"])
        .expect("SetLiquid");
    let frame = render_scene(&mut renderer, &mut view, &liquid_session);
    assert_eq!(
        baseline, frame,
        "unmarked liquid state must not draw a bottom screen band"
    );
    view.release(&mut renderer);
}

#[test]
fn liquid_with_marks_draws_world_geometry_not_bottom_band() {
    let fixture = terrain_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let baseline_session = session_with_demo(&fixture.root);
    let mut view = follow_view(&fixture, &mut renderer, &baseline_session);
    let baseline = render_scene(&mut renderer, &mut view, &baseline_session);

    let mut liquid_session = session_with_demo(&fixture.root);
    liquid_session
        .execute_action("SetLiquid", &["ALL", "1200", "20", "5"])
        .expect("SetLiquid");
    liquid_session
        .execute_action("SetWaterType", &["0"])
        .expect("SetWaterType");
    let frame = render_scene(&mut renderer, &mut view, &liquid_session);
    let changed = changed_pixels(&baseline, &frame, 640);
    assert!(
        !changed.is_empty(),
        "marked liquid must draw water triangles"
    );
    assert!(
        changed.iter().any(|&(_, y)| y < 480 - 40),
        "water must render in the projected world region, not only a bottom band"
    );
    assert_eq!(
        frame,
        render_scene(&mut renderer, &mut view, &liquid_session),
        "water rendering must be deterministic"
    );
    view.release(&mut renderer);
}

