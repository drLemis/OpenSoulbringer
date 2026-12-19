//! Default synthetic tests for `render3d` (no original game data required).

use std::collections::BTreeMap;
use std::f32::consts::PI;

use crate::common::Fixture;
use opensoulbringer::render3d::Render3dError;
use opensoulbringer::render3d::camera::{
    Camera, Projection, ScreenMapping, cam_dat_cameras, camera_from_save, default_camera,
    save_camera_from_file, save_camera_from_slot,
};
use opensoulbringer::render3d::compose::{
    FullFrameOptions, SnowOptions, draw_snow_overlay, render_full_frame, snow_particles,
};
use opensoulbringer::render3d::hud::{
    CURSOR_DEST, CURSOR_SOURCE_PIXELS, HudState, SLOT_DOT_COLOR, SLOT_DOT_POSITIONS,
    standard_hud_tiles,
};
use opensoulbringer::render3d::objects::{
    ObModel, ObjectRenderOptions, build_objects, face_screen_area, ob_uv_to_normalized,
    transform_ob_vertex,
};
use opensoulbringer::render3d::pages::{
    LevelPageTable, PAGE_BYTES, PALETTE_BYTES, Palette, TextureCache, TexturePage,
    decode_b16_page_rgba, quantize_rgb565_buffer,
};
use opensoulbringer::render3d::skeleton::SkeletonRig;
use opensoulbringer::render3d::sprites::{
    CHARACTER_SPRITE_DRAW_STATE, CharacterAnimationPose, CharacterProfile, CharacterSkeleton,
    Ty7Part, compose_character_quads, compose_character_sprites,
    compose_character_sprites_animated, compute_local_corners, compute_part_view,
    parse_parameter_text, part_anchor_point, part_world_corners, project_part_quad,
    select_profile_frames, sort_sprite_quads, sprite_quad_for_part, view_selection_rotation,
};
use opensoulbringer::render3d::terrain::{
    ShadeOptions, TerrainRenderOptions, build_terrain, normalized_uv, render_terrain, shade_color,
    shade_ramp, signed_faded_shade, terrain_triangles,
};
use opensoulbringer::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, Quad, Rect, RenderConfig, Renderer,
    UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH,
};
use opensoulbringer::save::MainSave;
use opensoulbringer::world::WorldMap;
use opensoulbringer::world::objects::ObjectPlacement;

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
    assert!(stats.special_walls >= 1);
    // The demo map contains shapes 0, 1, 7, and 9; none may fall back.
    assert_eq!(stats.special_types_skipped, 0);
    assert_eq!(terrain_triangles(&mesh), stats.triangles_emitted);
    assert!(stats.triangles_emitted > 0);
    // Each triangle in the batch has three vertices.
    for batch in &mesh.batches {
        assert_eq!(batch.vertices.len() % 3, 0);
        assert!(!batch.vertices.is_empty());
    }
}

#[test]
fn hidden_cell_flag_skips_terrain_and_special_geometry() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let options = TerrainRenderOptions::default();
    let visible = build_terrain(&world, camera, (640, 480), &options);
    assert_eq!(visible.stats.cells_skipped_flag, 0);

    // Cell (2, 1) is a shape-7 special cell. Hide it via `cell_flags` bit
    // 0x08; its normal quad and every `.spt` polygon must disappear.
    let (hidden_x, hidden_y) = (2usize, 1usize);
    let index = hidden_y * crate::common::DEMO_WIDTH + hidden_x;
    let mut map = crate::common::demo_map_bytes();
    map[index * 56 + 0x34..index * 56 + 0x38]
        .copy_from_slice(&opensoulbringer::world::HIDDEN_CELL_FLAG.to_le_bytes());
    fixture.overwrite("levels/demo/demo.map", &map);

    let hidden_world = load_demo(&fixture);
    let cell = hidden_world
        .cell(hidden_x as u32, hidden_y as u32)
        .expect("hidden cell");
    assert!(cell.is_hidden());
    // Hidden cells still supply height and walkability data.
    assert_eq!(cell.height, 1200);
    assert!(hidden_world.walkable(hidden_x as u32, hidden_y as u32));
    assert!(
        hidden_world
            .height_at(
                hidden_x as i32 * 256 + 128,
                hidden_y as i32 * 256 + 128
            )
            .is_some()
    );

    let hidden = build_terrain(&hidden_world, camera, (640, 480), &options);
    let hidden_stats = &hidden.stats;
    assert_eq!(
        hidden_stats.cells_considered,
        visible.stats.cells_considered
    );
    assert_eq!(hidden_stats.cells_skipped_flag, 1);
    assert_eq!(hidden_stats.normal_cells, visible.stats.normal_cells - 1);
    assert_eq!(
        hidden_stats.special_top_quads,
        visible.stats.special_top_quads - 2
    );
    assert_eq!(hidden_stats.special_walls, visible.stats.special_walls - 5);
    assert!(hidden_stats.triangles_emitted < visible.stats.triangles_emitted);
    assert!(terrain_triangles(&hidden) < terrain_triangles(&visible));
}

#[test]
fn non_hidden_cell_flags_still_emit_geometry() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let options = TerrainRenderOptions::default();
    let baseline = build_terrain(&world, camera, (640, 480), &options);

    // Cell flags other than bit 0x08 (here the base value 4) do not hide a
    // cell.
    let (x, y) = (2usize, 1usize);
    let index = y * crate::common::DEMO_WIDTH + x;
    let mut map = crate::common::demo_map_bytes();
    map[index * 56 + 0x34..index * 56 + 0x38].copy_from_slice(&4i32.to_le_bytes());
    fixture.overwrite("levels/demo/demo.map", &map);

    let patched = load_demo(&fixture);
    let cell = patched.cell(x as u32, y as u32).expect("cell");
    assert!(!cell.is_hidden());
    let mesh = build_terrain(&patched, camera, (640, 480), &options);
    assert_eq!(mesh, baseline);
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

// ---------------------------------------------------------------------------
// Wave 2 synthetic tests: `.ob`, `.ty7`, HUD helpers, palette/level pages,
// full-frame rendering.
// ---------------------------------------------------------------------------

const CRATE_OB: &str = "\
SJLOBFILEV1.0\r\n\
\r\n\
VTXS 4\r\n\
OBJS 1\r\n\
POLY4 1\r\n\
POLY3 0\r\n\
FACE4 0\r\n\
\r\n\
VTXS\r\n\
\r\n\
-128,-128,0\r\n\
128,-128,0\r\n\
128,128,0\r\n\
-128,128,256\r\n\
\r\n\
OBJS\r\n\
\r\n\
4,1,0,0,0,0,0,0\r\n\
\r\n\
POLY4\r\n\
\r\n\
0,1,2,3\r\n\
0,64,64,0,0,0,64,64\r\n\
11\r\n\
0\r\n\
\r\n\
POLY3\r\n\
\r\n\
FACE4\r\n\
";

const TREE_OB: &str = "\
SJLOBFILEV1.0\r\n\
\r\n\
VTXS 3\r\n\
OBJS 1\r\n\
POLY4 0\r\n\
POLY3 1\r\n\
FACE4 0\r\n\
\r\n\
VTXS\r\n\
\r\n\
-64,0,0\r\n\
64,0,0\r\n\
0,0,256\r\n\
\r\n\
OBJS\r\n\
\r\n\
3,1,0,0,0,0,0,0\r\n\
\r\n\
POLY4\r\n\
\r\n\
POLY3\r\n\
\r\n\
0,1,2\r\n\
0,128,64,0,0,0\r\n\
31\r\n\
3\r\n\
\r\n\
FACE4\r\n\
";

const TY7_BODY: &str = "\
renders=0003\r\n\
flags=0000\r\n\
rotation=0.000000\r\n\
elevation=1.963495\r\n\
tpage=36\r\n\
u,v=10,20,10,4,40,4,40,20\r\n\
originalu,originalv=0,0,0,90,90,90,90,0\r\n\
ratio=3.000000\r\n\
rotation=3.141593\r\n\
elevation=1.963495\r\n\
tpage=37\r\n\
u,v=50,20,50,4,80,4,80,20\r\n\
originalu,originalv=0,0,0,90,90,90,90,0\r\n\
ratio=3.000000\r\n\
rotation=0.000000\r\n\
elevation=2.356194\r\n\
tpage=38\r\n\
u,v=10,60,10,42,45,42,45,60\r\n\
originalu,originalv=0,0,0,90,90,90,90,0\r\n\
ratio=3.000000\r\n\
";

