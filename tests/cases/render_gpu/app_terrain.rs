use std::fs;

use crate::common::{
    Fixture, binary, png_dimensions, run_replay, session_with_demo, stderr, terrain_fixture,
    write_synthetic_palette,
};
use opensoulbringer::app::terrain::{
    CameraPreference, CameraSource, TerrainView, camera_from_save_section, select_camera,
};
use opensoulbringer::render3d::{capture_camera, default_camera};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer};
use opensoulbringer::save::{CameraSection, WriteOptions, write_save_files_to_dir};
use opensoulbringer::session::{GameSession, SessionConfig};

fn fallback_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    fixture
}

fn sample_save_camera() -> CameraSection {
    let mut tail = [0u8; 32];
    tail[0..4].copy_from_slice(&0.25f32.to_le_bytes());
    CameraSection {
        triples: [
            [20102.0, 6512.0, 1340.0],
            [0.0, 0.0, 0.0],
            [20102.0, 4464.0, 340.0],
            [0.0, 0.0, 0.0],
        ],
        tail,
    }
}

#[test]
fn camera_selection_prefers_usable_save_cam_and_falls_back_to_default() {
    let fixture = fallback_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let default = default_camera(world);
    let save = sample_save_camera();

    let parsed = camera_from_save_section(&save).expect("valid save camera");
    assert_eq!(parsed.eye, [20102.0, 6512.0, 1340.0]);
    assert_eq!(parsed.target, [20102.0, 4464.0, 340.0]);
    assert!((parsed.roll - 0.25).abs() < 1e-6);

    // Auto without a save camera uses the verified default new-level camera.
    let decision = select_camera(world, None, CameraPreference::Auto);
    assert_eq!(decision.source, CameraSource::Default);
    assert_eq!(decision.camera, default);

    // Auto with a usable save CAM uses its eye/target/roll.
    let decision = select_camera(world, Some(&save), CameraPreference::Auto);
    assert_eq!(decision.source, CameraSource::Save);
    assert_eq!(decision.camera, parsed);

    // Explicit default ignores the save CAM.
    let decision = select_camera(world, Some(&save), CameraPreference::Default);
    assert_eq!(decision.source, CameraSource::Default);
    assert_eq!(decision.camera, default);

    // Explicit save uses the save CAM when present.
    let decision = select_camera(world, Some(&save), CameraPreference::Save);
    assert_eq!(decision.source, CameraSource::Save);
    assert_eq!(decision.camera, parsed);

    // Explicit capture always selects the calibrated wave-2 parity camera.
    let decision = select_camera(world, Some(&save), CameraPreference::Capture);
    assert_eq!(decision.source, CameraSource::Capture);
    assert_eq!(decision.camera, capture_camera());

    // Zero/degenerate CAM sections are rejected and fall back.
    let zero = CameraSection::default();
    assert_eq!(camera_from_save_section(&zero), None);
    let decision = select_camera(world, Some(&zero), CameraPreference::Auto);
    assert_eq!(decision.source, CameraSource::Default);
    assert_eq!(decision.camera, default);
    let decision = select_camera(world, Some(&zero), CameraPreference::Save);
    assert_eq!(decision.source, CameraSource::DefaultNoSaveCamera);
    assert_eq!(decision.camera, default);
    let decision = select_camera(world, None, CameraPreference::Save);
    assert_eq!(decision.source, CameraSource::DefaultNoSaveCamera);
    assert_eq!(decision.camera, default);

    // Explicit follow builds from default camera geometry centered on the
    // world player start (pP_START center at 182,282, sampled height 311).
    let decision = select_camera(world, Some(&save), CameraPreference::Follow);
    assert_eq!(decision.source, CameraSource::Follow);
    assert_eq!(decision.camera.target, [182.0, 282.0, 311.0]);
    assert_eq!(decision.camera.eye, [182.0, 2330.0, 2359.0]);
    assert_eq!(decision.camera.roll, 0.0);
    assert_eq!(decision.camera.zoom, 640.0);

    // CLI parsing accepts save/default/capture/follow.
    assert_eq!(
        CameraPreference::parse_name("save"),
        Some(CameraPreference::Save)
    );
    assert_eq!(
        CameraPreference::parse_name("default"),
        Some(CameraPreference::Default)
    );
    assert_eq!(
        CameraPreference::parse_name("capture"),
        Some(CameraPreference::Capture)
    );
    assert_eq!(
        CameraPreference::parse_name("follow"),
        Some(CameraPreference::Follow)
    );
    assert_eq!(CameraPreference::parse_name("auto"), None);
    assert_eq!(CameraPreference::parse_name("nope"), None);
}

