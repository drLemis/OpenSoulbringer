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
use opensoulbringer::render3d::compose::{
    FullFrameOptions, SnowOptions, render_full_frame, snow_particles,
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
use opensoulbringer::render3d::sprites::{
    CharacterAnimationPose, CharacterProfile, Ty7Part, compose_character_sprites,
    compose_character_sprites_animated, parse_parameter_text, select_profile_frames,
    sprite_quad_for_part,
};
use opensoulbringer::render3d::terrain::{
    ShadeOptions, TerrainRenderOptions, build_terrain, normalized_uv, render_terrain, shade_color,
    shade_ramp, signed_faded_shade, terrain_triangles,
};
use opensoulbringer::renderer::Color;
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
    };
    let frames = select_profile_frames(&profile, 0.0, 1.9635);
    assert_eq!(frames.len(), 2);
    let quads = compose_character_sprites(&profile, 0.0, 1.9635, [267.0, 290.0], 60.0);
    assert_eq!(quads.len(), 2);
    for quad in &quads {
        assert!(quad.dest.y >= 290.0 - 60.0 - 0.01);
        assert!(quad.dest.bottom() <= 290.0 + 0.01);
        assert!(quad.page_slot == 36);
    }
    let single = sprite_quad_for_part(
        "body",
        profile.part("body").expect("body"),
        0.0,
        1.9635,
        opensoulbringer::renderer::Rect::new(10.0, 20.0, 30.0, 30.0),
    )
    .expect("single quad");
    assert_eq!(single.dest.x, 10.0);
    assert_eq!(single.page_slot, 36);
    assert!(compose_character_sprites(&profile, 0.0, 1.9635, [0.0, 0.0], 0.0).is_empty());

    // Idle frame 0 matches the static layout; facing selects another `.ty7`
    // record and animation frames alter the documented part offset.
    let idle = CharacterAnimationPose::idle(0.0, 1.9635);
    assert_eq!(
        compose_character_sprites_animated(&profile, &idle, [267.0, 290.0], 60.0),
        quads
    );
    let mut facing = idle.clone();
    facing.rotation = PI;
    let turned = compose_character_sprites_animated(&profile, &facing, [267.0, 290.0], 60.0);
    assert!(turned.iter().all(|quad| quad.page_slot == 37));
    let mut walk = idle.clone();
    walk.clip_kind = opensoulbringer::animation::AnimationClipKind::Walk;
    walk.frame_count = 6;
    walk.frame_index = 1;
    let walk_quad = compose_character_sprites_animated(&profile, &walk, [267.0, 290.0], 60.0);
    assert_ne!(walk_quad, quads, "walk frame changes the composed sprite");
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
    assert_eq!(first_stats.snow_particles, 24);
    assert!(first_stats.rgb565_output);
    assert!(!first_stats.hud_drawn);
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