#[test]
fn ob_parser_reads_vertices_faces_and_planar_uvs() {
    let path = std::path::Path::new("crate.ob");
    let model = ObModel::parse_text(path, CRATE_OB).expect("parse crate");
    assert_eq!(model.vertices.len(), 4);
    assert_eq!(model.vertices[3].z, 256.0);
    assert_eq!(model.objects.len(), 1);
    assert_eq!(model.objects[0].vertex_count, 4);
    assert_eq!(model.poly4.len(), 1);
    assert!(model.poly3.is_empty());
    assert_eq!(model.face_count(), 1);
    assert_eq!(model.triangle_count(), 2);
    let face = &model.poly4[0];
    assert_eq!(face.indices, vec![0, 1, 2, 3]);
    // Planar UVs (u0..u3, v0..v3) -> interleaved.
    assert_eq!(face.uvs[0], [0.0, 0.0]);
    assert_eq!(face.uvs[1], [64.0, 0.0]);
    assert_eq!(face.uvs[2], [64.0, 64.0]);
    assert_eq!(face.uvs[3], [0.0, 64.0]);
    assert_eq!(face.tpage, 11);
    assert_eq!(face.flags, 0);

    let tree = ObModel::parse_text(std::path::Path::new("tree.ob"), TREE_OB).expect("parse tree");
    assert_eq!(tree.poly3.len(), 1);
    assert_eq!(tree.poly3[0].uvs[1], [128.0, 0.0]);
    assert_eq!(tree.poly3[0].tpage, 31);
    let err = ObModel::parse_text(path, "NOT_OB").expect_err("bad header");
    assert!(err.contains("SJLOBFILEV1.0"));
    let err = ObModel::parse_text(path, &CRATE_OB.replace("OBJS 1", "OBJS 2"))
        .expect_err("bad objs count");
    assert!(err.contains("OBJS"));
}

#[test]
fn ob_uv_transform_and_culling_helpers() {
    assert_eq!(ob_uv_to_normalized([128.0, 64.0]), [0.5, 0.25]);
    let placement = ObjectPlacement {
        index: 0,
        line: 1,
        model_index: 0,
        model: "crate.ob".to_owned(),
        x: 1000,
        y: 2000,
        height: 300,
        rotation: std::f32::consts::FRAC_PI_2,
        scale_x: 2.0,
        scale_y: 0.5,
        scale_z: 1.0,
        df: 0,
        col: 0,
        cell_x: 1000 >> 8,
        cell_y: 2000 >> 8,
    };
    let vertex = opensoulbringer::render3d::ObVertex {
        x: 10.0,
        y: 20.0,
        z: 40.0,
    };
    // rx = 90deg: cos=0, sin=1 -> world = (1000 + y*SZ, 2000 - x*SX, 300 + z*SY).
    let world = transform_ob_vertex(vertex, &placement);
    assert!((world[0] - 1020.0).abs() < 1e-4);
    assert!((world[1] - 1980.0).abs() < 1e-4);
    assert!((world[2] - 320.0).abs() < 1e-4);
    assert!(face_screen_area([0.0, 0.0], [10.0, 0.0], [0.0, 10.0]) > 0.0);
    assert!(face_screen_area([0.0, 0.0], [0.0, 10.0], [10.0, 0.0]) < 0.0);
}

#[test]
fn objects_build_from_synthetic_dat_models() {
    let fixture = fixture_with_pages();
    fixture.write_text("levels/demo/crate.ob", CRATE_OB);
    fixture.write_text("levels/demo/tree.ob", TREE_OB);
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let mesh = build_objects(&world, camera, &ObjectRenderOptions::default()).expect("objects");
    assert_eq!(mesh.stats.models_loaded, 2);
    assert_eq!(mesh.stats.placements, 3);
    assert_eq!(mesh.stats.faces_considered, 3);
    // crate faces -> 2 triangles each; tree face -> 1 triangle: 2+1+2 = 5.
    assert_eq!(mesh.stats.triangles_emitted, 5);
    assert!(mesh.batches.iter().any(|batch| batch.page == 11));
    assert!(mesh.batches.iter().any(|batch| batch.page == 31));
    for batch in &mesh.batches {
        assert_eq!(batch.vertices.len() % 3, 0);
        for vertex in &batch.vertices {
            assert!(vertex.z >= 0.0 && vertex.z <= 1.0);
        }
    }
    // Missing model file is an Io error.
    fixture.write_text(
        "levels/demo/demo.dat",
        "SJLRESOURCEFILEV1.0\r\nMODELS=2\r\nMODEL=missing.ob\r\nMODEL=missing2.ob\r\n\
         O=0,X=300,Y=400,H=120,RX=0,SX=1,SY=1,SZ=1,DF=2,COL=0\r\n\
         O=1,X=320,Y=420,H=150,RX=1.570630,SX=0.5,SY=1,SZ=1,DF=2,COL=4\r\n\
         O=0,X=1000,Y=1000,H=300,RX=0,SX=1,SY=1,SZ=1,DF=0,COL=2\r\n",
    );
    let world = load_demo(&fixture);
    let err =
        build_objects(&world, camera, &ObjectRenderOptions::default()).expect_err("missing model");
    assert!(matches!(err, Render3dError::Io { .. }));
}

#[test]
fn ty7_parser_frame_selection_and_character_layout() {
    let part = Ty7Part::parse_text(std::path::Path::new("BODY.ty7"), TY7_BODY).expect("ty7");
    assert_eq!(part.declared_renders, 3);
    assert_eq!(part.records.len(), 3);
    assert_eq!(part.records[0].tpage, 36);
    let (index, record) = part.select_frame(0.0, 1.9635).expect("frame");
    assert_eq!(index, 0);
    assert_eq!(record.tpage, 36);
    let rect = record.uv_rect();
    assert!((rect.u0 - 10.0 / 256.0).abs() < 1e-6);
    assert!((rect.u1 - 40.0 / 256.0).abs() < 1e-6);
    assert!((rect.v0 - 4.0 / 256.0).abs() < 1e-6);
    // Rotation near 2*PI wraps to record 0, rotation near PI picks record 1.
    let (index, _) = part.select_frame(6.2, 1.9635).expect("wrap");
    assert_eq!(index, 0);
    let (index, _) = part.select_frame(3.1, 1.9635).expect("back");
    assert_eq!(index, 1);
    // Nearest elevation picks the third record.
    let (index, _) = part.select_frame(0.0, 2.4).expect("elevation");
    assert_eq!(index, 2);

    let params = parse_parameter_text("1.000000 head\n0.950000 0.570000 body\nbad line\n");
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].name, "head");
    assert_eq!(params[1].values, vec![0.95, 0.57]);

    let mut parts = BTreeMap::new();
    parts.insert("body".to_owned(), part.clone());
    parts.insert("head".to_owned(), part);
    let profile = CharacterProfile {
        dir: std::path::PathBuf::from("profile"),
        parts,
        proportions: params,
        scaling: Vec::new(),
        motion: None,
    };
    // Camera east of the actor looking west: facing 0 (east) faces the camera
    // and selects the front record, while PI (west) selects the back record.
    let camera = Camera::new([1000.0, 0.0, 240.0], [0.0, 0.0, 240.0]);
    let frames = select_profile_frames(&profile, 0.0, 1.9635);
    assert_eq!(frames.len(), 2);
    let quads =
        compose_character_sprites(&profile, 0.0, 1.9635, [0.0, 0.0, 0.0], camera, (640, 480));
    assert_eq!(quads.len(), 2);
    for quad in &quads {
        assert_eq!(quad.page_slot, 36);
        assert!(quad.screen.iter().flatten().all(|value| value.is_finite()));
        assert!(quad.z.iter().all(|value| (0.0..=1.0).contains(value)));
        assert_eq!(quad.uv[0], [10.0 / 256.0, 20.0 / 256.0]);
    }
    let single = sprite_quad_for_part(
        "body",
        profile.part("body").expect("body"),
        0.0,
        1.9635,
        [0.0, 0.0, 165.0],
        [0.0, 0.0, 300.0],
        1.0,
        0.5,
        camera,
        (640, 480),
    )
    .expect("single quad");
    assert_eq!(single.page_slot, 36);
    assert!(
        single
            .screen
            .iter()
            .flatten()
            .all(|value| value.is_finite())
    );
    assert!(
        compose_character_sprites(&profile, 0.0, 1.9635, [0.0, 0.0, 0.0], camera, (0, 0))
            .is_empty()
    );

    // Idle frame 0 matches the static rest composition; facing away selects
    // the back record. Clip-driven changes require mcap data and are covered
    // by the source motion tests.
    let idle = CharacterAnimationPose::idle(0.0, 1.9635);
    assert_eq!(
        compose_character_sprites_animated(&profile, &idle, [0.0, 0.0, 0.0], camera, (640, 480)),
        quads
    );
    let mut facing = idle.clone();
    facing.rotation = PI;
    let turned =
        compose_character_sprites_animated(&profile, &facing, [0.0, 0.0, 0.0], camera, (640, 480));
    assert!(turned.iter().all(|quad| quad.page_slot == 37));
}

