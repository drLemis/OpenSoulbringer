//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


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

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn changed_pixels(before: &[u8], after: &[u8], width: usize) -> Vec<(usize, usize)> {
    before
        .chunks_exact(4)
        .zip(after.chunks_exact(4))
        .enumerate()
        .filter_map(|(index, (a, b))| (a != b).then_some((index % width, index / width)))
        .collect()
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_water_grid_heights_and_page_match_source() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);
    let presentation = session.presentation();
    let liquid = presentation
        .liquids
        .get("all")
        .expect("SetLiquid ALL 80 20 5");
    assert_eq!(
        (
            liquid.surface.as_str(),
            liquid.level,
            liquid.depth,
            liquid.anim
        ),
        ("ALL", 80, 20, 5)
    );
    assert_eq!(presentation.water_type, Some(0));
    assert_eq!(presentation.water_anim_speed, None);

    let world = session.map().expect("world");
    let grid = build_water_grid(world, presentation);
    assert_eq!(grid.width, 128);
    assert_eq!(grid.height, 128);
    assert_eq!(grid.base_marked_count(), 2448);
    let mut min_x = u32::MAX;
    let mut max_x = 0u32;
    let mut min_y = u32::MAX;
    let mut max_y = 0u32;
    for y in 0..grid.height {
        for x in 0..grid.width {
            if grid.is_base_marked(x, y) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    assert_eq!((min_x, max_x, min_y, max_y), (73, 93, 1, 125));
    assert!(grid.is_base_marked(78, 17));
    let phase_x78 = ((78u32 & 7) as f32 * 0.125) * 6.2825196;
    assert!((grid.phase[17 * 128 + 78] - phase_x78).abs() < 1e-5);

    // Water corner heights around the pier stay within level +/- depth.
    for (x, y) in [(77u32, 17u32), (78, 17), (78, 18), (79, 17)] {
        let c = y as usize * 128 + x as usize;
        for corner in [c, c + 1, c + 128, c + 129] {
            let wave = grid.flags[corner] & 8 != 0;
            let height = water_corner_height(80, 20, grid.phase[corner], 0.0, wave);
            assert!(
                (60.0..=100.0).contains(&height),
                "height {height} at corner {corner}"
            );
        }
    }

    // Slot 0x56 resolves through eriv bins.bin / global page and decodes.
    let cache = TextureCache::for_level(&root, world.level_dir(), false).expect("cache");
    let page_bytes = cache
        .page_bytes(&root, WATER_PAGE)
        .expect("eriv water page bytes");
    assert_eq!(page_bytes.len(), PAGE_BYTES);
    let page = cache
        .decode_page(&root, WATER_PAGE)
        .expect("decode eriv water page");
    assert_eq!((page.width, page.height), (256, 256));

    // Known save-1 pier/ferryman camera from the water research note.
    let camera = Camera::new([20102.0, 6512.0, 1340.0], [20102.0, 4464.0, 340.0]);
    let mesh = build_water_mesh(world, presentation, camera, (640, 480), 0, true);
    assert_eq!(mesh.stats.base_marked_cells, 2448);
    assert_eq!(mesh.batches.len(), 1, "stats: {:?}", mesh.stats);
    assert_eq!(mesh.batches[0].page, WATER_PAGE);
    assert_eq!(mesh.batches[0].filter, WATER_FILTER);
    assert!(
        mesh.stats.triangles_emitted > 500,
        "stats: {:?}",
        mesh.stats
    );
    for vertex in &mesh.batches[0].vertices {
        assert_eq!(vertex.color, Color::rgba(255, 255, 255, 128));
        assert!((0.0..=1.0).contains(&vertex.z));
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_pier_water_renders_world_geometry_with_depth_occlusion() {
    let root = game_root();
    let mut baseline_session =
        GameSession::new(SessionConfig::new(&root).without_scripts()).expect("baseline session");
    baseline_session
        .load_map("eriv")
        .expect("load eriv baseline");
    let mut water_session =
        GameSession::new(SessionConfig::new(&root).without_scripts()).expect("water session");
    water_session.load_map("eriv").expect("load eriv water");
    water_session
        .execute_action("SetLiquid", &["ALL", "80", "20", "5"])
        .expect("SetLiquid");
    water_session
        .execute_action("SetWaterType", &["0"])
        .expect("SetWaterType");

    let world = baseline_session.map().expect("world");
    let save_camera = Camera::new([20102.0, 6512.0, 1340.0], [20102.0, 4464.0, 340.0]);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view =
        TerrainView::prepare(&mut renderer, &root, world, None, CameraPreference::Default)
            .expect("prepare view");
    assert!(view.apply_camera(&mut renderer, world, save_camera, CameraSource::Save));

    let baseline = render_scene(&mut renderer, &mut view, &baseline_session);
    let water = render_scene(&mut renderer, &mut view, &water_session);
    assert_eq!(
        water,
        render_scene(&mut renderer, &mut view, &water_session),
        "eriv water frame must be deterministic"
    );
    let changed = changed_pixels(&baseline, &water, 640);
    assert!(
        changed.len() > 500,
        "eriv water should cover a visible world region, changed={}",
        changed.len()
    );
    assert!(
        changed.iter().any(|&(_, y)| y < 480 - 64),
        "eriv water must render around the pier above the old bottom band"
    );

    // The type-9 pier deck (surface height 240) is well above water 60..100;
    // pixels on the deck center must stay equal to the no-water baseline.
    let projection = Projection::for_output(save_camera.rotated(), 640, 480);
    let deck = projection
        .project(78.0 * 256.0 + 128.0, 17.0 * 256.0 + 128.0, 240.0)
        .expect("pier deck projects");
    let cx = deck.sx.round() as i32;
    let cy = deck.sy.round() as i32;
    let mut sampled = 0usize;
    let mut equal = 0usize;
    for oy in -2..=2 {
        for ox in -2..=2 {
            let x = cx + ox;
            let y = cy + oy;
            if !(0..640).contains(&x) || !(0..480).contains(&y) {
                continue;
            }
            let at = ((y as usize) * 640 + x as usize) * 4;
            sampled += 1;
            if baseline[at..at + 4] == water[at..at + 4] {
                equal += 1;
            }
        }
    }
    assert!(sampled > 0);
    assert_eq!(
        equal, sampled,
        "pier deck pixels must not be overwritten by water (depth occlusion)"
    );
    view.release(&mut renderer);
}
