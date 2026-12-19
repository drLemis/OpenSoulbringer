//! Ignored original-data tests for `render3d` wave 1.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test render3d_real_data -- --ignored --nocapture

use std::fs;
use std::path::{Path, PathBuf};

use opensoulbringer::app::presentation::{snow_options_for_session, weather_visual_state};
use opensoulbringer::entity::WorldPosition;
use opensoulbringer::render3d::Render3dError;
use opensoulbringer::render3d::camera::{
    Camera, Projection, ScreenMapping, default_camera, save_camera_from_slot,
};
use opensoulbringer::render3d::compose::{
    CharacterPose, FullFrameOptions, SnowOptions, render_full_frame,
};
use opensoulbringer::render3d::terrain::{ShadeOptions, TerrainRenderOptions, render_terrain};
use opensoulbringer::renderer::RgbaFrame;
use opensoulbringer::session::{GameSession, ScriptToggles, SessionConfig};
use opensoulbringer::world::WorldMap;

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn load_eriv() -> (PathBuf, WorldMap) {
    let root = game_root();
    let world = WorldMap::load_identifier(&root, "eriv", None).expect("load eriv");
    assert_eq!(world.dimensions(), (128, 128));
    (root, world)
}

/// Calibrated camera for `captures/original/map-eriv.png`.
///
/// Refined in wave 2 against the level page container (`levels/eriv/bins.bin`,
/// slots `0..=33`) plus `.ob` object landmarks (hut roof, crates, barrel).
#[allow(dead_code)]
pub const REFERENCE_CAPTURE_EYE: [f32; 3] = opensoulbringer::render3d::CAPTURE_CAMERA_EYE;
#[allow(dead_code)]
pub const REFERENCE_CAPTURE_TARGET: [f32; 3] = opensoulbringer::render3d::CAPTURE_CAMERA_TARGET;

fn capture_camera() -> Camera {
    opensoulbringer::render3d::capture_camera()
}

fn nonblack_pixels(frame: &RgbaFrame) -> usize {
    frame
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        .count()
}