fn four_view_head_profile() -> CharacterProfile {
    let mut text = String::from("renders=0004\r\nflags=0000\r\n");
    for (index, rotation) in [0.0f32, PI / 2.0, PI, 3.0 * PI / 2.0].into_iter().enumerate() {
        let tpage = 40 + index as u32;
        let u0 = 10.0 + index as f32 * 40.0;
        let u1 = u0 + 30.0;
        text.push_str(&format!(
            "rotation={rotation:.6}\r\nelevation=1.570796\r\ntpage={tpage}\r\n\
             u,v={u0},10,{u0},40,{u1},40,{u1},10\r\n\
             originalu,originalv=0,0,0,50,40,50,40,0\r\nratio=3.000000\r\n"
        ));
    }
    let head = Ty7Part::parse_text(std::path::Path::new("HEAD.ty7"), &text).expect("head ty7");
    CharacterProfile {
        dir: std::path::PathBuf::from("profile"),
        parts: BTreeMap::from([("head".to_owned(), head)]),
        proportions: Vec::new(),
        scaling: Vec::new(),
        motion: None,
    }
}

#[test]
fn ty7_rotation_selects_front_back_and_profile_views() {
    let profile = four_view_head_profile();
    let mut points = CharacterSkeleton::rest().points;
    // Capture-local (forward, up, right): vertical head bone on the actor axis.
    points[3] = [0.0, 200.0, 0.0];
    points[0] = [0.0, 260.0, 0.0];
    let skeleton = CharacterSkeleton::from_points(points);
    let position = [0.0, 0.0, 0.0];
    let camera = Camera::new([0.0, -1000.0, 230.0], [0.0, 0.0, 230.0]);
    let eye = camera.eye;
    let wrap = |angle: f32| angle.rem_euclid(std::f32::consts::TAU);
    let angle_close = |left: f32, right: f32| {
        let delta = wrap(left - right);
        delta.min(std::f32::consts::TAU - delta) < 1e-4
    };

    // Front view (facing the camera: south / -PI/2), screen-right profile
    // (east / 0), back view (north / PI/2), screen-left profile (west / PI).
    let cases = [
        (-PI / 2.0, 40u8, 0.0f32),
        (0.0, 41, PI / 2.0),
        (PI / 2.0, 42, PI),
        (PI, 43, 3.0 * PI / 2.0),
    ];
    for (facing, page_slot, expected_rotation) in cases {
        let selection = view_selection_rotation(facing, position, eye);
        assert!(
            angle_close(selection, expected_rotation),
            "facing {facing}: selection {selection} != {expected_rotation}"
        );
        let quads = compose_character_quads(
            &profile,
            &skeleton,
            position,
            facing,
            camera,
            (640, 480),
        );
        assert_eq!(quads.len(), 1);
        assert_eq!(quads[0].part, "head");
        assert_eq!(quads[0].page_slot, page_slot, "facing {facing}");
        assert_eq!(
            quads,
            compose_character_quads(
                &profile,
                &skeleton,
                position,
                facing,
                camera,
                (640, 480),
            ),
            "head orientation frame must be deterministic"
        );

        // The animated composition path (rest capture skeleton, no mcap)
        // selects the same rotation view.
        let pose = CharacterAnimationPose::idle(facing, 1.9635);
        let animated = compose_character_sprites_animated(
            &profile,
            &pose,
            position,
            camera,
            (640, 480),
        );
        assert_eq!(animated.len(), 1);
        assert_eq!(animated[0].page_slot, page_slot, "animated facing {facing}");
    }
    assert_eq!(view_selection_rotation(f32::NAN, position, eye), 0.0);
}

#[test]
fn skeleton_facing_rotates_capture_axes_and_head_bone() {
    // Capture-local coordinates are (forward, up, right).
    let point = [10.0f32, 100.0, 20.0];
    let base = [100.0f32, 200.0, 50.0];
    let near = |actual: [f32; 3], expected: [f32; 3]| {
        actual
            .iter()
            .zip(expected)
            .all(|(left, right)| (left - right).abs() < 1e-4)
    };
    // Facing east: forward +X, right -Y (south), capture up +Z.
    assert!(near(
        opensoulbringer::render3d::transform_capture_point(base, 0.0, point),
        [110.0, 180.0, 150.0]
    ));
    // Facing north: forward +Y, right +X (east).
    assert!(near(
        opensoulbringer::render3d::transform_capture_point(base, PI / 2.0, point),
        [120.0, 210.0, 150.0]
    ));
    // Facing west: forward -X, right +Y.
    assert!(near(
        opensoulbringer::render3d::transform_capture_point(base, PI, point),
        [90.0, 220.0, 150.0]
    ));
    // Facing south: forward -Y, right -X.
    assert!(near(
        opensoulbringer::render3d::transform_capture_point(base, -PI / 2.0, point),
        [80.0, 190.0, 150.0]
    ));

    let mut points = CharacterSkeleton::rest().points;
    // Head limb [0, 3, 2]: P3 = point 3 (neck), P2 = point 0 (head top).
    points[3] = [0.0, 0.0, 0.0];
    points[0] = [10.0, 100.0, 20.0];
    let skeleton = CharacterSkeleton::from_points(points);
    let rig = SkeletonRig::humanoid();
    let (p3, p2) = skeleton.part_bone_with_rig(&rig, "head").expect("head bone");
    assert_eq!(p3, [0.0, 0.0, 0.0]);
    assert_eq!(p2, [10.0, 100.0, 20.0]);
    let (world_p3, world_p2) = skeleton
        .world_part_bone_with_rig(&rig, "head", base, 0.0)
        .expect("world head bone");
    assert!(near(world_p3, base));
    assert!(near(world_p2, [110.0, 180.0, 150.0]));
    let (_, north_head_top) = skeleton
        .world_part_bone_with_rig(&rig, "head", base, PI / 2.0)
        .expect("north head bone");
    assert!(near(north_head_top, [120.0, 210.0, 150.0]));
}

#[test]
fn ty7_local_corners_match_exact_seam_adjusted_algorithm() {
    // Hammer/BODY.ty7 record 0, verified against Unicorn emulation of
    // 0x00552640: [-0.5366342, 0.41027305, 0.53651094, 0.41027305,
    // 0.53651094, -0.37883687, -0.5366342, -0.37883687].
    let text = "\
renders=0001\r\n\
flags=0000\r\n\
rotation=0.000000\r\n\
elevation=0.000000\r\n\
tpage=43\r\n\
u,v=51,113,51,78,77,78,77,113\r\n\
originalu,originalv=15,145,15,46,114,46,114,145\r\n\
ratio=3.124387\r\n";
    let part = Ty7Part::parse_text(std::path::Path::new("BODY.ty7"), text).expect("ty7");
    let record = &part.records[0];
    let expected = [
        [-0.5366342, 0.41027305],
        [0.53651094, 0.41027305],
        [0.53651094, -0.37883687],
        [-0.5366342, -0.37883687],
    ];
    for (actual, expected) in record.local_corners.iter().zip(expected) {
        assert!((actual[0] - expected[0]).abs() < 1e-5, "{actual:?}");
        assert!((actual[1] - expected[1]).abs() < 1e-5, "{actual:?}");
    }
    let (min_cx, max_cx, min_cy, max_cy) = record.local_corners.iter().fold(
        (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ),
        |(min_cx, max_cx, min_cy, max_cy), [cx, cy]| {
            (
                min_cx.min(*cx),
                max_cx.max(*cx),
                min_cy.min(*cy),
                max_cy.max(*cy),
            )
        },
    );
    assert!((max_cx - min_cx - 1.073145).abs() < 1e-4);
    assert!((max_cy - min_cy - 0.78911).abs() < 1e-4);

    // Doubling ratio doubles every local corner.
    let scaled = compute_local_corners(
        record.uv_corners,
        record.original_corners,
        record.ratio * 2.0,
    );
    for (original, doubled) in record.local_corners.iter().zip(scaled) {
        assert!((doubled[0] - original[0] * 2.0).abs() < 1e-4);
        assert!((doubled[1] - original[1] * 2.0).abs() < 1e-4);
    }

    // Translating both corners together leaves local corners unchanged.
    let shift = [37.0, -21.0];
    let mut uv = record.uv_corners;
    let mut original = record.original_corners;
    for corner in uv.iter_mut().chain(original.iter_mut()) {
        corner[0] += shift[0];
        corner[1] += shift[1];
    }
    let translated = compute_local_corners(uv, original, record.ratio);
    for (before, after) in record.local_corners.iter().zip(translated) {
        assert!((before[0] - after[0]).abs() < 1e-4);
        assert!((before[1] - after[1]).abs() < 1e-4);
    }

    // The original square itself maps to +/-0.495 * ratio.
    let origin = compute_local_corners(
        record.original_corners,
        record.original_corners,
        record.ratio,
    );
    let bound = 0.495 * record.ratio;
    // The seam adjustment shifts the original-corner test by ~1/256 texel.
    let tol = 2e-3;
    assert!((origin[0][0] + bound).abs() < tol && (origin[0][1] - bound).abs() < tol);
    assert!((origin[1][0] - bound).abs() < tol && (origin[1][1] - bound).abs() < tol);
    assert!((origin[2][0] - bound).abs() < tol && (origin[2][1] + bound).abs() < tol);
    assert!((origin[3][0] + bound).abs() < tol && (origin[3][1] + bound).abs() < tol);

    // Non-square corner dimensions use min(side) as the uniform basis length
    // (the source normalizes both axes to min_dim / ratio).
    let non_square = compute_local_corners(
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        [[0.0, 0.0], [100.0, 0.0], [100.0, 20.0], [0.0, 20.0]],
        2.0,
    );
    for corner in non_square {
        assert!(corner[0].abs() <= 5.001 && corner[1].abs() <= 5.001);
    }
}

