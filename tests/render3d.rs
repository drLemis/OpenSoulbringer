//! Default synthetic tests for `render3d` (no original game data required).

#[path = "world_common.rs"]
mod common;

use std::collections::BTreeMap;
use std::f32::consts::PI;

use common::Fixture;
use opensoulbringer::render3d::Render3dError;
use opensoulbringer::render3d::camera::{
    Camera, Projection, ScreenMapping, cam_dat_cameras, camera_from_save, default_camera,
    save_camera_from_file, save_camera_from_slot,
};
use opensoulbringer::render3d::pages::{PAGE_BYTES, PALETTE_BYTES, Palette, TexturePage};
use opensoulbringer::render3d::terrain::{
    ShadeOptions, TerrainRenderOptions, build_terrain, normalized_uv, render_terrain, shade_color,
    shade_ramp, signed_faded_shade, terrain_triangles,
};
use opensoulbringer::renderer::Color;
use opensoulbringer::save::MainSave;
use opensoulbringer::world::WorldMap;

fn write_test_palette(fixture: &Fixture) {
    let mut palette = vec![0u8; PALETTE_BYTES];
    // Index 0 black, 1 white, 2 red, 3 green, 4 blue, 5 mid gray.
    let entries: [[u8; 3]; 6] = [
        [0, 0, 0],
        [63, 63, 63],
        [63, 0, 0],
        [0, 63, 0],
        [0, 0, 63],
        [31, 31, 31],
    ];
    for (index, rgb) in entries.iter().enumerate() {
        palette[index * 3..index * 3 + 3].copy_from_slice(rgb);
    }
    fixture.write("data/RPG.PAL", &palette);
}

fn write_test_page(fixture: &Fixture, page_id: u8, seed: u8) {
    let mut bytes = vec![0u8; PAGE_BYTES];
    for y in 0..256usize {
        for x in 0..256usize {
            let index = match ((x / 32) + (y / 32) + page_id as usize) % 5 {
                0 => 0,
                1 => 1,
                2 => 2,
                3 => 3,
                _ => 4,
            };
            bytes[y * 256 + x] = if seed == 0 { index } else { (index + seed) % 6 };
        }
    }
    fixture.write(&format!("data/tpage{page_id}.bin"), &bytes);
}

fn write_test_spt(fixture: &Fixture) {
    // Four `.spt` records matching the fixture's special cells: types 0, 1,
    // 9, and 7. `refs[4]` is the top-quad `.spg` index; use valid indices.
    let specs: [(u8, [i16; 4]); 4] = [
        (0, [50, 50, 50, 50]),
        (1, [25, 25, 25, 25]),
        (9, [-20, -20, -20, -20]),
        (7, [15, 15, 15, 15]),
    ];
    let mut out = Vec::with_capacity(4 * 40);
    for (shape_type, dy) in specs {
        let mut record = vec![0u8; 40];
        for (index, slot) in record[0..16].chunks_exact_mut(2).enumerate() {
            let reference = if index == 4 { 0u16 } else { (index % 2) as u16 };
            slot.copy_from_slice(&reference.to_le_bytes());
        }
        for (index, value) in dy.iter().enumerate() {
            record[0x10 + index * 2..0x10 + index * 2 + 2].copy_from_slice(&value.to_le_bytes());
        }
        record[0x22] = shape_type;
        record[0x24..0x26].copy_from_slice(&128u16.to_le_bytes());
        record[0x26..0x28].copy_from_slice(&128u16.to_le_bytes());
        out.extend_from_slice(&record);
    }
    fixture.write("levels/demo/demo.spt", &out);
}

fn fixture_with_pages() -> Fixture {
    let fixture = Fixture::new();
    write_test_palette(&fixture);
    for page in 0..8u8 {
        write_test_page(&fixture, page, 0);
    }
    write_test_spt(&fixture);
    fixture
}

fn load_demo(fixture: &Fixture) -> WorldMap {
    WorldMap::load_identifier(&fixture.root, "demo", None).expect("load demo fixture")
}