#[test]
fn loaded_session_exposes_save_camera_for_active_map_only() {
    let fixture = fallback_fixture();
    let session = session_with_demo(&fixture.root);
    let mut save = session.build_save_data(-1).expect("build synthetic save");
    save.main.camera = sample_save_camera();
    let save_dir = fixture.path("custom_camera_save");
    write_save_files_to_dir(&save_dir, &save, &WriteOptions::default())
        .expect("write synthetic save with camera");

    let mut loaded =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(0)).expect("fresh session");
    loaded.load_from_path(&save_dir).expect("load save");
    assert_eq!(loaded.loaded_camera_section(), Some(sample_save_camera()));

    // Loading another map through the session hides the old area's CAM.
    loaded.load_map("thard").expect("load other map");
    assert_eq!(loaded.loaded_camera_section(), None);
}

#[test]
fn terrain_view_prepares_reuses_renderer_and_draws_terrain_stats() {
    let fixture = terrain_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let (width, height) = (640u32, 480u32);
    let mut renderer = Renderer::new(&RenderConfig::headless(width, height)).expect("renderer");
    let mut view = TerrainView::prepare(
        &mut renderer,
        &fixture.root,
        world,
        None,
        CameraPreference::Auto,
    )
    .expect("terrain prepare");
    assert_eq!(view.camera(), default_camera(world));
    assert_eq!(view.camera_source(), CameraSource::Default);
    assert_eq!(view.size(), (width, height));
    assert!(
        view.stats().triangles_emitted > 0,
        "synthetic terrain should emit triangles"
    );
    // The synthetic fixture has no HUD assets or .ob models, so the view
    // degrades to terrain + snow and reports text-HUD fallback.
    assert!(!view.render3d_hud_enabled());
    assert!(!view.warnings().is_empty());

    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    view.draw_scene(&mut renderer, &session, None)
        .expect("draw scene");
    let frame = renderer.end_frame().expect("end frame");
    assert_eq!((frame.width(), frame.height()), (width, height));
    assert!(
        frame
            .pixels()
            .chunks_exact(4)
            .filter(|pixel| pixel[0..3] != [0, 0, 0])
            .count()
            > 100,
        "terrain scene must draw visible pixels"
    );

    view.release(&mut renderer);
}

#[test]
fn terrain_view_prepare_fails_cleanly_when_palette_or_pages_are_missing() {
    let fixture = fallback_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");

    let error = match TerrainView::prepare(
        &mut renderer,
        &fixture.root,
        world,
        None,
        CameraPreference::Auto,
    ) {
        Ok(_) => panic!("missing RPG.PAL should fail terrain preparation"),
        Err(error) => error,
    };
    assert!(
        error.contains("palette"),
        "expected palette failure, got: {error}"
    );

    write_synthetic_palette(&fixture);
    let error = match TerrainView::prepare(
        &mut renderer,
        &fixture.root,
        world,
        None,
        CameraPreference::Auto,
    ) {
        Ok(_) => panic!("missing tpage pages should fail terrain preparation"),
        Err(error) => error,
    };
    assert!(
        error.contains("texture page"),
        "expected texture page failure, got: {error}"
    );
}