#[test]
fn profile_scaling_and_proportions_do_not_change_sprite_corners() {
    let part = Ty7Part::parse_text(std::path::Path::new("BODY.ty7"), TY7_BODY).expect("ty7");
    let mut parts = BTreeMap::new();
    parts.insert("body".to_owned(), part);
    let scaling = parse_parameter_text("1.140000 0.400000 head\n0.950000 0.570000 body\n");
    let proportions = parse_parameter_text(
        "1.000000 upperbody\n0.800000 leftarm\n0.800000 rightarm\n0.260000 shoulderwidthoffset\n",
    );
    let profile_a = CharacterProfile {
        dir: std::path::PathBuf::from("a"),
        parts: parts.clone(),
        proportions: proportions.clone(),
        scaling,
        motion: None,
    };
    assert_eq!(profile_a.part_scaling("head"), (1.14, 0.40));
    assert_eq!(profile_a.part_scaling("body"), (0.95, 0.57));
    assert_eq!(profile_a.part_scaling("missing"), (1.0, 0.5));
    assert_eq!(
        profile_a.parameter(&profile_a.proportions, "shoulderwidthoffset"),
        Some(0.26)
    );
    let profile_b = CharacterProfile {
        dir: std::path::PathBuf::from("b"),
        parts,
        proportions: parse_parameter_text("9.000000 upperbody\n0.100000 shoulderwidthoffset\n"),
        ..profile_a.clone()
    };
    let skeleton = CharacterSkeleton::rest();
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let quads_a = compose_character_quads(
        &profile_a,
        &skeleton,
        [0.0, 0.0, 0.0],
        0.0,
        camera,
        (640, 480),
    );
    let quads_b = compose_character_quads(
        &profile_b,
        &skeleton,
        [0.0, 0.0, 0.0],
        0.0,
        camera,
        (640, 480),
    );
    assert_eq!(quads_a.len(), 1);
    assert_eq!(quads_a[0].corners, quads_b[0].corners);
}

#[test]
fn idle_uses_source_standing_capture_not_forward_leaning_start() {
    use opensoulbringer::animation::AnimationClipKind;
    use opensoulbringer::render3d::skeleton::SOURCE_IDLE_CAPTURE;

    assert_eq!(SOURCE_IDLE_CAPTURE, "MS2Ka1.cc0");
    // The synthetic neutral standing capture is upright and differs from the
    // synthetic startl walk-start capture in both height and lean.
    let fixture = Fixture::new();
    fixture.write_synthetic_standing_capture();
    let profile = write_source_humanoid_profile(&fixture);
    assert!(profile.motion.is_some());
    let idle = CharacterAnimationPose::idle(0.0, 1.9635);
    assert_eq!(idle.clip_kind, AnimationClipKind::Idle);
    let skeleton = profile.sample_skeleton(&idle);
    assert!((skeleton.points[0][1] - 280.0).abs() < 1e-3, "{:?}", skeleton.points[0]);
    assert!((skeleton.points[3][1] - 240.0).abs() < 1e-3, "{:?}", skeleton.points[3]);
    assert!(skeleton.points[0][0].abs() < 1e-4);
    assert!(skeleton.points[3][0].abs() < 1e-4);

    // Unknown captures fall back to the same upright idle stance.
    let mut unknown = idle.clone();
    unknown.clip_kind = AnimationClipKind::Capture;
    unknown.frame_count = 4;
    unknown.pose = Some("unknown_capture".to_owned());
    assert_eq!(profile.sample_skeleton(&unknown), skeleton);

    // Without SPECIAL captures, synthetic profiles keep the documented
    // startl fallback so existing mcap fixtures remain valid.
    let fallback_fixture = Fixture::new();
    let fallback_profile = write_source_humanoid_profile(&fallback_fixture);
    let fallback = fallback_profile.sample_skeleton(&idle);
    assert!((fallback.points[0][1] - 300.0).abs() < 1e-3, "{:?}", fallback.points[0]);
    assert_ne!(fallback, skeleton);
}

#[test]
fn upright_idle_skeleton_projects_upright_body_and_head_quads() {
    let fixture = Fixture::new();
    let profile = write_source_humanoid_profile(&fixture);
    let skeleton = CharacterSkeleton::rest();
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let quads = compose_character_quads(
        &profile,
        &skeleton,
        [0.0, 0.0, 0.0],
        PI,
        camera,
        (640, 480),
    );
    let tilt_deg = |part: &str| {
        let quad = quads.iter().find(|quad| quad.part == part).expect(part);
        let top = [
            (quad.screen[0][0] + quad.screen[1][0]) * 0.5,
            (quad.screen[0][1] + quad.screen[1][1]) * 0.5,
        ];
        let bottom = [
            (quad.screen[2][0] + quad.screen[3][0]) * 0.5,
            (quad.screen[2][1] + quad.screen[3][1]) * 0.5,
        ];
        (top[0] - bottom[0]).atan2(bottom[1] - top[1]).to_degrees().abs()
    };
    assert!(tilt_deg("body") < 1.0, "body tilt {}", tilt_deg("body"));
    assert!(tilt_deg("head") < 2.0, "head tilt {}", tilt_deg("head"));

    // A forward-leaning skeleton tilts the same quad geometry strongly; this
    // guards against accidentally hiding the orientation math.
    let mut leaned_points = skeleton.points;
    leaned_points[3][0] = 14.0;
    leaned_points[0][0] = 22.0;
    let leaned = CharacterSkeleton::from_points(leaned_points);
    let leaned_quads = compose_character_quads(
        &profile,
        &leaned,
        [0.0, 0.0, 0.0],
        PI,
        camera,
        (640, 480),
    );
    let leaned_quad = leaned_quads.iter().find(|quad| quad.part == "body").expect("body");
    let top_x = (leaned_quad.screen[0][0] + leaned_quad.screen[1][0]) * 0.5;
    let bottom_x = (leaned_quad.screen[2][0] + leaned_quad.screen[3][0]) * 0.5;
    let top_y = (leaned_quad.screen[0][1] + leaned_quad.screen[1][1]) * 0.5;
    let bottom_y = (leaned_quad.screen[2][1] + leaned_quad.screen[3][1]) * 0.5;
    let leaned_tilt = (top_x - bottom_x).atan2(bottom_y - top_y).to_degrees().abs();
    assert!(leaned_tilt > 5.0, "leaned body tilt {leaned_tilt}");
}