fn run_metrics(reference: &Path, actual: &Path) -> Option<String> {
    let script = r#"
import sys, numpy as np
from PIL import Image
ref=np.asarray(Image.open(sys.argv[1]).convert('RGB')).astype(np.int16)
act=np.asarray(Image.open(sys.argv[2]).convert('RGB')).astype(np.int16)
if ref.shape != act.shape:
    print(f'dimension mismatch {ref.shape} vs {act.shape}')
    sys.exit(2)
diff=np.any(np.abs(ref-act)>2,axis=2)
world=np.zeros(diff.shape,bool); world[:420,:536]=True
mask=world.copy()
# documented exclusion boxes: hut/house, crates, barrel, tree, player, cursor
mask[:285,:200]=False
mask[160:220,185:245]=False
mask[225:285,25:85]=False
mask[120:170,205:245]=False
mask[:110,300:385]=False
mask[210:305,240:308]=False
mask[85:110,300:330]=False
right=np.zeros(diff.shape,bool); right[:420,536:]=True
bottom=np.zeros(diff.shape,bool); bottom[420:,:]=True
print(f'full_diff={diff.mean()*100:.2f}% differing={int(diff.sum())}/{diff.size}')
print(f'world_diff={diff[world].mean()*100:.2f}% differing={int(diff[world].sum())}/{int(world.sum())}')
print(f'right_column_diff={diff[right].mean()*100:.2f}% differing={int(diff[right].sum())}/{int(right.sum())}')
print(f'bottom_bar_diff={diff[bottom].mean()*100:.2f}% differing={int(diff[bottom].sum())}/{int(bottom.sum())}')
print(f'terrain_masked_diff={diff[mask].mean()*100:.2f}% differing={int(diff[mask].sum())}/{int(mask.sum())}')
"#;
    let output = std::process::Command::new("python")
        .arg("-c")
        .arg(script)
        .arg(reference)
        .arg(actual)
        .output();
    match output {
        Ok(output) if output.status.success() => {
            Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
        }
        Ok(output) => {
            eprintln!(
                "metrics helper failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            None
        }
        Err(err) => {
            eprintln!("cannot run python metrics helper: {err}");
            None
        }
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_cameras_match_research_projection() {
    let (root, world) = load_eriv();
    let default = default_camera(&world);
    assert_eq!(default.target, [16384.0, 16384.0, 1024.0]);
    assert_eq!(default.eye, [16384.0, 18432.0, 3072.0]);
    assert_eq!(default.roll, 0.0);
    assert_eq!(default.zoom, 640.0);

    let save = save_camera_from_slot(&root, -1).expect("save-1 camera");
    assert_eq!(save.eye, [20102.0, 6512.0, 1340.0]);
    assert_eq!(save.target, [20102.0, 4464.0, 340.0]);
    assert_eq!(save.roll, 0.0);
    let projection = Projection::new(save, ScreenMapping::reference());
    let target = projection.project(20102.0, 4464.0, 340.0).expect("target");
    assert!((target.sx - 267.0).abs() < 0.01);
    assert!((target.sy - 270.0).abs() < 0.01);
    let ground = projection.project(20102.0, 4464.0, 240.0).expect("ground");
    assert!((ground.sx - 267.0).abs() < 0.01);
    assert!((ground.sy - 289.81).abs() < 0.03);
    let start = projection.project(20070.0, 4432.0, 240.0).expect("start");
    assert!((start.sx - 260.03).abs() < 0.03);
    assert!((start.sy - 286.51).abs() < 0.03);
    let jetty = projection.project(19200.0, 4352.0, 128.0).expect("jetty");
    assert!((jetty.sx - 80.24).abs() < 0.05);
    assert!((jetty.sy - 299.27).abs() < 0.05);

    // Cell corners around the camera target project into the expected screen
    // region (terrain fills lower/middle screen, not just a strip).
    let c17 = projection
        .project(78.0 * 256.0, 17.0 * 256.0, 0.0)
        .expect("cell 78,17");
    assert!((c17.sx - 240.0).abs() < 3.0);
    assert!((c17.sy - 322.0).abs() < 3.0);
    let c19 = projection
        .project(78.0 * 256.0, 19.0 * 256.0, 0.0)
        .expect("cell 78,19");
    assert!((c19.sx - 234.0).abs() < 3.0);
    assert!((c19.sy - 389.0).abs() < 3.0);
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for cy in 1..=33u32 {
        for cx in 62..=94u32 {
            if let Some(cell) = world.cell(cx, cy)
                && let Some(p) =
                    projection.project(cx as f32 * 256.0, cy as f32 * 256.0, cell.height as f32)
                && p.w > 10.0
            {
                min_x = min_x.min(p.sx);
                max_x = max_x.max(p.sx);
                min_y = min_y.min(p.sy);
                max_y = max_y.max(p.sy);
            }
        }
    }
    eprintln!(
        "save-1 visible corner screen bbox in front of camera: x {:.1}..{:.1}, y {:.1}..{:.1}",
        min_x, max_x, min_y, max_y
    );
    assert!(max_x - min_x > 500.0);
    assert!(max_y - min_y > 250.0);
    // The calibrated hut-scene camera is a separate pose from save-1.
    assert_ne!(capture_camera(), save);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_hidden_cells_are_skipped_and_other_levels_have_none() {
    let (root, world) = load_eriv();
    let hidden: Vec<(u32, u32)> = world
        .cells()
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.is_hidden())
        .map(|(index, _)| {
            (
                (index % world.width() as usize) as u32,
                (index / world.width() as usize) as u32,
            )
        })
        .collect();
    assert_eq!(hidden, vec![(77, 16), (78, 16), (77, 17), (78, 17)]);
    for &(x, y) in &hidden {
        let cell = world.cell(x, y).expect("hidden eriv cell");
        assert_ne!(cell.has_spt, 0);
        let record = world.spt_record(cell.spt_id as usize).expect("spt record");
        assert_eq!(record.shape_type, 9);
        assert!(
            world
                .height_at(x as i32 * 256 + 128, y as i32 * 256 + 128)
                .is_some(),
            "hidden cell ({x}, {y}) must keep height data"
        );
    }
    for level in ["tpalace", "thard"] {
        let other = WorldMap::load_identifier(&root, level, None).expect("load other level");
        assert_eq!(
            other.cells().iter().filter(|cell| cell.is_hidden()).count(),
            0,
            "{level} has no hidden cells"
        );
    }

    // The save-1 camera covers all four hidden cells; their normal quads and
    // type-9 `.spt` top quads must not emit terrain triangles.
    let save_camera = Camera::new([20102.0, 6512.0, 1340.0], [20102.0, 4464.0, 340.0]);
    let options = TerrainRenderOptions::default();
    let (_, stats) = render_terrain(&root, &world, save_camera, &options).expect("render eriv");
    assert_eq!(stats.cells_skipped_flag, 4);
    assert_eq!(stats.special_types_skipped, 0);
    assert_eq!(stats.normal_cells, 834);
    assert_eq!(stats.special_top_quads, 18);
    assert_eq!(stats.special_walls, 9);
    assert_eq!(stats.triangles_emitted, 1720);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_renders_terrain_with_save_default_and_capture_cameras() {
    let (root, world) = load_eriv();
    let out_dir = repo_root().join("captures").join("parity_render3d");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let save_camera = save_camera_from_slot(&root, -1).expect("save-1 camera");
    let default_camera = default_camera(&world);

    let mut options = TerrainRenderOptions::default();
    let (save_frame, save_stats) =
        render_terrain(&root, &world, save_camera, &options).expect("save camera render");
    save_frame
        .save_png(out_dir.join("eriv_save1_camera.png"))
        .expect("save eriv_save1_camera.png");
    assert_eq!(save_stats.cells_considered, 33 * 33);
    assert_eq!(save_stats.normal_cells, 834);
    assert_eq!(save_stats.special_top_quads, 18);
    assert_eq!(save_stats.special_walls, 9);
    assert_eq!(save_stats.special_types_skipped, 0);
    assert_eq!(save_stats.cells_skipped_flag, 4);
    assert_eq!(save_stats.triangles_emitted, 1720);
    assert!(save_stats.pages.contains(&0));
    assert!(save_stats.pages.contains(&10));
    assert_eq!(
        save_stats.pages,
        vec![0, 1, 2, 4, 6, 7, 9, 10, 13, 14, 15, 23]
    );
    assert!(
        nonblack_pixels(&save_frame) > 150_000,
        "save-1 terrain should fill most of the frame, got {} non-black pixels",
        nonblack_pixels(&save_frame)
    );

    let (default_frame, default_stats) =
        render_terrain(&root, &world, default_camera, &options).expect("default camera render");
    default_frame
        .save_png(out_dir.join("eriv_default_camera.png"))
        .expect("save eriv_default_camera.png");
    assert_eq!(default_stats.cells_considered, 33 * 33);
    assert_eq!(default_stats.normal_cells, 1079);
    assert_eq!(default_stats.special_top_quads, 11);
    assert_eq!(default_stats.special_walls, 13);
    assert_eq!(default_stats.special_types_skipped, 0);
    assert_eq!(default_stats.triangles_emitted, 2192);
    assert_eq!(default_stats.pages, vec![0, 1, 2, 4, 5, 6, 7, 8, 9, 10, 15]);
    assert!(nonblack_pixels(&default_frame) > 20_000);

    let (capture_frame, capture_stats) =
        render_terrain(&root, &world, capture_camera(), &options).expect("capture camera render");
    capture_frame
        .save_png(out_dir.join("eriv_capture_camera.png"))
        .expect("save eriv_capture_camera.png");
    assert_eq!(capture_stats.cells_considered, 33 * 33);
    assert!(capture_stats.normal_cells > 500);
    assert!(capture_stats.special_top_quads > 10);
    assert!(capture_stats.special_walls > 5);
    assert_eq!(capture_stats.special_types_skipped, 0);
    assert!(capture_stats.triangles_emitted > 1000);
    assert!(capture_stats.pages.contains(&0));
    assert!(capture_stats.pages.contains(&13));
    assert!(nonblack_pixels(&capture_frame) > 150_000);
    eprintln!("save stats: {:?}", save_stats);
    eprintln!("default stats: {:?}", default_stats);
    eprintln!("capture stats: {:?}", capture_stats);

    // Calibration variant with shading/fade disabled.
    options.shade = ShadeOptions::disabled();
    let (unshaded, _) =
        render_terrain(&root, &world, capture_camera(), &options).expect("unshaded render");
    unshaded
        .save_png(out_dir.join("eriv_capture_camera_unshaded.png"))
        .expect("save eriv_capture_camera_unshaded.png");
    assert!(nonblack_pixels(&unshaded) > 150_000);

    let reference = repo_root()
        .join("captures")
        .join("original")
        .join("map-eriv.png");
    for name in [
        "eriv_save1_camera.png",
        "eriv_default_camera.png",
        "eriv_capture_camera.png",
        "eriv_capture_camera_unshaded.png",
    ] {
        let path = out_dir.join(name);
        eprintln!("--- metrics {name} vs captures/original/map-eriv.png ---");
        match run_metrics(&reference, &path) {
            Some(report) => eprintln!("{report}"),
            None => eprintln!("metrics unavailable (python/Pillow not found)"),
        }
    }
    let _ = Render3dError::Renderer;
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_full_frames_with_objects_character_snow_and_hud() {
    let (root, world) = load_eriv();
    let out_dir = repo_root().join("captures").join("parity_render3d");
    fs::create_dir_all(&out_dir).expect("create output dir");
    let save_camera = save_camera_from_slot(&root, -1).expect("save-1 camera");

    let brigand_dir = world.level_dir().join("ER1").join("Brigand1");
    let profile_dir = if brigand_dir.exists() {
        brigand_dir
    } else {
        world.level_dir().join("ER1").join("Hammer")
    };
    let capture_camera = capture_camera();
    let projection = Projection::new(capture_camera, ScreenMapping::reference());
    let ground_z = world
        .height_at(
            capture_camera.target[0].round() as i32,
            capture_camera.target[1].round() as i32,
        )
        .map(|height| height as f32)
        .unwrap_or(capture_camera.target[2]);
    let position = projection
        .invert_on_height_plane(267.0, 293.0, ground_z)
        .unwrap_or(capture_camera.target);
    let character = profile_dir.exists().then(|| CharacterPose {
        profile_dir,
        pages_code: "ER1".to_owned(),
        // Face the camera (capture camera looks east from the player's front).
        rotation: std::f32::consts::PI,
        elevation: 1.9635,
        position,
    });
    let options = FullFrameOptions {
        character,
        ..FullFrameOptions::default()
    };
    let (capture_frame, capture_stats) =
        render_full_frame(&root, &world, capture_camera, &options).expect("capture full frame");
    capture_frame
        .save_png(out_dir.join("eriv_full_capture_camera.png"))
        .expect("save eriv_full_capture_camera.png");
    assert!(capture_stats.terrain.triangles_emitted > 1000);
    assert!(capture_stats.objects.placements > 50);
    assert!(capture_stats.objects.triangles_emitted > 1000);
    assert!(capture_stats.objects.pages.contains(&14));
    assert!(capture_stats.objects.pages.contains(&15));
    assert_eq!(capture_stats.sprites_drawn, 12);
    assert_eq!(capture_stats.snow_particles, 110);
    assert!(capture_stats.hud_drawn);
    assert!(capture_stats.rgb565_output);
    // Determinism of the composed frame.
    let (repeat_frame, _) =
        render_full_frame(&root, &world, capture_camera, &options).expect("repeat full frame");
    assert_eq!(capture_frame.pixels(), repeat_frame.pixels());

    let (save_frame, save_stats) =
        render_full_frame(&root, &world, save_camera, &options).expect("save full frame");
    save_frame
        .save_png(out_dir.join("eriv_full_save1_camera.png"))
        .expect("save eriv_full_save1_camera.png");
    assert!(save_stats.objects.triangles_emitted > 0);
    assert!(save_stats.hud_drawn);

    let reference = repo_root()
        .join("captures")
        .join("original")
        .join("map-eriv.png");
    for (name, stats) in [
        ("eriv_full_capture_camera.png", &capture_stats),
        ("eriv_full_save1_camera.png", &save_stats),
    ] {
        eprintln!(
            "{name}: terrain_cells={} terrain_tris={} object_placements={} object_tris={} sprites={} snow={} hud={}",
            stats.terrain.cells_considered,
            stats.terrain.triangles_emitted,
            stats.objects.placements,
            stats.objects.triangles_emitted,
            stats.sprites_drawn,
            stats.snow_particles,
            stats.hud_drawn
        );
        eprintln!("--- metrics {name} vs captures/original/map-eriv.png ---");
        match run_metrics(&reference, &out_dir.join(name)) {
            Some(report) => eprintln!("{report}"),
            None => eprintln!("metrics unavailable (python/Pillow not found)"),
        }
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_smithy_clipped_special_shapes_have_no_side_gap() {
    let (root, world) = load_eriv();
    let cells = [(51u32, 91u32), (54, 91)];
    let expected_shapes = [4u8, 2];
    for ((x, y), expected_shape) in cells.iter().zip(expected_shapes) {
        let cell = world.cell(*x, *y).expect("smithy cell");
        assert_ne!(cell.has_spt, 0);
        let record = world.spt_record(cell.spt_id as usize).expect("spt record");
        assert_eq!(record.shape_type, expected_shape);
    }

    let options = FullFrameOptions {
        draw_objects: true,
        character: None,
        hud: None,
        snow: SnowOptions {
            enabled: false,
            ..SnowOptions::default()
        },
        ..FullFrameOptions::default()
    };
    let cameras = [
        Camera::new([15848.0, 25000.0, 2548.0], [14336.0, 23552.0, 500.0]),
        Camera::new([12824.0, 25000.0, 2548.0], [14336.0, 23552.0, 500.0]),
    ];
    for camera in cameras {
        let (frame, stats) =
            render_full_frame(&root, &world, camera, &options).expect("smithy full frame");
        assert_eq!(stats.terrain.special_types_skipped, 0);
        assert!(stats.terrain.special_top_quads >= 30);
        assert!(stats.terrain.special_walls >= 40);
        // The smithy occupies the center of both 45-degree views. The old
        // fallback left a black side gap here; full geometry plus objects
        // must cover it almost completely.
        let mut black = 0usize;
        let mut total = 0usize;
        for y in 80..340 {
            for x in 120..520 {
                let index = ((y * frame.width() + x) * 4) as usize;
                let pixel = &frame.pixels()[index..index + 4];
                if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
                    black += 1;
                }
                total += 1;
            }
        }
        assert!(
            black * 20 < total,
            "smithy view has {black}/{total} black pixels in its central region"
        );
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn tpalace_l_shaped_cells_emit_clipped_polygons() {
    let root = game_root();
    let world = WorldMap::load_identifier(&root, "tpalace", None).expect("load tpalace");
    for (x, y, shape) in [(58u32, 108u32, 5u8), (59, 108, 6), (59, 109, 7)] {
        let cell = world.cell(x, y).expect("tpalace cell");
        let record = world.spt_record(cell.spt_id as usize).expect("spt record");
        assert_eq!(record.shape_type, shape);
    }
    let camera = Camera::new([16744.0, 29224.0, 3776.0], [15232.0, 27776.0, 1728.0]);
    let (frame, stats) = render_terrain(&root, &world, camera, &TerrainRenderOptions::default())
        .expect("tpalace render");
    assert_eq!(stats.special_types_skipped, 0);
    assert!(stats.special_top_quads >= 100);
    assert!(stats.special_walls >= 150);
    assert!(nonblack_pixels(&frame) > 150_000);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn source_capture_files_and_exact_local_corners_validate() {
    use opensoulbringer::animation::AnimationClipKind;
    use opensoulbringer::render3d::camera::Camera;
    use opensoulbringer::render3d::skeleton::{Cc0Capture, MpbCapture, RftCapture, TrkCapture};
    use opensoulbringer::render3d::sprites::{
        CharacterAnimationPose, CharacterProfile, compose_character_sprites_animated,
    };

    let root = game_root();
    let hammer = root.join("levels").join("eriv").join("ER1").join("Hammer");
    let profile = CharacterProfile::load(&hammer).expect("load Hammer profile");
    assert_eq!(profile.parts.len(), 12);
    assert_eq!(profile.part_scaling("head"), (1.14, 0.40));
    let props = profile.proportions();
    assert_eq!(props.upper_body, 1.0);
    assert_eq!(props.left_arm, 1.0);
    assert_eq!(props.right_arm, 1.0);
    assert!((props.shoulder_width_offset - 0.26).abs() < 1e-6);
    assert_eq!(props.scale, 1.0);
    let motion = profile.motion.as_ref().expect("Hammer mcap motion");
    assert_eq!(motion.ctype, 0);
    assert_eq!(motion.rig.limbs.len(), 14);
    assert_eq!(
        motion.rig.limb("head").expect("head limb").points,
        [0, 3, 2]
    );
    assert_eq!(
        motion.rig.limb("body").expect("body limb").points,
        [3, 4, 1]
    );

    // Exact local corners from 0x00552640 for BODY record 0.
    let body = profile.part("body").expect("body part");
    let record = &body.records[0];
    let expected = [
        [-0.5366342, 0.41027305],
        [0.53651094, 0.41027305],
        [0.53651094, -0.37883687],
        [-0.5366342, -0.37883687],
    ];
    for (actual, expected) in record.local_corners.iter().zip(expected) {
        assert!((actual[0] - expected[0]).abs() < 1e-4, "{actual:?}");
        assert!((actual[1] - expected[1]).abs() < 1e-4, "{actual:?}");
    }
    for part in profile.parts.values() {
        for record in &part.records {
            assert!(record.local_corners.iter().flatten().all(|v| v.is_finite()));
            let xs: Vec<f32> = record.original_corners.iter().map(|p| p[0]).collect();
            let ys: Vec<f32> = record.original_corners.iter().map(|p| p[1]).collect();
            let w = xs.iter().cloned().fold(f32::NEG_INFINITY, f32::max)
                - xs.iter().cloned().fold(f32::INFINITY, f32::min);
            let h = ys.iter().cloned().fold(f32::NEG_INFINITY, f32::max)
                - ys.iter().cloned().fold(f32::INFINITY, f32::min);
            assert!((w - 99.0).abs() < 1e-4 && (h - 99.0).abs() < 1e-4);
        }
    }

    let mcap = root.join("mcap");
    let startl = Cc0Capture::parse(
        &fs::read(mcap.join("MALE").join("NORM").join("startl.cc0")).expect("startl.cc0"),
    )
    .expect("parse startl");
    assert_eq!(startl.frame_count, 68);
    let mut point = [0.0f32; 3];
    startl.sample_point(0, 0, &mut point);
    assert!((point[0] - 20.7217).abs() < 0.01);
    assert!((point[1] - 286.1423).abs() < 0.01);
    let root_last = startl.sample_root(67);
    assert!((root_last[0] - 65.5915).abs() < 0.02);
    assert!((root_last[2] - 1.7674).abs() < 0.02);

    let walkl = MpbCapture::parse(
        &fs::read(mcap.join("MALE").join("NORM").join("walkl.mpb")).expect("walkl.mpb"),
        35,
    )
    .expect("parse walkl.mpb");
    assert_eq!(walkl.frame_count, 60);
    let mut walk_point = [0.0f32; 3];
    walkl.sample_point(0, 0, &mut walk_point);
    assert!((walk_point[0] - 36.9208).abs() < 0.01);
    assert!((walk_point[1] - 275.3221).abs() < 0.01);
    let trk = TrkCapture::parse(
        &fs::read(mcap.join("MALE").join("NORM").join("walkl.trk")).expect("walkl.trk"),
    )
    .expect("parse walkl.trk");
    assert_eq!(trk.frames.len(), 60);
    let trk_last = trk.sample_root(59).expect("trk root");
    assert!((trk_last[0] - 151.1693).abs() < 0.05);
    assert!((trk_last[2] - 20.9008).abs() < 0.05);

    let rft = RftCapture::parse(
        &fs::read(mcap.join("MALE").join("NORM").join("startr.rft")).expect("startr.rft"),
    )
    .expect("parse startr.rft");
    assert_eq!((rft.rows, rft.columns), (2, 80));
    assert_eq!(rft.get(1, 0), Some(0.0));
    assert!((rft.get(1, 79).unwrap() - 62.71285).abs() < 0.01);

    let fall = Cc0Capture::parse(
        &fs::read(mcap.join("MALE").join("NORM").join("fall1.cc0")).expect("fall1.cc0"),
    )
    .expect("parse fall1");
    assert_eq!(fall.frame_count, 424);
    fall.sample_point(423, 0, &mut point);
    assert!((point[1] - 22.6001).abs() < 0.02);
    assert!((point[2] + 145.0556).abs() < 0.02);

    let mgc =
        Cc0Capture::parse(&fs::read(mcap.join("SPECIAL").join("Mgc2.cc0")).expect("Mgc2.cc0"))
            .expect("parse Mgc2");
    assert_eq!(mgc.frame_count, 568);
    mgc.sample_point(0, 0, &mut point);
    assert!((point[0] - 11.9800).abs() < 0.01);
    assert!((point[1] - 285.337).abs() < 0.01);

    // Hammer idle samples the neutral upright standing capture
    // SPECIAL/MS2Ka1.cc0 frame 0 (not the forward-leaning startl walk-start
    // frame) and applies shoulderwidthoffset 0.26 to it (P5/P6 expanded to
    // 1.52x their separation), while leaving P0 unchanged.
    let standing =
        Cc0Capture::parse(&fs::read(mcap.join("SPECIAL").join("MS2Ka1.cc0")).expect("MS2Ka1.cc0"))
            .expect("parse MS2Ka1");
    let idle = CharacterAnimationPose::idle(0.0, 1.9635);
    let skeleton = profile.sample_skeleton(&idle);
    let mut raw_points = [[0.0f32; 3]; 35];
    for index in 0..35 {
        standing.sample_point(0, index, &mut raw_points[index]);
    }
    assert!((skeleton.points[0][1] - raw_points[0][1]).abs() < 0.05);
    assert!((skeleton.points[0][1] - 285.51).abs() < 0.05);
    let raw_span = raw_points[6][2] - raw_points[5][2];
    let span = skeleton.points[6][2] - skeleton.points[5][2];
    assert!(
        (span - raw_span * 1.52).abs() < 0.05,
        "{span} vs {raw_span}"
    );
    let lean_deg = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).atan2(a[1] - b[1]).to_degrees();
    let torso_lean = lean_deg(skeleton.points[3], skeleton.points[4]);
    let head_lean = lean_deg(skeleton.points[0], skeleton.points[3]);
    assert!(
        torso_lean.abs() < 2.0,
        "idle torso must be upright, lean {torso_lean}"
    );
    assert!(
        head_lean.abs() < 2.0,
        "idle head must be upright, lean {head_lean}"
    );
    // Regression evidence: the old startl walk-start frame leans the torso
    // and neck forward far beyond the standing tolerance.
    let mut startl_points = [[0.0f32; 3]; 35];
    for index in 0..35 {
        startl.sample_point(0, index, &mut startl_points[index]);
    }
    assert!(lean_deg(startl_points[3], startl_points[4]).abs() > 5.0);
    assert!(lean_deg(startl_points[0], startl_points[3]).abs() > 8.0);

    // Named cutscene captures resolve through vigmcap.dat to SPECIAL files.
    let mut ring = CharacterAnimationPose::idle(0.0, 1.9635);
    ring.clip_kind = AnimationClipKind::Capture;
    ring.frame_count = 4;
    ring.pose = Some("cM_RING_BELL2".to_owned());
    let ring_skeleton = profile.sample_skeleton(&ring);
    let mut talk = ring.clone();
    talk.pose = Some("cM_TALK_AGREE1".to_owned());
    let talk_skeleton = profile.sample_skeleton(&talk);
    assert_ne!(ring_skeleton, talk_skeleton);
    // Point 0 is unaffected by shoulderwidthoffset, so the sampled frame must
    // match SPECIAL/Mgc2.cc0 frame 0 directly.
    assert!((ring_skeleton.points[0][0] - 11.9800).abs() < 0.02);
    assert!((ring_skeleton.points[0][1] - 285.337).abs() < 0.02);

    // Every clip changes the real Hammer skeleton and renders 12 quads.
    let camera = Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    for (kind, frame_count, pose_name) in [
        (AnimationClipKind::Idle, 4u32, None),
        (AnimationClipKind::Walk, 6, None),
        (AnimationClipKind::Run, 6, None),
        (AnimationClipKind::Attack, 4, None),
        (AnimationClipKind::Hurt, 2, None),
        (AnimationClipKind::Death, 5, None),
        (AnimationClipKind::Capture, 4, Some("cM_RING_BELL2")),
    ] {
        let mut first = idle.clone();
        first.clip_kind = kind;
        first.frame_count = frame_count;
        first.frame_index = 0;
        first.pose = pose_name.map(str::to_owned);
        let mut middle = first.clone();
        middle.frame_index = (frame_count / 2).max(1);
        let first_quads = compose_character_sprites_animated(
            &profile,
            &first,
            [0.0, 0.0, 0.0],
            camera,
            (640, 480),
        );
        let middle_quads = compose_character_sprites_animated(
            &profile,
            &middle,
            [0.0, 0.0, 0.0],
            camera,
            (640, 480),
        );
        assert_eq!(first_quads.len(), 12, "{kind:?} quads");
        assert_ne!(
            profile.sample_skeleton(&first),
            profile.sample_skeleton(&middle),
            "{kind:?} skeleton frames"
        );
        assert_ne!(first_quads, middle_quads, "{kind:?} rendered quads");
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_profiles_render_at_reference_scale_and_bounds() {
    use opensoulbringer::render3d::camera::{Projection, ScreenMapping};
    use opensoulbringer::render3d::capture_camera;
    use opensoulbringer::render3d::sprites::{
        CharacterAnimationPose, CharacterProfile, compose_character_sprites_animated,
    };

    let (root, world) = load_eriv();
    let camera = capture_camera();
    let projection = Projection::new(camera.rotated(), ScreenMapping::for_size(640, 480));
    let ground_z = world
        .height_at(
            camera.target[0].round() as i32,
            camera.target[1].round() as i32,
        )
        .map(|height| height as f32)
        .unwrap_or(camera.target[2]);
    let position = projection
        .invert_on_height_plane(267.0, 293.0, ground_z)
        .expect("invert feet anchor");

    let pc = CharacterProfile::load(&root.join("data").join("PCStage1").join("PCStage1"))
        .expect("load PCStage1");
    assert!(pc.motion.is_some());
    // Reference capture player faces the camera (west); `.ty7` rotation 0 is
    // the front view.
    let pose = CharacterAnimationPose::idle(std::f32::consts::PI, 1.9635);
    let quads = compose_character_sprites_animated(&pc, &pose, position, camera, (640, 480));
    assert_eq!(quads.len(), 12);
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for quad in &quads {
        let b = quad.screen_bounds();
        assert!(b.x.is_finite() && b.y.is_finite() && b.width.is_finite() && b.height.is_finite());
        min_x = min_x.min(b.x);
        max_x = max_x.max(b.right());
        min_y = min_y.min(b.y);
        max_y = max_y.max(b.bottom());
    }
    let height = max_y - min_y;
    let width = max_x - min_x;
    // Reference map-eriv player box: x 255..281, y 232..291 (about 59 px tall).
    // The upright source standing stance projects about 65 px tall at this
    // calibrated camera (about 2.5 px taller than the old forward-leaning
    // walk-start frame), so the reference tolerance covers that stance delta.
    assert!(
        (height - 59.0).abs() <= 7.0,
        "PCStage1 projected height {height} not near reference 59 px"
    );
    assert!(
        (width - 27.0).abs() <= 5.0,
        "PCStage1 projected width {width} not near reference 27 px"
    );
    // The idle skeleton itself is upright in capture space (standing pose,
    // not the forward-leaning walk-start frame).
    let idle_skeleton = pc.sample_skeleton(&pose);
    let torso_lean = (idle_skeleton.points[3][0] - idle_skeleton.points[4][0])
        .atan2(idle_skeleton.points[3][1] - idle_skeleton.points[4][1])
        .to_degrees();
    let head_lean = (idle_skeleton.points[0][0] - idle_skeleton.points[3][0])
        .atan2(idle_skeleton.points[0][1] - idle_skeleton.points[3][1])
        .to_degrees();
    assert!(
        torso_lean.abs() < 2.0,
        "PCStage1 idle torso lean {torso_lean}"
    );
    assert!(head_lean.abs() < 2.0, "PCStage1 idle head lean {head_lean}");
    assert!((226.0..=238.0).contains(&min_y), "top {min_y}");
    assert!((286.0..=300.0).contains(&max_y), "bottom {max_y}");
    assert!((247.0..=261.0).contains(&min_x), "left {min_x}");
    assert!((274.0..=288.0).contains(&max_x), "right {max_x}");

    for profile_name in ["AllisHam", "Brigand1", "FarmerM", "Hammer"] {
        let dir = root
            .join("levels")
            .join("eriv")
            .join("ER1")
            .join(profile_name);
        let profile = CharacterProfile::load(&dir).expect("load NPC profile");
        assert!(
            profile.motion.is_some(),
            "{profile_name} should discover mcap motion"
        );
        let quads =
            compose_character_sprites_animated(&profile, &pose, position, camera, (640, 480));
        assert_eq!(quads.len(), 12, "{profile_name}");
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_indoor_areas_and_interior_levels_suppress_snow() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(1)).expect("session");
    session.load_map("eriv").expect("load eriv");
    let outdoor = weather_visual_state(&session);
    assert!(outdoor.snow_enabled, "eriv outdoors must keep snow");
    assert!(!outdoor.indoors);
    assert!(snow_options_for_session(&session).enabled);

    // Original eriv `int` area covers the Allis hut interior room at
    // ER_ALLIS_HUT_IN (512,3072). The exterior start is pP_START (20070,4432).
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.position = WorldPosition::new(640, 3200, 0);
    }
    assert!(session.player_in_indoor_area(), "Allis hut is an int area");
    assert!(session.player_is_indoors());
    let indoor = weather_visual_state(&session);
    assert!(indoor.indoors);
    assert!(!indoor.snow_enabled);
    assert_eq!(indoor.snow_count, 0);
    assert!(!snow_options_for_session(&session).enabled);

    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.position = WorldPosition::new(20070, 4432, 0);
    }
    assert!(!session.player_in_indoor_area());
    let outdoor_again = weather_visual_state(&session);
    assert!(!outdoor_again.indoors);
    assert!(outdoor_again.snow_enabled);
    assert!(snow_options_for_session(&session).enabled);

    // Loading an interior level without running setup hooks (matching an
    // original save without a live-state sidecar) still suppresses legacy snow
    // because the level script clears weather in TempSetup.
    let toggles = ScriptToggles {
        enabled: true,
        run_global_setup: false,
        run_level_setup: false,
        poll_vigs: false,
        ..ScriptToggles::default()
    };
    let mut interior = GameSession::new(
        SessionConfig::new(&root)
            .with_seed(1)
            .with_script_toggles(toggles),
    )
    .expect("interior session");
    interior.load_map("tpalace").expect("load tpalace");
    assert!(interior.active_level_clears_weather());
    assert!(interior.presentation().weather.set_weather.is_none());
    let weather = weather_visual_state(&interior);
    assert!(weather.indoors);
    assert!(!weather.snow_enabled);
    assert_eq!(weather.snow_count, 0);
    assert!(!snow_options_for_session(&interior).enabled);
}
