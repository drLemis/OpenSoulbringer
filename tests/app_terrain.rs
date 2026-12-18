#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use common::Fixture;
use opensoulbringer::app::terrain::{
    CameraPreference, CameraSource, TerrainView, camera_from_save_section, select_camera,
};
use opensoulbringer::render3d::{
    FullFrameOptions, ShadeOptions, SnowOptions, capture_camera, default_camera,
    quantize_rgb565_buffer, render_full_frame,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::save::{CameraSection, WriteOptions, write_save_files_to_dir};
use opensoulbringer::session::{GameSession, SessionConfig};

fn write_synthetic_palette(fixture: &Fixture) {
    let mut palette = vec![0u8; 768];
    // Index 1 red, index 2 blue (6-bit components scaled by 4).
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 0, 63]);
    fixture.write("data/RPG.PAL", &palette);
}

fn write_synthetic_pages(fixture: &Fixture) {
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);
}

fn write_synthetic_terrain_assets(fixture: &Fixture) {
    write_synthetic_palette(fixture);
    write_synthetic_pages(fixture);
}

fn terrain_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_terrain_assets(&fixture);
    fixture
}

fn fallback_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    fixture
}

fn session_with_demo(root: &Path) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root)).expect("session");
    session.load_map("demo").expect("load demo map");
    session
}

fn binary() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command.env_remove("SOULBRINGER_GAME_DIR");
    command.env_remove("OPENSOULBRINGER_CONFIG");
    command.env_remove("OPENSOULBRINGER_ENGINE");
    command
}

fn run_replay(fixture: &Fixture, extra: &[&str]) -> Output {
    let config = fixture.path("config.toml");
    let root = fixture.root.clone();
    let mut command = binary();
    command
        .arg("replay")
        .arg("--config")
        .arg(&config)
        .arg("--data-root")
        .arg(&root);
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("run opensoulbringer replay")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn png_dimensions(path: &Path) -> (u32, u32) {
    let bytes = fs::read(path).expect("read png");
    assert!(bytes.len() >= 24, "short png");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    (width, height)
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
fn terrain_view_reuses_renderer_and_matches_render_full_frame_pixels() {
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
    let raw_frame = renderer.end_frame().expect("end frame");
    let quantized = quantize_rgb565_buffer(raw_frame.pixels());
    let actual =
        RgbaFrame::new(raw_frame.width(), raw_frame.height(), quantized).expect("quantized frame");

    let options = FullFrameOptions {
        width,
        height,
        shade: ShadeOptions::retail(),
        draw_objects: false,
        character: None,
        hud: None,
        snow: SnowOptions {
            tick: session.tick_count(),
            ..SnowOptions::default()
        },
        rgb565_output: true,
        ..FullFrameOptions::default()
    };
    let (expected, stats) =
        render_full_frame(&fixture.root, world, default_camera(world), &options)
            .expect("render3d full frame");
    assert_eq!(
        stats.terrain.triangles_emitted,
        view.stats().triangles_emitted
    );
    assert_eq!(
        actual.pixels(),
        expected.pixels(),
        "app wave-2 scene draw must match render3d render_full_frame pixels"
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
fn replay_terrain_frames_are_deterministic_and_differ_from_orthographic_fallback() {
    let fixture = terrain_fixture();
    let terrain_a = fixture.path("terrain_a");
    let terrain_b = fixture.path("terrain_b");
    let args_a = [
        "--map",
        "demo",
        "--seed",
        "3",
        "--ticks",
        "0",
        "--checkpoint-ticks",
        "0",
        "--frames-dir",
        terrain_a.to_str().unwrap(),
    ];
    let output = run_replay(&fixture, &args_a);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let err = stderr(&output);
    assert!(
        !err.contains("render3d terrain unavailable"),
        "terrain fixture should not fall back: {err}"
    );
    let args_b = [
        "--map",
        "demo",
        "--seed",
        "3",
        "--ticks",
        "0",
        "--checkpoint-ticks",
        "0",
        "--frames-dir",
        terrain_b.to_str().unwrap(),
    ];
    let output = run_replay(&fixture, &args_b);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let terrain_frame_a = terrain_a.join("frame_0.png");
    let terrain_frame_b = terrain_b.join("frame_0.png");
    assert_eq!(png_dimensions(&terrain_frame_a), (640, 480));
    let terrain_bytes = fs::read(&terrain_frame_a).expect("terrain frame");
    assert_eq!(
        terrain_bytes,
        fs::read(&terrain_frame_b).expect("second terrain frame"),
        "terrain replay frames must be byte-identical across runs"
    );

    // Remove the palette so the next run takes the legacy preview fallback.
    fs::remove_file(fixture.path("data/RPG.PAL")).expect("remove palette");
    let fallback_dir = fixture.path("fallback");
    let args_fallback = [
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
    ];
    let output = run_replay(&fixture, &args_fallback);
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let err = stderr(&output);
    assert!(
        err.contains("render3d terrain unavailable for map 'demo'")
            && err.contains("falling back to orthographic world preview"),
        "expected clear fallback warning, stderr: {err}"
    );
    let fallback_bytes = fs::read(fallback_dir.join("frame_0.png")).expect("fallback frame");
    assert_eq!(
        png_dimensions(&fallback_dir.join("frame_0.png")),
        (640, 480)
    );
    assert_ne!(
        terrain_bytes, fallback_bytes,
        "terrain frame must differ from the old orthographic preview"
    );
}

#[test]
fn replay_camera_flag_default_and_explicit_save_fallback_are_deterministic() {
    let fixture = terrain_fixture();

    // Explicit default camera works without a save.
    let default_dir = fixture.path("default_camera");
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
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert!(!stderr(&output).contains("no usable save CAM"));
    assert_eq!(png_dimensions(&default_dir.join("frame_0.png")), (640, 480));

    // Explicit capture camera is accepted and renders a different view.
    let capture_dir = fixture.path("capture_camera");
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
            capture_dir.to_str().unwrap(),
            "--camera",
            "capture",
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(png_dimensions(&capture_dir.join("frame_0.png")), (640, 480));
    assert_ne!(
        fs::read(capture_dir.join("frame_0.png")).expect("capture frame"),
        fs::read(default_dir.join("frame_0.png")).expect("default frame"),
        "--camera capture must differ from --camera default"
    );

    // Save a synthetic bundle (its CAM section is all zeros), then load it.
    let save_dir = fixture.path("save_bundle");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--ticks",
            "0",
            "--save-on-exit",
            save_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    // Auto camera on load (no usable CAM) falls back silently to default.
    let auto_dir = fixture.path("loaded_auto");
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
            auto_dir.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let loaded_default = fs::read(auto_dir.join("frame_0.png")).expect("loaded default frame");
    assert_eq!(
        loaded_default,
        fs::read(default_dir.join("frame_0.png")).unwrap()
    );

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
        loaded_default
    );
}

#[test]
fn camera_flag_help_and_validation() {
    let output = binary().arg("--help").output().expect("run help");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--camera <save|default|capture|follow>"),
        "stdout: {stdout}"
    );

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

    let output = binary()
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--headless")
        .arg("--map")
        .arg("demo")
        .arg("--camera")
        .arg("nope")
        .output()
        .expect("run play");
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("invalid camera mode 'nope'"));
}