#[test]
fn skeleton_anchor_elevation_lateral_and_tilted_quad_geometry() {
    assert_eq!(
        part_anchor_point([0.0, 0.0, 160.0], [0.0, 0.0, 300.0], 0.25),
        [0.0, 0.0, 195.0]
    );

    // Vertical bone with a level camera: dot(D, V) = 0 so elevation is 90 deg.
    let vertical = compute_part_view(
        [0.0, 0.0, 165.0],
        [0.0, 0.0, 300.0],
        1.0,
        0.5,
        [0.0, 1000.0, 232.5],
    )
    .expect("vertical view");
    assert!((vertical.bone_length - 135.0).abs() < 1e-4);
    assert!((vertical.elevation - std::f32::consts::FRAC_PI_2).abs() < 0.01);
    assert!((vertical.up[2] - 1.0).abs() < 1e-4);
    assert!(vertical.lateral[0].abs() > 0.99);
    assert!(vertical.lateral[2].abs() < 1e-4);

    // Scaling changes |D| but not the anchor point; anchor moves P along bone.
    let scaled = compute_part_view(
        [0.0, 0.0, 165.0],
        [0.0, 0.0, 300.0],
        1.14,
        0.40,
        [0.0, 1000.0, 232.5],
    )
    .expect("scaled view");
    assert!((scaled.bone_length - 135.0 * 1.14).abs() < 1e-3);
    assert!((scaled.anchor[2] - (165.0 + 135.0 * 0.40)).abs() < 1e-4);

    // Tilting the bone toward the camera raises elevation; away lowers it.
    let level_camera_height = 232.5;
    let forward = compute_part_view(
        [0.0, 0.0, 165.0],
        [0.0, 100.0, 300.0],
        1.0,
        0.5,
        [0.0, 1000.0, level_camera_height],
    )
    .expect("forward bone");
    let backward = compute_part_view(
        [0.0, 0.0, 165.0],
        [0.0, -100.0, 300.0],
        1.0,
        0.5,
        [0.0, 1000.0, level_camera_height],
    )
    .expect("backward bone");
    assert!(forward.elevation > vertical.elevation + 0.05);
    assert!(backward.elevation < vertical.elevation - 0.05);

    // Tilted limb local corners form a rotated world quad, not an axis-
    // aligned rectangle.
    let tilted = compute_part_view(
        [0.0, 0.0, 150.0],
        [100.0, 80.0, 150.0],
        1.0,
        0.5,
        [300.0, -500.0, 420.0],
    )
    .expect("tilted limb");
    let part = Ty7Part::parse_text(std::path::Path::new("BODY.ty7"), TY7_BODY).expect("ty7");
    let corners = part_world_corners(&part.records[0], &tilted);
    let edge_lateral = [
        corners[1][0] - corners[0][0],
        corners[1][1] - corners[0][1],
        corners[1][2] - corners[0][2],
    ];
    let edge_up = [
        corners[3][0] - corners[0][0],
        corners[3][1] - corners[0][1],
        corners[3][2] - corners[0][2],
    ];
    // Both quad axes have nonzero world components; at least one edge mixes
    // lateral and vertical/depth components so the quad is not axis-aligned.
    assert!(edge_lateral.iter().any(|value| value.abs() > 0.1));
    assert!(edge_up.iter().any(|value| value.abs() > 0.1));
    assert!(
        edge_lateral[0].abs() > 0.1 && edge_lateral[1].abs() > 0.1
            || edge_up[0].abs() > 0.1 && edge_up[1].abs() > 0.1
    );
    let quads = compose_character_quads(
        &CharacterProfile {
            dir: std::path::PathBuf::from("profile"),
            parts: BTreeMap::from([("body".to_owned(), part)]),
            proportions: Vec::new(),
            scaling: Vec::new(),
            motion: None,
        },
        &CharacterSkeleton::rest(),
        [0.0, 0.0, 0.0],
        PI * 0.25,
        Camera::new([300.0, -500.0, 420.0], [0.0, 0.0, 220.0]),
        (640, 480),
    );
    assert_eq!(quads.len(), 1);
}

#[test]
fn character_quads_halve_when_camera_distance_doubles_and_near_clip_rejects_part() {
    let part = Ty7Part::parse_text(std::path::Path::new("BODY.ty7"), TY7_BODY).expect("ty7");
    let profile = CharacterProfile {
        dir: std::path::PathBuf::from("profile"),
        parts: BTreeMap::from([("body".to_owned(), part)]),
        proportions: Vec::new(),
        scaling: Vec::new(),
        motion: None,
    };
    let skeleton = CharacterSkeleton::rest();
    let near_camera = Camera::new([0.0, 1000.0, 230.0], [0.0, 0.0, 230.0]);
    let far_camera = Camera::new([0.0, 2000.0, 230.0], [0.0, 0.0, 230.0]);
    let near = compose_character_quads(
        &profile,
        &skeleton,
        [0.0, 0.0, 0.0],
        0.0,
        near_camera,
        (640, 480),
    );
    let far = compose_character_quads(
        &profile,
        &skeleton,
        [0.0, 0.0, 0.0],
        0.0,
        far_camera,
        (640, 480),
    );
    assert_eq!(near.len(), 1);
    assert_eq!(far.len(), 1);
    let near_bounds = near[0].screen_bounds();
    let far_bounds = far[0].screen_bounds();
    assert!(
        ((near_bounds.height / far_bounds.height) - 2.0).abs() < 0.05,
        "near height {}, far height {}",
        near_bounds.height,
        far_bounds.height
    );
    assert!(
        ((near_bounds.width / far_bounds.width) - 2.0).abs() < 0.05,
        "near width {}, far width {}",
        near_bounds.width,
        far_bounds.width
    );
    assert!(far[0].depth > near[0].depth * 1.9);

    // A part with any corner behind w < 10 returns no quad.
    let clipping_camera = Camera::new([0.0, 10.0, 0.0], [0.0, 0.0, 0.0]);
    let projection = Projection::new(clipping_camera, ScreenMapping::reference());
    let corners = [
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, -1.0, 10.0],
        [0.0, 1.0, 10.0],
    ];
    assert!(projection.project(0.0, 1.0, 0.0).is_none());
    assert!(projection.project(0.0, -1.0, 0.0).is_some());
    assert!(
        project_part_quad("body", 0, [[0.0; 2]; 4], corners, &projection).is_none(),
        "one corner w < NEAR_W must reject the whole part"
    );
    let visible_corners = [
        [0.0, -2.0, 0.0],
        [0.0, -2.0, 10.0],
        [10.0, -2.0, 10.0],
        [10.0, -2.0, 0.0],
    ];
    assert!(project_part_quad("body", 0, [[0.0; 2]; 4], visible_corners, &projection).is_some());
}

fn write_source_humanoid_profile(fixture: &Fixture) -> CharacterProfile {
    fixture.write_synthetic_mcap();
    for part in [
        "HEAD", "BODY", "ULEG", "LLEG", "FOOT", "RULEG", "RLLEG", "RFOOT", "UARM", "LARM",
        "RUARM", "RLARM",
    ] {
        fixture.write_text(
            &format!("levels/demo/DP1/Brigand1/{part}.ty7"),
            "renders=1\r\nflags=0000\r\nrotation=0.000000\r\nelevation=1.963495\r\ntpage=36\r\nu,v=10,10,60,10,60,70,10,70\r\noriginalu,originalv=0,0,50,0,50,60,0,60\r\nratio=3.000000\r\n",
        );
    }
    CharacterProfile::load(&fixture.path("levels/demo/DP1/Brigand1"))
        .expect("load synthetic source-motion profile")
}