#[test]
fn projection_and_roll_are_pure_functions() {
    let camera = Camera::new([0.0, 0.0, 100.0], [0.0, -100.0, 100.0]);
    let projection = Projection::new(camera, ScreenMapping::reference());
    let target = projection.project(0.0, -100.0, 100.0).expect("target");
    assert!((target.sx - 267.0).abs() < 1e-3);
    assert!((target.sy - 270.0).abs() < 1e-3);
    assert!((target.w - 100.0).abs() < 1e-4);
    assert!((target.rhw - 0.01).abs() < 1e-6);

    let rolled = Camera::new([0.0, 0.0, 100.0], [0.0, -100.0, 100.0]).with_roll(PI / 2.0);
    let projection_rolled = Projection::new(rolled, ScreenMapping::reference());
    let p = projection_rolled
        .project(30.0, -100.0, 100.0)
        .expect("rolled point");
    // A point to the right in unrolled space rotates to vertical on screen.
    assert!((p.sx - 267.0).abs() < 0.1);
    assert!((p.sy - 270.0).abs() > 20.0);
}

#[test]
fn normalized_uv_uses_high_word_and_1_over_256() {
    let us = [0x0040_0000, 0x0080_0000, 0x00ff_0000, 0x0000_0000];
    let vs = [0x0000_0000, 0x0000_0000, 0x0040_0000, 0x00c0_0000];
    let uv = normalized_uv(us, vs);
    assert_eq!(uv[0], [0.25, 0.0]);
    assert_eq!(uv[1], [0.5, 0.0]);
    assert!((uv[2][0] - 255.0 / 256.0).abs() < 1e-6);
    assert_eq!(uv[2][1], 0.25);
    assert_eq!(uv[3][1], 0.75);
}

#[test]
fn default_camera_uses_center_height_and_offsets() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let (width, height) = world.dimensions();
    let cx = width as f32 * 128.0;
    let cy = height as f32 * 128.0;
    let center_height = world
        .height_at(cx as i32, cy as i32)
        .expect("center height") as f32;
    assert_eq!(camera.target, [cx, cy, center_height]);
    assert_eq!(camera.eye, [cx, cy + 2048.0, center_height + 2048.0]);
    assert_eq!(camera.roll, 0.0);
    assert_eq!(camera.zoom, 640.0);
}

#[test]
fn cam_dat_parser_and_camera_lookup() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let cameras = cam_dat_cameras(world.level_dir()).expect("cam.dat");
    assert_eq!(cameras.len(), 1);
    assert_eq!(cameras[0].0.name, "pos01");
    assert_eq!(cameras[0].0.x1, 1);
    assert_eq!(cameras[0].1.eye, [1.0, 2.0, 3.0]);
    assert_eq!(cameras[0].1.target, [4.0, 5.0, 6.0]);
    assert_eq!(cameras[0].1.zoom, 640.0);
}

#[test]
fn save_cam_section_round_trips_through_main_save() {
    let fixture = fixture_with_pages();
    let mut save = MainSave::empty();
    save.camera.triples[0] = [20102.0, 6512.0, 1340.0];
    save.camera.triples[1] = [20102.0, 6512.0, 1340.0];
    save.camera.triples[2] = [20102.0, 4464.0, 340.0];
    save.camera.triples[3] = [20102.0, 4464.0, 340.0];
    save.camera.tail[0..4].copy_from_slice(&0.0f32.to_le_bytes());
    save.camera.tail[28..32].copy_from_slice(&1u32.to_le_bytes());
    let path = fixture.path("data/save/save-1/s_main.sav");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("save dir");
    }
    save.write(&path).expect("write synthetic save");
    let camera = save_camera_from_file(&path).expect("camera from file");
    assert_eq!(camera.eye, [20102.0, 6512.0, 1340.0]);
    assert_eq!(camera.target, [20102.0, 4464.0, 340.0]);
    assert_eq!(camera.roll, 0.0);
    let from_slot = save_camera_from_slot(&fixture.root, -1).expect("camera from slot");
    assert_eq!(from_slot, camera);
    let from_section = camera_from_save(&save.camera);
    assert_eq!(from_section, camera);
}