#[test]
fn replay_terrain_frame_differs_from_orthographic_fallback() {
    let fixture = terrain_fixture();
    let terrain_dir = fixture.path("terrain");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "3",
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--frames-dir",
            terrain_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let err = stderr(&output);
    assert!(
        !err.contains("render3d terrain unavailable"),
        "terrain fixture should not fall back: {err}"
    );
    let terrain_frame = terrain_dir.join("frame_0.png");
    assert_eq!(png_dimensions(&terrain_frame), (640, 480));
    let terrain_bytes = fs::read(&terrain_frame).expect("terrain frame");

    // Remove the palette so the next run takes the legacy preview fallback.
    fs::remove_file(fixture.path("data/RPG.PAL")).expect("remove palette");
    let fallback_dir = fixture.path("fallback");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--seed",
            "3",
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--frames-dir",
            fallback_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let err = stderr(&output);
    assert!(
        err.contains("render3d terrain unavailable for map 'demo'")
            && err.contains("falling back to orthographic world preview"),
        "expected clear fallback warning, stderr: {err}"
    );
    let fallback_path = fallback_dir.join("frame_0.png");
    assert_eq!(png_dimensions(&fallback_path), (640, 480));
    let fallback_bytes = fs::read(&fallback_path).expect("fallback frame");
    assert_ne!(
        terrain_bytes, fallback_bytes,
        "terrain frame must differ from the old orthographic preview"
    );
}

#[test]
fn replay_camera_flags_select_views_and_save_fallback_smoke() {
    let fixture = terrain_fixture();

    // Explicit default camera works without a save and writes a zero-CAM bundle.
    let default_dir = fixture.path("default_camera");
    let save_dir = fixture.path("save_bundle");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--frames-dir",
            default_dir.to_str().unwrap(),
            "--camera",
            "default",
            "--save-on-exit",
            save_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let err = stderr(&output);
    assert!(!err.contains("no usable save CAM"), "stderr: {err}");
    let default_path = default_dir.join("frame_0.png");
    assert_eq!(png_dimensions(&default_path), (640, 480));
    let default_bytes = fs::read(&default_path).expect("default frame");

    // Capture and follow cameras render distinct views.
    for (camera, label) in [("capture", "capture_camera"), ("follow", "follow_camera")] {
        let dir = fixture.path(label);
        let output = run_replay(
            &fixture,
            &[
                "--map",
                "demo",
                "--ticks",
                "0",
                "--checkpoint-ticks",
                "0",
                "--frames-dir",
                dir.to_str().unwrap(),
                "--camera",
                camera,
            ],
        );
        assert!(output.status.success(), "stderr: {}", stderr(&output));
        let path = dir.join("frame_0.png");
        assert_eq!(png_dimensions(&path), (640, 480));
        assert_ne!(
            fs::read(&path).expect("camera frame"),
            default_bytes,
            "--camera {camera} must differ from --camera default"
        );
    }

    // Explicit --camera save with no usable CAM falls back with a clear warning.
    let save_fallback_dir = fixture.path("loaded_save_fallback");
    let output = run_replay(
        &fixture,
        &[
            "--load",
            save_dir.to_str().unwrap(),
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--frames-dir",
            save_fallback_dir.to_str().unwrap(),
            "--camera",
            "save",
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(
        stderr(&output).contains("no usable save CAM section is loaded; using default camera"),
        "stderr: {}",
        stderr(&output)
    );
    assert_eq!(
        fs::read(save_fallback_dir.join("frame_0.png")).expect("save fallback frame"),
        default_bytes
    );
}

#[test]
fn camera_flag_validation_is_clear() {
    let fixture = terrain_fixture();
    let output = run_replay(
        &fixture,
        &["--map", "demo", "--ticks", "0", "--camera", "bogus"],
    );
    assert_eq!(output.status.code(), Some(2));
    let err = stderr(&output);
    assert!(err.contains("invalid camera mode 'bogus'"), "stderr: {err}");
    assert!(
        err.contains("expected save, default, capture, or follow"),
        "stderr: {err}"
    );
}