#[test]
fn animation_pose_skeleton_walk_attack_and_capture_are_deterministic() {
    use opensoulbringer::animation::AnimationClipKind;

    let fixture = Fixture::new();
    let profile = write_source_humanoid_profile(&fixture);
    assert!(profile.motion.is_some(), "synthetic mcap must be discovered");
    let rig = profile.rig();
    assert_eq!(rig.limbs.len(), 14);

    let base = CharacterAnimationPose::idle(0.0, 1.9635);
    let mut walk_a = base.clone();
    walk_a.clip_kind = AnimationClipKind::Walk;
    walk_a.frame_count = 6;
    walk_a.frame_index = 0;
    let mut walk_b = walk_a.clone();
    walk_b.frame_index = 3;
    let skeleton_a = profile.sample_skeleton(&walk_a);
    let skeleton_b = profile.sample_skeleton(&walk_b);
    assert_eq!(skeleton_a, profile.sample_skeleton(&walk_a));
    assert_ne!(skeleton_a, skeleton_b, "walk frames sample different capture frames");
    assert_ne!(skeleton_a, CharacterSkeleton::rest());
    let (p3, p2) = skeleton_a
        .part_bone_with_rig(&rig, "uleg")
        .expect("uleg bone");
    assert!(p3 != p2);

    let mut attack = base.clone();
    attack.clip_kind = AnimationClipKind::Attack;
    attack.frame_count = 4;
    attack.frame_index = 0;
    let attack_start = profile.sample_skeleton(&attack);
    attack.frame_index = 2;
    let attack_mid = profile.sample_skeleton(&attack);
    assert_ne!(attack_mid, attack_start, "attack midpoint changes capture pose");
    attack.frame_index = 3;
    let attack_end = profile.sample_skeleton(&attack);
    assert_ne!(attack_end, attack_start);

    let mut capture = base.clone();
    capture.clip_kind = AnimationClipKind::Capture;
    capture.frame_count = 4;
    capture.pose = Some("cM_RING_BELL2".to_owned());
    let skeleton_ring = profile.sample_skeleton(&capture);
    let mut unknown_a = capture.clone();
    unknown_a.pose = Some("unknown_pose_a".to_owned());
    let mut unknown_b = unknown_a.clone();
    unknown_b.pose = Some("unknown_pose_b".to_owned());
    let skeleton_unknown_a = profile.sample_skeleton(&unknown_a);
    let skeleton_unknown_b = profile.sample_skeleton(&unknown_b);
    assert_ne!(skeleton_ring, skeleton_unknown_a);
    assert_eq!(skeleton_unknown_a, skeleton_unknown_b);
    assert_eq!(
        skeleton_unknown_a,
        profile.sample_skeleton(&base),
        "unknown capture names fall back to the source idle capture"
    );
}

#[test]
fn animation_clips_change_skeleton_and_composed_quads_across_frames() {
    use opensoulbringer::animation::AnimationClipKind;

    let fixture = Fixture::new();
    let profile = write_source_humanoid_profile(&fixture);
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let base = CharacterAnimationPose::idle(0.0, 1.9635);
    let idle_skeleton = profile.sample_skeleton(&base);
    let cases = [
        (AnimationClipKind::Idle, 4u32, None),
        (AnimationClipKind::Walk, 6, None),
        (AnimationClipKind::Run, 6, None),
        (AnimationClipKind::Attack, 4, None),
        (AnimationClipKind::Hurt, 2, None),
        (AnimationClipKind::Death, 5, None),
        (AnimationClipKind::Capture, 4, Some("cM_RING_BELL2")),
    ];
    for (kind, frame_count, pose_name) in cases {
        let mut pose = base.clone();
        pose.clip_kind = kind;
        pose.frame_count = frame_count;
        pose.pose = pose_name.map(str::to_owned);
        let mut skeletons = Vec::new();
        let mut quads = Vec::new();
        for frame_index in 0..frame_count {
            pose.frame_index = frame_index;
            let skeleton = profile.sample_skeleton(&pose);
            let composed = compose_character_sprites_animated(
                &profile,
                &pose,
                [0.0, 0.0, 0.0],
                camera,
                (640, 480),
            );
            assert!(!composed.is_empty(), "{kind:?} frame {frame_index} produced quads");
            assert_eq!(
                skeleton,
                profile.sample_skeleton(&pose),
                "{kind:?} frame {frame_index} must be deterministic"
            );
            assert_eq!(
                composed,
                compose_character_sprites_animated(
                    &profile,
                    &pose,
                    [0.0, 0.0, 0.0],
                    camera,
                    (640, 480),
                ),
                "{kind:?} frame {frame_index} quads must be deterministic"
            );
            skeletons.push(skeleton);
            quads.push(composed);
        }
        for window in skeletons.windows(2) {
            assert_ne!(
                window[0], window[1],
                "{kind:?} adjacent frames must change the skeleton"
            );
        }
        for window in quads.windows(2) {
            assert_ne!(
                window[0], window[1],
                "{kind:?} adjacent frames must change rendered quads"
            );
        }
    }

    let mut death = base.clone();
    death.clip_kind = AnimationClipKind::Death;
    death.frame_count = 5;
    death.frame_index = 4;
    let fallen = profile.sample_skeleton(&death);
    assert!(
        fallen.points[0][1] < idle_skeleton.points[0][1],
        "death capture collapses the head point"
    );

    let mut walk = base.clone();
    walk.clip_kind = AnimationClipKind::Walk;
    walk.frame_count = 6;
    let mut run = walk.clone();
    run.clip_kind = AnimationClipKind::Run;
    assert_ne!(profile.sample_skeleton(&walk), profile.sample_skeleton(&run));
    assert_ne!(
        compose_character_sprites_animated(&profile, &walk, [0.0, 0.0, 0.0], camera, (640, 480)),
        compose_character_sprites_animated(&profile, &run, [0.0, 0.0, 0.0], camera, (640, 480))
    );
}

#[test]
fn animation_pose_uses_skeleton_bones_not_procedural_part_offsets() {
    use opensoulbringer::animation::AnimationClipKind;

    let fixture = Fixture::new();
    let profile = write_source_humanoid_profile(&fixture);
    let rig = profile.rig();
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let idle = CharacterAnimationPose::idle(0.0, 1.9635);
    assert_eq!(profile.sample_skeleton(&idle), profile.sample_skeleton(&idle));
    assert_ne!(profile.sample_skeleton(&idle), CharacterSkeleton::rest());

    let mut walk = idle.clone();
    walk.clip_kind = AnimationClipKind::Walk;
    walk.frame_count = 6;
    let mut skeletons = Vec::new();
    let mut quads = Vec::new();
    for frame_index in 0..3 {
        walk.frame_index = frame_index;
        skeletons.push(profile.sample_skeleton(&walk));
        quads.push(compose_character_sprites_animated(
            &profile,
            &walk,
            [0.0, 0.0, 0.0],
            camera,
            (640, 480),
        ));
    }
    assert_ne!(skeletons[0], skeletons[1]);
    assert_ne!(skeletons[1], skeletons[2]);
    assert_ne!(skeletons[0], skeletons[2]);
    assert_ne!(quads[0], quads[1]);
    assert_ne!(quads[1], quads[2]);

    let bone_direction = |skeleton: &CharacterSkeleton, part: &str| {
        let (p3, p2) = skeleton.part_bone_with_rig(&rig, part).expect("part bone");
        let vector = [p2[0] - p3[0], p2[1] - p3[1], p2[2] - p3[2]];
        let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
        [vector[0] / length, vector[1] / length, vector[2] / length]
    };
    let thigh_a = bone_direction(&skeletons[0], "uleg");
    let thigh_b = bone_direction(&skeletons[1], "uleg");
    let dot = thigh_a[0] * thigh_b[0] + thigh_a[1] * thigh_b[1] + thigh_a[2] * thigh_b[2];
    assert!(dot < 0.9999, "thigh bone must change between walk frames");

    let mut renamed = walk.clone();
    renamed.frame_index = 0;
    renamed.pose = Some("unrelated_pose_name".to_owned());
    assert_eq!(profile.sample_skeleton(&renamed), skeletons[0]);
    assert_eq!(
        compose_character_sprites_animated(&profile, &renamed, [0.0, 0.0, 0.0], camera, (640, 480)),
        quads[0]
    );
}