#[test]
fn terrain_build_counts_diagonal_and_special_quads() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let options = TerrainRenderOptions::default();
    let mesh = build_terrain(&world, camera, (640, 480), &options);
    let stats = &mesh.stats;
    eprintln!("synthetic demo stats: {stats:?}");
    // The 5x5 fixture is fully inside the +/-16 tile bound around the center.
    assert_eq!(stats.cells_considered, 25);
    assert_eq!(stats.cells_skipped_border, 9);
    assert!(stats.normal_cells > 0);
    assert!(stats.special_top_quads >= 1);
    assert_eq!(terrain_triangles(&mesh), stats.triangles_emitted);
    assert!(stats.triangles_emitted > 0);
    // Each triangle in the batch has three vertices.
    for batch in &mesh.batches {
        assert_eq!(batch.vertices.len() % 3, 0);
        assert!(!batch.vertices.is_empty());
    }
}

#[test]
fn disabling_shade_sets_white_vertices() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let mut options = TerrainRenderOptions::default();
    options.shade = ShadeOptions::disabled();
    let mesh = build_terrain(&world, camera, (640, 480), &options);
    assert!(!mesh.batches.is_empty());
    for batch in &mesh.batches {
        for vertex in &batch.vertices {
            assert_eq!(vertex.color, Color::WHITE);
        }
    }
}

#[test]
fn shade_formula_and_options_are_stable() {
    assert_eq!(shade_ramp(-128), 0);
    assert_eq!(shade_ramp(0), 128);
    assert_eq!(shade_ramp(127), 255);
    assert_eq!(signed_faded_shade(8, 0.0, true), 8);
    assert_eq!(signed_faded_shade(8, 3584.0, true), -60);
    assert_eq!(signed_faded_shade(8, 4000.0, true), -128);
    assert_eq!(
        shade_color(0, ShadeOptions::retail()),
        Color::rgb(255, 255, 255)
    );
    assert_eq!(
        shade_color(-32, ShadeOptions::retail()),
        Color::rgb(192, 192, 192)
    );
}

#[test]
fn deterministic_frame_is_byte_identical_across_runs() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let options = TerrainRenderOptions::default();
    let (first, first_stats) =
        render_terrain(&fixture.root, &world, camera, &options).expect("first render");
    let (second, second_stats) =
        render_terrain(&fixture.root, &world, camera, &options).expect("second render");
    assert_eq!(first.width(), 640);
    assert_eq!(first.height(), 480);
    assert_eq!(first.pixels(), second.pixels());
    assert_eq!(first_stats, second_stats);
    assert!(first.pixels().iter().any(|&byte| byte != 0));
}

#[test]
fn page_decode_and_palette_errors_are_reported() {
    let fixture = fixture_with_pages();
    let palette = Palette::load(&fixture.root).expect("palette");
    let page = TexturePage::load(&fixture.root, 0, &palette, false).expect("page 0");
    assert_eq!((page.width, page.height), (256, 256));
    assert_eq!(page.rgba.len(), 256 * 256 * 4);
    // Top-down row 0 column 32 is palette index 1 (white in the fixture).
    assert_eq!(
        page.sample_rgba(32.5 / 256.0, 0.5 / 256.0),
        Some([255, 255, 255, 255])
    );
    let missing = TexturePage::load(&fixture.root, 200, &palette, false).expect_err("missing page");
    assert!(matches!(missing, Render3dError::Io { .. }));
    let err = Palette::parse(&[0u8; 3]).expect_err("short palette");
    assert!(err.contains("768"));
}

#[test]
fn invalid_camera_and_output_size_are_rejected() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let mut bad_camera = default_camera(&world);
    bad_camera.zoom = -1.0;
    let err = render_terrain(
        &fixture.root,
        &world,
        bad_camera,
        &TerrainRenderOptions::default(),
    )
    .expect_err("invalid camera");
    assert!(matches!(err, Render3dError::InvalidData { .. }));

    let mut options = TerrainRenderOptions::default();
    options.width = 0;
    let err = render_terrain(&fixture.root, &world, default_camera(&world), &options)
        .expect_err("zero width");
    assert!(matches!(err, Render3dError::InvalidData { .. }));

    // Missing page referenced by the demo map becomes an Io error at upload.
    let mut options = TerrainRenderOptions::default();
    let mut remap = BTreeMap::new();
    remap.insert(0u8, 200u8);
    options.page_remap = remap;
    let err = render_terrain(&fixture.root, &world, default_camera(&world), &options)
        .expect_err("missing remapped page");
    assert!(matches!(err, Render3dError::Io { .. }));
}