#[test]
fn proportions_and_breath_modifiers_match_source_formulas() {
    use opensoulbringer::render3d::skeleton::{
        Proportions, apply_breath, breath_factor,
    };

    let mut points = CharacterSkeleton::rest().points;
    let base = points;
    // Shoulder width alone moves P5/P6 side groups outward by 2 * offset.
    let shoulder = Proportions {
        shoulder_width_offset: 0.26,
        ..Proportions::default()
    };
    shoulder.apply(&mut points, 0);
    let span = points[6][2] - points[5][2];
    let base_span = base[6][2] - base[5][2];
    assert!(
        (span - base_span * (1.0 + 2.0 * shoulder.shoulder_width_offset)).abs() < 1e-3,
        "shoulder modifier span {span} vs base {base_span}"
    );
    // Points outside the arm/shoulder groups are unchanged by that modifier.
    assert_eq!(points[0], base[0]);
    assert_eq!(points[13], base[13]);

    // Global scale scales every point.
    let mut scaled = base;
    Proportions {
        scale: 1.1,
        ..Proportions::default()
    }
    .apply(&mut scaled, 0);
    assert!((scaled[4][1] - base[4][1] * 1.1).abs() < 1e-3);
    assert!((scaled[0][1] - base[0][1] * 1.1).abs() < 1e-3);

    // Right-arm points are scaled toward P6; upper-body points toward P4.
    let mut arm = base;
    Proportions {
        right_arm: 0.7,
        ..Proportions::default()
    }
    .apply(&mut arm, 0);
    let anchor = base[6];
    let target = base[7];
    let expected = [
        anchor[0] + 0.7 * (target[0] - anchor[0]),
        anchor[1] + 0.7 * (target[1] - anchor[1]),
        anchor[2] + 0.7 * (target[2] - anchor[2]),
    ];
    assert!((arm[7][0] - expected[0]).abs() < 1e-4);
    assert!((arm[7][1] - expected[1]).abs() < 1e-4);
    assert!((arm[7][2] - expected[2]).abs() < 1e-4);
    assert_eq!(arm[13], base[13]);

    let mut upper = base;
    Proportions {
        upper_body: 1.2,
        ..Proportions::default()
    }
    .apply(&mut upper, 0);
    let anchor = base[4];
    let target = base[0];
    assert!(
        (upper[0][1] - (anchor[1] + 1.2 * (target[1] - anchor[1]))).abs() < 1e-4
    );
    assert_eq!(upper[13], base[13]);

    // Breathing factor matches 0x10033f40 exactly at key triangle ticks.
    assert!((breath_factor(0.0) - 0.98625).abs() < 1e-6);
    assert!((breath_factor(120.0) - (1.0f32.sin().powi(2) * 0.0275 + 0.98625)).abs() < 1e-6);
    assert!((breath_factor(500.0) - 0.98625).abs() < 1e-6);
    let mut breathing = base;
    let before = breathing;
    apply_breath(&mut breathing, 1.01);
    assert!((breathing[3][0] - (before[3][0] * 1.01 + before[4][0] * -0.01)).abs() < 1e-3);
    assert_eq!(breathing[4], before[4], "pelvis is the breathing anchor");
    assert_eq!(breathing[11], before[11], "breathing table leaves legs fixed");
}

fn test_sprite_quad(
    part: &str,
    rect: Rect,
    depth: f32,
    z: f32,
    page_slot: u8,
) -> opensoulbringer::render3d::SpriteQuad {
    opensoulbringer::render3d::SpriteQuad {
        part: part.to_owned(),
        page_slot,
        uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        corners: [
            [rect.x, 0.0, 0.0],
            [rect.right(), 0.0, 0.0],
            [rect.right(), 0.0, 1.0],
            [rect.x, 0.0, 1.0],
        ],
        screen: [
            [rect.x, rect.y],
            [rect.right(), rect.y],
            [rect.right(), rect.bottom()],
            [rect.x, rect.bottom()],
        ],
        z: [z; 4],
        depth,
        shade: 0,
    }
}

#[test]
fn character_shading_uses_retail_ramp_and_minus_128_skips_character() {
    let fixture = Fixture::new();
    let profile = write_source_humanoid_profile(&fixture);
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let mut pose = CharacterAnimationPose::idle(0.0, 1.9635);
    pose.shade = 64;
    let shaded = compose_character_sprites_animated(
        &profile,
        &pose,
        [0.0, 0.0, 0.0],
        camera,
        (640, 480),
    );
    assert!(!shaded.is_empty());
    assert!(shaded.iter().all(|quad| quad.shade == 64));
    pose.shade = -128;
    assert!(
        compose_character_sprites_animated(
            &profile,
            &pose,
            [0.0, 0.0, 0.0],
            camera,
            (640, 480)
        )
        .is_empty(),
        "the original renderer drops the whole character at shade -128"
    );

    let mut pages = BTreeMap::new();
    pages.insert(0u8, vec![255u8; 256 * 256 * 4]);
    let mut cache = opensoulbringer::render3d::SpriteCache::from_pages(
        opensoulbringer::render3d::CharacterPages { pages },
    );
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let rect = Rect::new(220.0, 170.0, 80.0, 80.0);
    let quad = test_sprite_quad("body", rect, 600.0, 0.3, 0);
    let mut shaded = quad.clone();
    shaded.shade = -64;
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    assert!(cache.draw_quad(&mut renderer, &shaded).expect("shaded draw"));
    let frame = renderer.end_frame().expect("end frame");
    let pixel = frame.pixel(260, 210).expect("center pixel");
    let expected = shade_color(-64, ShadeOptions::retail()).to_rgba();
    assert!(
        (i16::from(pixel[0]) - i16::from(expected[0])).abs() <= 2,
        "pixel {:?} vs ramp color {:?}",
        pixel,
        expected
    );
    cache.release(&mut renderer);
}

#[test]
fn character_sprite_draw_state_depth_tests_and_back_to_front_sort() {
    assert_eq!(
        CHARACTER_SPRITE_DRAW_STATE,
        DrawState::new(
            BlendState::STRAIGHT_ALPHA,
            CompareFunction::LessEqual,
            true,
            AlphaTest::GREATER_ZERO,
        )
    );

    let mut pages = BTreeMap::new();
    for slot in 0..=2u8 {
        pages.insert(slot, vec![255u8; 256 * 256 * 4]);
    }
    let mut cache = opensoulbringer::render3d::SpriteCache::from_pages(
        opensoulbringer::render3d::CharacterPages { pages },
    );
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let rect = Rect::new(200.0, 150.0, 120.0, 120.0);
    let blocker = Quad::solid(rect, Color::RED).with_z(0.2);

    // Sprite behind a nearer world quad is occluded.
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer.draw_world_quad(&blocker).expect("blocker");
    let behind = test_sprite_quad("body", rect, 400.0, 0.4, 0);
    assert!(cache.draw_quad(&mut renderer, &behind).expect("behind"));
    let frame = renderer.end_frame().expect("end frame");
    let pixel = frame.pixel(260, 210).expect("center pixel");
    assert_eq!(
        pixel[..3],
        Color::RED.to_rgba()[..3],
        "behind sprite must not draw over nearer world geometry"
    );

    // Sprite in front of a farther world quad is visible.
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    renderer.draw_world_quad(&blocker).expect("blocker");
    let front = test_sprite_quad("body", rect, 200.0, 0.1, 0);
    assert!(cache.draw_quad(&mut renderer, &front).expect("front"));
    let frame = renderer.end_frame().expect("end frame");
    let pixel = frame.pixel(260, 210).expect("center pixel");
    assert_ne!(pixel[..3], Color::RED.to_rgba()[..3]);
    assert!(pixel[0] > 100 && pixel[1] > 100 && pixel[2] > 100);

    // Deterministic back-to-front sort by average depth, then page, then part.
    let mut quads = vec![
        test_sprite_quad("head", rect, 600.0, 0.2, 2),
        test_sprite_quad("body", rect, 1200.0, 0.5, 0),
        test_sprite_quad("arm", rect, 600.0, 0.2, 1),
        test_sprite_quad("leg", rect, 600.0, 0.2, 1),
    ];
    sort_sprite_quads(&mut quads);
    let names: Vec<&str> = quads.iter().map(|quad| quad.part.as_str()).collect();
    assert_eq!(names, vec!["body", "arm", "leg", "head"]);
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    assert_eq!(
        cache.draw_quads(&mut renderer, &quads).expect("draw quads"),
        4
    );
    let _ = renderer.end_frame().expect("end frame");
    cache.release(&mut renderer);
}

#[test]
fn b16_rgb565_decode_and_level_page_override() {
    // Word: alpha=1, r5=31, g5=15, b5=1.
    let word: u16 = 0x8000 | (31 << 10) | (15 << 5) | 1;
    let mut bytes = vec![0u8; 131_072];
    for chunk in bytes.chunks_exact_mut(2) {
        chunk.copy_from_slice(&word.to_le_bytes());
    }
    let rgba = decode_b16_page_rgba(&bytes).expect("decode b16");
    // r=255; g6=(15<<1)|(15>>4)=30 -> (30<<2)|(30>>4)=121; b5=1 -> 8.
    assert_eq!(&rgba[0..4], &[255, 121, 8, 255]);
    // Alpha bit clear -> transparent.
    bytes[0..2].copy_from_slice(&0u16.to_le_bytes());
    let rgba = decode_b16_page_rgba(&bytes).expect("decode transparent");
    assert_eq!(rgba[3], 0);
    assert!(decode_b16_page_rgba(&bytes[..100]).is_err());

    let pixels = vec![255, 74, 66, 255, 100, 100, 100, 255];
    let pixels = quantize_rgb565_buffer(&pixels);
    // r=255, g=74->g6=18->73, b=66->b5=8->66.
    assert_eq!(&pixels[0..4], &[255, 73, 66, 255]);
    assert_eq!(pixels[7], 255);

    let fixture = fixture_with_pages();
    // Level container: slot 0 -> page 0 (all index 1 = white in the fixture).
    let mut container = vec![0xFFu8; 129];
    container[0] = 0;
    container[1] = 0; // slot 0 -> page 0
    container.extend(std::iter::repeat_n(1u8, PAGE_BYTES));
    fixture.write("levels/demo/bins.bin", &container);
    let table = LevelPageTable::parse(container.clone()).expect("level container");
    assert!(table.has_slot(0));
    assert!(!table.has_slot(2));
    assert!(table.page_indices(0).is_some());
    assert!(LevelPageTable::parse(vec![0u8; 10]).is_err());

    let cache = TextureCache::for_level(&fixture.root, &fixture.path("levels/demo"), false)
        .expect("cache for level");
    let page0 = cache
        .decode_page(&fixture.root, 0)
        .expect("slot 0 override");
    // Fixture palette index 1 is white; global tpage0 pattern has black/red/etc.
    assert_eq!(page0.sample_rgba(0.0, 0.0), Some([255, 255, 255, 255]));
    let page2 = cache
        .decode_page(&fixture.root, 2)
        .expect("global fallback");
    assert_ne!(page2.rgba, page0.rgba);
}

#[test]
fn hud_helpers_and_deterministic_snow_are_stable() {
    let tiles = standard_hud_tiles();
    assert!(tiles.iter().any(|tile| tile.material == 0x49));
    assert!(tiles.iter().any(|tile| tile.material == 0x4A));
    assert!(tiles.iter().any(|tile| tile.material == 0x4B));
    assert_eq!(SLOT_DOT_POSITIONS.len(), 10);
    assert_eq!(SLOT_DOT_COLOR, Color::rgb(239, 182, 0));
    assert_eq!(CURSOR_DEST, [310.0, 93.0]);
    assert_eq!(CURSOR_SOURCE_PIXELS, [2.0, 130.0, 19.0, 147.0]);
    let state = HudState::reference_arrival();
    assert_eq!(state.health, 1.0);
    assert_eq!(state.mana, 1.0);
    assert!(state.enemy_health.is_none());
    assert!(state.labels && state.slot_dots && state.weapon_sword);
    assert_eq!(state.cursor, Some(CURSOR_DEST));

    let first = snow_particles(536, 420, 0, 100, 50);
    let second = snow_particles(536, 420, 0, 100, 50);
    assert_eq!(first, second);
    assert_eq!(first.len(), 50);
    assert!(first.iter().all(|p| p.x < 536 && p.y < 420));
    assert_ne!(first, snow_particles(536, 420, 1, 100, 50));
}

#[test]
fn snow_overlay_covers_full_output_proportionally_at_multiple_sizes() {
    let snow = SnowOptions {
        enabled: true,
        seed: 0,
        tick: 100,
        count: 110,
    };
    let particles = snow_particles(UI_CANVAS_WIDTH, UI_CANVAS_HEIGHT, 0, 100, 110);
    let canvas_bounds = particles
        .iter()
        .fold(None::<(f32, f32, f32, f32)>, |bounds, particle| {
            let left = particle.x as f32;
            let top = particle.y as f32;
            let right = left + particle.size as f32;
            let bottom = top + particle.size as f32;
            Some(match bounds {
                None => (left, top, right, bottom),
                Some((x0, y0, x1, y1)) => {
                    (x0.min(left), y0.min(top), x1.max(right), y1.max(bottom))
                }
            })
        });
    let (x0, y0, x1, y1) = canvas_bounds.expect("canvas snow bounds");
    let canvas_rect = Rect::new(x0, y0, x1 - x0, y1 - y0);

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    for (width, height) in [(640u32, 480u32), (1024, 768), (1024, 600)] {
        renderer.resize(width, height).expect("resize renderer");
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::BLACK).expect("clear frame");
        let drawn = draw_snow_overlay(&mut renderer, &snow).expect("draw snow overlay");
        assert_eq!(drawn, 110);
        let frame = renderer.end_frame().expect("end frame");

        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        for y in 0..frame.height() {
            for x in 0..frame.width() {
                let pixel = frame.pixel(x, y).expect("pixel");
                if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
                    continue;
                }
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((bx0, by0, bx1, by1)) => {
                        (bx0.min(x), by0.min(y), bx1.max(x), by1.max(y))
                    }
                });
            }
        }
        let (ax0, ay0, ax1, ay1) = bounds.expect("snow pixels");
        let actual = Rect::new(
            ax0 as f32,
            ay0 as f32,
            (ax1 + 1 - ax0) as f32,
            (ay1 + 1 - ay0) as f32,
        );
        let expected = renderer.ui_to_output_rect(canvas_rect);
        let tolerance = 3.0;
        assert!(
            (actual.x - expected.x).abs() <= tolerance
                && (actual.y - expected.y).abs() <= tolerance
                && (actual.right() - expected.right()).abs() <= tolerance
                && (actual.bottom() - expected.bottom()).abs() <= tolerance,
            "snow at {width}x{height}: expected {expected:?}, got {actual:?}"
        );
        // Snow must cover most of the full output rather than a capped
        // top-left region, and must extend past a fixed 536x420 box.
        assert!(
            expected.right() > width as f32 * 0.9 && expected.bottom() > height as f32 * 0.9,
            "snow at {width}x{height} must cover the full output: bounds {actual:?}"
        );
        if (width, height) != (640, 480) {
            assert!(
                expected.right() > 536.0 && expected.bottom() > 420.0,
                "snow at {width}x{height} must extend past the old 536x420 pixel box"
            );
        }
    }

    // Repeated draws at one size are byte-identical and disabling draws nothing.
    renderer.resize(1024, 600).expect("resize renderer");
    let render_snow = |renderer: &mut Renderer, options: &SnowOptions| {
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::BLACK).expect("clear frame");
        draw_snow_overlay(renderer, options).expect("draw snow overlay");
        renderer
            .end_frame()
            .expect("end frame")
            .pixels()
            .to_vec()
    };
    let frame_a = render_snow(&mut renderer, &snow);
    let frame_b = render_snow(&mut renderer, &snow);
    assert_eq!(frame_a, frame_b);
    let disabled = SnowOptions {
        enabled: false,
        ..snow
    };
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    assert_eq!(
        draw_snow_overlay(&mut renderer, &disabled).expect("draw disabled snow"),
        0
    );
    let disabled_frame = renderer.end_frame().expect("end frame");
    assert!(disabled_frame.pixels().chunks_exact(4).all(|p| p[0] == 0));
}

#[test]
fn full_frame_without_hud_is_deterministic_and_rgb565_quantized() {
    let fixture = fixture_with_pages();
    let world = load_demo(&fixture);
    let camera = default_camera(&world);
    let options = FullFrameOptions {
        draw_objects: false,
        character: None,
        hud: None,
        snow: SnowOptions {
            enabled: true,
            seed: 0,
            tick: 100,
            count: 24,
        },
        rgb565_output: true,
        ..FullFrameOptions::default()
    };
    let (first, first_stats) =
        render_full_frame(&fixture.root, &world, camera, &options).expect("full frame");
    let (second, second_stats) =
        render_full_frame(&fixture.root, &world, camera, &options).expect("full frame");
    assert_eq!(first.pixels(), second.pixels());
    assert_eq!(first_stats, second_stats);
    assert_eq!((first.width(), first.height()), (640, 480));
    assert!(first.pixels().iter().any(|&byte| byte != 0));
    assert_eq!(first_stats.snow_particles, 24);
    assert!(first_stats.rgb565_output);
    assert!(!first_stats.hud_drawn);
    assert!(first_stats.terrain.triangles_emitted > 0);
    // RGB565 output quantization is idempotent.
    assert_eq!(
        quantize_rgb565_buffer(first.pixels()),
        first.pixels().to_vec()
    );
    // HUD-less synthetic fixture cannot load HUD assets; requesting the HUD
    // reports a data error rather than panicking.
    let bad = FullFrameOptions {
        hud: Some(HudState::reference_arrival()),
        draw_objects: false,
        character: None,
        snow: SnowOptions {
            enabled: false,
            ..SnowOptions::default()
        },
        ..FullFrameOptions::default()
    };
    let err = render_full_frame(&fixture.root, &world, camera, &bad).expect_err("missing HUD");
    assert!(matches!(err, Render3dError::Io { .. }));
}
