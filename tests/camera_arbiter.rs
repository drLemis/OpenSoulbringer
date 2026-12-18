#[path = "world_common.rs"]
mod common;

use std::path::Path;

use common::Fixture;
use opensoulbringer::app::camera::{
    CameraArbiter, GammaControl, PLAYER_ZOOM_FACTOR, cam_presets_from_world, camera_movement_basis,
    camera_relative_movement, movement_in_basis, script_camera_active,
};
use opensoulbringer::app::terrain::{
    CameraDecision, CameraPreference, CameraSource, TerrainView, select_camera,
};
use opensoulbringer::render3d::{Camera, default_camera, quantize_rgb565_buffer};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::save::CameraSection;
use opensoulbringer::session::{GameSession, PendingWaitSnapshot, SessionConfig};

const TEST_CAM_DAT: &str = "640,640,1400,640,640,100,pos01\r\n900,900,1500,900,900,100,pos02\r\n";

fn write_synthetic_terrain_assets(fixture: &Fixture) {
    let mut palette = vec![0u8; 768];
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 0, 63]);
    fixture.write("data/RPG.PAL", &palette);
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);
}

fn camera_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_terrain_assets(&fixture);
    fixture.write_text("levels/demo/cam.dat", TEST_CAM_DAT);
    fixture
}

fn session_with_demo(root: &Path) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root)).expect("session");
    session.load_map("demo").expect("load demo map");
    session
}

fn arbiter_for(session: &GameSession, preference: CameraPreference) -> CameraArbiter {
    let world = session.map().expect("world");
    CameraArbiter::new(world, None, preference, cam_presets_from_world(world))
}

fn resolve(session: &GameSession, arbiter: &mut CameraArbiter) -> CameraDecision {
    let world = session.map().expect("world");
    arbiter.resolve(world, &session)
}

fn preset(session: &GameSession, name: &str) -> Camera {
    let world = session.map().expect("world");
    cam_presets_from_world(world)
        .into_iter()
        .find(|(preset_name, _)| preset_name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("missing preset {name}"))
        .1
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

fn assert_camera_close(actual: Camera, expected: Camera) {
    for (a, e) in actual.eye.iter().zip(expected.eye.iter()) {
        assert!(
            (a - e).abs() < 0.05,
            "eye {:?} != {:?}",
            actual.eye,
            expected.eye
        );
    }
    for (a, e) in actual.target.iter().zip(expected.target.iter()) {
        assert!(
            (a - e).abs() < 0.05,
            "target {:?} != {:?}",
            actual.target,
            expected.target
        );
    }
    assert!((actual.roll - expected.roll).abs() < 1e-4);
    assert!((actual.zoom - expected.zoom).abs() < 1e-4);
    assert!((actual.yaw - expected.yaw).abs() < 1e-4);
    assert!((actual.pitch - expected.pitch).abs() < 1e-4);
}

#[test]
fn synthetic_script_cut_pan_centre_modes_and_camera_complete() {
    let fixture = camera_fixture();
    let mut session = session_with_demo(&fixture.root);
    let pos01 = preset(&session, "pos01");
    let pos02 = preset(&session, "pos02");
    let mut arbiter = arbiter_for(&session, CameraPreference::Follow);

    let initial = resolve(&session, &mut arbiter);
    assert_eq!(initial.source, CameraSource::Follow);
    assert!(!script_camera_active(&session.presentation().camera));

    // CamCut selects the cam.dat preset immediately.
    session
        .execute_action("CamCut", &["pos01"])
        .expect("CamCut pos01");
    let cut = resolve(&session, &mut arbiter);
    assert_eq!(cut.source, CameraSource::Script);
    assert_eq!(cut.camera, pos01);

    // CamPan interpolates over the move constant ticks and UUCameraComplete
    // waits for the same completion boundary.
    session
        .execute_action("SetCamMoveConstant", &["3"])
        .expect("SetCamMoveConstant");
    session
        .execute_action("CamPan", &["pos02"])
        .expect("CamPan pos02");
    session
        .execute_action("UUCameraComplete", &[])
        .expect("UUCameraComplete");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Camera)
    );
    assert!(session.presentation().camera.moving);
    assert_eq!(session.presentation().camera.move_remaining_ticks, 3);

    let start = resolve(&session, &mut arbiter);
    assert_eq!(start.source, CameraSource::Script);
    assert_eq!(start.camera, pos01);

    session.tick();
    let first = resolve(&session, &mut arbiter);
    assert_eq!(session.presentation().camera.move_remaining_ticks, 2);
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Camera)
    );
    assert!(first.camera.eye[0] > pos01.eye[0] && first.camera.eye[0] < pos02.eye[0]);
    assert!(
        (first.camera.eye[0] - (pos01.eye[0] + (pos02.eye[0] - pos01.eye[0]) / 3.0)).abs() < 0.1
    );

    session.tick();
    let second = resolve(&session, &mut arbiter);
    assert!(
        (second.camera.eye[0] - (pos01.eye[0] + (pos02.eye[0] - pos01.eye[0]) * 2.0 / 3.0)).abs()
            < 0.1
    );

    session.tick();
    assert!(!session.presentation().camera.moving);
    assert_eq!(
        session.presentation().camera.current_preset.as_deref(),
        Some("pos02")
    );
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    let completed = resolve(&session, &mut arbiter);
    assert_eq!(completed.source, CameraSource::Script);
    assert_eq!(completed.camera, pos02);

    // CamCut P with an angle follows the player with locked yaw.
    session
        .execute_action("CamCut", &["p", "90"])
        .expect("CamCut p 90");
    let player_cut = resolve(&session, &mut arbiter).camera;
    let (player_position, expected_player) = {
        let world = session.map().expect("world");
        let player = session
            .entities()
            .find_character_by_name("P")
            .expect("player P")
            .position;
        let expected = [
            f32::from(player.x),
            f32::from(player.y),
            world
                .height_at(i32::from(player.x), i32::from(player.y))
                .map(|height| height as f32)
                .unwrap_or(player.z as f32),
        ];
        (player, expected)
    };
    assert!((player_cut.target[0] - f32::from(player_position.x)).abs() < 1.0);
    assert!((player_cut.target[1] - f32::from(player_position.y)).abs() < 1.0);
    assert!((player_cut.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

    // CamCentre recenters a preset on the named player while preserving the
    // eye-target offset.
    session
        .execute_action("CamCut", &["pos01"])
        .expect("CamCut pos01 again");
    session
        .execute_action("CamCentre", &["P"])
        .expect("CamCentre P");
    let centred = resolve(&session, &mut arbiter).camera;
    assert_eq!(
        session.presentation().camera.centre_target.as_deref(),
        Some("P")
    );
    for idx in 0..3 {
        assert!((centred.target[idx] - expected_player[idx]).abs() < 0.1);
        assert!(
            ((centred.eye[idx] - centred.target[idx]) - (pos01.eye[idx] - pos01.target[idx])).abs()
                < 0.1
        );
    }

    // NormalCam returns to follow, FreeCam latches the pose, CamNLock locks yaw.
    session.execute_action("NormalCam", &[]).expect("NormalCam");
    let follow = resolve(&session, &mut arbiter);
    assert_eq!(follow.source, CameraSource::Follow);
    assert!(!script_camera_active(&session.presentation().camera));

    session.execute_action("FreeCam", &[]).expect("FreeCam");
    let free_before = resolve(&session, &mut arbiter);
    assert_eq!(free_before.source, CameraSource::Script);
    assert!(session.move_player(0, 96));
    let free_after = resolve(&session, &mut arbiter);
    assert_eq!(free_after.camera, free_before.camera);

    session
        .execute_action("NormalCam", &[])
        .expect("NormalCam again");
    let follow_moved = resolve(&session, &mut arbiter);
    assert_eq!(follow_moved.source, CameraSource::Follow);
    assert_ne!(follow_moved.camera.target, free_before.camera.target);

    session
        .execute_action("CamNLock", &["90"])
        .expect("CamNLock 90");
    let locked = resolve(&session, &mut arbiter);
    assert_eq!(locked.source, CameraSource::Script);
    assert!((locked.camera.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    assert_eq!(session.presentation().camera.mode.as_str(), "locked");
}

#[test]
fn static_camera_preferences_ignore_script_camera_and_controls() {
    let fixture = camera_fixture();
    let mut session = session_with_demo(&fixture.root);

    for preference in [
        CameraPreference::Capture,
        CameraPreference::Default,
        CameraPreference::Auto,
    ] {
        let expected_initial = {
            let world = session.map().expect("world");
            select_camera(world, None, preference)
        };
        let mut arbiter = arbiter_for(&session, preference);
        let initial = resolve(&session, &mut arbiter);
        assert_eq!(
            initial, expected_initial,
            "initial selection for {preference:?}"
        );

        session
            .execute_action("CamCut", &["pos01"])
            .expect("CamCut");
        session
            .execute_action("CamPan", &["pos02"])
            .expect("CamPan");
        session
            .execute_action("CamCentre", &["P"])
            .expect("CamCentre");
        session.execute_action("FreeCam", &[]).expect("FreeCam");
        session
            .execute_action("CamNLock", &["45"])
            .expect("CamNLock");
        arbiter.add_yaw(0.5);
        arbiter.add_pitch(-0.25);
        arbiter.set_zoom_held(true);
        let static_pose = resolve(&session, &mut arbiter);
        assert_eq!(
            static_pose, initial,
            "script/controls must not alter static {preference:?}"
        );
        assert!(!arbiter.is_dynamic());

        session.execute_action("NormalCam", &[]).expect("NormalCam");
    }

    let save = sample_save_camera();
    let mut save_arbiter = {
        let world = session.map().expect("world");
        CameraArbiter::new(
            world,
            Some(&save),
            CameraPreference::Save,
            cam_presets_from_world(world),
        )
    };
    let save_initial = resolve(&session, &mut save_arbiter);
    assert_eq!(save_initial.source, CameraSource::Save);
    session
        .execute_action("CamCut", &["pos01"])
        .expect("CamCut");
    save_arbiter.add_yaw(1.0);
    assert_eq!(resolve(&session, &mut save_arbiter), save_initial);

    let fallback = {
        let world = session.map().expect("world");
        CameraArbiter::new(
            world,
            Some(&CameraSection::default()),
            CameraPreference::Save,
            cam_presets_from_world(world),
        )
    };
    let decision = fallback.decision();
    let world = session.map().expect("world");
    assert_eq!(decision.source, CameraSource::DefaultNoSaveCamera);
    assert_eq!(decision.camera, default_camera(world));
}

#[test]
fn player_camera_controls_change_dynamic_view_only() {
    let fixture = camera_fixture();
    let session = session_with_demo(&fixture.root);
    let mut arbiter = arbiter_for(&session, CameraPreference::Follow);
    let base = resolve(&session, &mut arbiter);
    assert_eq!(base.source, CameraSource::Follow);

    arbiter.add_yaw(0.5);
    arbiter.add_pitch(-0.25);
    arbiter.set_zoom_held(true);
    let controlled = resolve(&session, &mut arbiter);
    assert!((controlled.camera.yaw - 0.5).abs() < 1e-5);
    assert!((controlled.camera.pitch + 0.25).abs() < 1e-5);
    assert!(
        (controlled.camera.zoom - base.camera.zoom * PLAYER_ZOOM_FACTOR).abs() < 1e-3,
        "zoom {} base {}",
        controlled.camera.zoom,
        base.camera.zoom
    );
    assert!(controlled.camera.eye != base.camera.eye || controlled.camera.yaw != base.camera.yaw);

    arbiter.clear_zoom();
    arbiter.reset_controls();
    let neutral = resolve(&session, &mut arbiter);
    assert_eq!(neutral, base);

    // Numpad 2 behind a character facing +X places the camera at -X relative
    // to the target; Numpad 8 front places it at +X.
    arbiter.set_camera_behind(0.0);
    let behind = resolve(&session, &mut arbiter).camera.rotated();
    assert!((behind.eye[0] - behind.target[0] + 2048.0).abs() < 0.1);
    arbiter.set_camera_front(0.0);
    let front = resolve(&session, &mut arbiter).camera.rotated();
    assert!((front.eye[0] - front.target[0] - 2048.0).abs() < 0.1);

    // Static capture ignores the same controls.
    let mut capture = arbiter_for(&session, CameraPreference::Capture);
    let capture_before = resolve(&session, &mut capture);
    capture.add_yaw(1.0);
    capture.set_camera_behind(0.0);
    capture.set_zoom_held(true);
    assert_eq!(resolve(&session, &mut capture), capture_before);
}

#[test]
fn movement_uses_follow_and_script_camera_orientation() {
    let fixture = camera_fixture();
    let mut session = session_with_demo(&fixture.root);
    let mut arbiter = arbiter_for(&session, CameraPreference::Follow);
    let forward_input = (0.0, -1.0);
    let assert_direction = |actual: (f32, f32), expected: (f32, f32)| {
        assert!(
            (actual.0 - expected.0).abs() < 1e-4 && (actual.1 - expected.1).abs() < 1e-4,
            "direction {actual:?} != {expected:?}"
        );
    };

    let base = resolve(&session, &mut arbiter).camera;
    assert_direction(camera_relative_movement(forward_input, base), (0.0, -1.0));

    arbiter.add_yaw(std::f32::consts::FRAC_PI_2);
    let turned = resolve(&session, &mut arbiter).camera;
    assert_direction(camera_relative_movement(forward_input, turned), (1.0, 0.0));
    // The same basis helper handles raw held input before fixed-step rounding.
    let (world_x, world_y) = movement_in_basis(forward_input, camera_movement_basis(turned));
    assert_direction((world_x, world_y), (1.0, 0.0));

    // A script camera cut keeps player yaw controls and uses the resulting pose.
    arbiter.reset_controls();
    session
        .execute_action("CamCut", &["p", "180"])
        .expect("CamCut p 180");
    let cut = resolve(&session, &mut arbiter);
    assert_eq!(cut.source, CameraSource::Script);
    assert_direction(
        camera_relative_movement(forward_input, cut.camera),
        (0.0, 1.0),
    );

    // Static camera preferences stay on the fixed world-axis movement fallback.
    let capture = arbiter_for(&session, CameraPreference::Capture);
    assert!(!capture.is_dynamic());
}

fn render_scene(renderer: &mut Renderer, view: &mut TerrainView, session: &GameSession) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    view.draw_scene(renderer, session, None)
        .expect("draw scene");
    let frame = renderer.end_frame().expect("end frame");
    let quantized = quantize_rgb565_buffer(frame.pixels());
    RgbaFrame::new(frame.width(), frame.height(), quantized)
        .expect("quantized frame")
        .pixels()
        .to_vec()
}

fn render_with_decision(
    renderer: &mut Renderer,
    view: &mut TerrainView,
    session: &GameSession,
    decision: CameraDecision,
) -> Vec<u8> {
    let world = session.map().expect("world");
    let _ = view.apply_camera(renderer, world, decision.camera, decision.source);
    render_scene(renderer, view, session)
}

#[test]
fn terrain_view_applies_script_camera_and_returns_to_follow() {
    let fixture = camera_fixture();
    let mut session = session_with_demo(&fixture.root);
    let pos01 = preset(&session, "pos01");
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = {
        let world = session.map().expect("world");
        TerrainView::prepare_following(&mut renderer, &fixture.root, world, &session)
            .expect("follow prepare")
    };
    let mut arbiter = arbiter_for(&session, CameraPreference::Follow);

    let follow_frame = render_scene(&mut renderer, &mut view, &session);
    let initial = resolve(&session, &mut arbiter);
    assert_eq!(initial.source, CameraSource::Follow);

    session
        .execute_action("CamCut", &["pos01"])
        .expect("CamCut pos01");
    let cut = resolve(&session, &mut arbiter);
    assert_eq!(cut.source, CameraSource::Script);
    {
        let world = session.map().expect("world");
        assert!(
            view.apply_camera(&mut renderer, world, cut.camera, cut.source),
            "script cut must rebuild the mesh"
        );
    }
    assert_eq!(view.camera_source(), CameraSource::Script);
    assert_eq!(view.camera(), pos01);
    let script_frame = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        follow_frame, script_frame,
        "script cut must change the rendered scene"
    );

    session.execute_action("NormalCam", &[]).expect("NormalCam");
    let follow = resolve(&session, &mut arbiter);
    assert_eq!(follow.source, CameraSource::Follow);
    {
        let world = session.map().expect("world");
        assert!(view.apply_camera(&mut renderer, world, follow.camera, follow.source));
    }
    assert_eq!(view.camera_source(), CameraSource::Follow);
    let returned_frame = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        follow_frame, returned_frame,
        "returning to follow should restore the original follow scene"
    );
    view.release(&mut renderer);
}

#[test]
fn gamma_control_round_trips_through_neutral() {
    let mut gamma = GammaControl::default();
    assert_eq!(gamma.label(), "Gamma 1.0");
    assert!((gamma.adjust(-1) - 0.9).abs() < 1e-5);
    assert!((gamma.adjust(1) - 1.0).abs() < 1e-5);
    assert!((gamma.adjust(20) - 1.8).abs() < 1e-5);
    assert!((gamma.adjust(-100) - 0.6).abs() < 1e-5);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_eriv_cam_dat_cut_pan_and_camera_complete() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let mut session =
        GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("real session");
    session.load_map("eriv").expect("load eriv");
    let pos100 = preset(&session, "pos100");
    let chat = preset(&session, "chat");
    let mut arbiter = arbiter_for(&session, CameraPreference::Follow);

    let initial = resolve(&session, &mut arbiter);
    assert_eq!(initial.source, CameraSource::Follow);

    session
        .execute_action("CamCut", &["POS100"])
        .expect("CamCut POS100");
    let cut = resolve(&session, &mut arbiter);
    assert_eq!(cut.source, CameraSource::Script);
    assert_camera_close(cut.camera, pos100);

    session
        .execute_action("SetCamMoveConstant", &["4"])
        .expect("SetCamMoveConstant");
    session
        .execute_action("CamPan", &["chat"])
        .expect("CamPan chat");
    session
        .execute_action("UUCameraComplete", &[])
        .expect("UUCameraComplete");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Camera)
    );
    assert_eq!(resolve(&session, &mut arbiter).camera, pos100);

    let mut midpoints = Vec::new();
    for _ in 0..4 {
        session.tick();
        if session.presentation().camera.moving {
            midpoints.push(resolve(&session, &mut arbiter).camera);
        }
    }
    assert_eq!(midpoints.len(), 3);
    let low = pos100.eye[0].min(chat.eye[0]);
    let high = pos100.eye[0].max(chat.eye[0]);
    assert!(midpoints[0].eye[0] > low && midpoints[0].eye[0] < high);
    assert!(!session.presentation().camera.moving);
    assert_ne!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Camera)
    );
    let completed = resolve(&session, &mut arbiter);
    assert_eq!(completed.source, CameraSource::Script);
    assert_camera_close(completed.camera, chat);

    session
        .execute_action("CamCut", &["p", "90"])
        .expect("CamCut p 90");
    let player = resolve(&session, &mut arbiter).camera;
    let player_position = session
        .entities()
        .find_character_by_name("P")
        .expect("player P")
        .position;
    assert!((player.target[0] - f32::from(player_position.x)).abs() < 1.0);
    assert!((player.target[1] - f32::from(player_position.y)).abs() < 1.0);
    assert!((player.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

    session
        .execute_action("CamCentre", &["P"])
        .expect("CamCentre");
    let centred = resolve(&session, &mut arbiter);
    assert_eq!(centred.source, CameraSource::Script);

    session.execute_action("NormalCam", &[]).expect("NormalCam");
    let follow = resolve(&session, &mut arbiter);
    assert_eq!(follow.source, CameraSource::Follow);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_eriv_ferry_cutscene_camera_cuts_pans_and_captures() {
    use std::collections::BTreeSet;

    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let mut session =
        GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("real session");
    session.load_map("eriv").expect("load eriv");
    let points: Vec<(String, (i32, i32))> = session
        .map()
        .expect("world")
        .text()
        .spos
        .iter()
        .map(|point| {
            (
                point.id.to_ascii_lowercase(),
                (
                    point.x + i32::from(point.size_a) / 2,
                    point.y + i32::from(point.size_b) / 2,
                ),
            )
        })
        .collect();
    let point = |name: &str| {
        points
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, position)| *position)
            .unwrap_or_else(|| panic!("missing spos point {name}"))
    };
    let p_point = point("pp_point");
    let p_talk = point("pp_talk");
    let p_end = point("pp_end");
    let allis_jump = point("pallis_jump");
    let allis_talk = point("pallis_talk");

    let pos100 = preset(&session, "pos100");
    let jetty04 = preset(&session, "jetty04");
    let chat = preset(&session, "chat");
    let mut arbiter = arbiter_for(&session, CameraPreference::Follow);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = {
        let world = session.map().expect("world");
        TerrainView::prepare_following(&mut renderer, &root, world, &session)
            .expect("follow terrain")
    };

    let mut last_cut_count = 0u64;
    let mut last_pan_count = 0u64;
    let mut cut_names = Vec::new();
    let mut pan_names = Vec::new();
    let mut pan_poses = Vec::new();
    let mut pan_frames = Vec::new();
    let mut pan_final_checked = false;
    let mut previous_decision = resolve(&session, &mut arbiter);
    let mut cut_renders = 0usize;
    let mut p_capture_indices = BTreeSet::new();
    let mut allis_capture_indices = BTreeSet::new();
    let mut p_capture_frame0 = None;
    let mut p_capture_frame5 = None;
    let mut allis_capture_frame0 = None;
    let mut allis_capture_frame5 = None;
    let mut character_wait_run = 0usize;
    let mut max_character_wait = 0usize;
    let mut seen = [false; 5];
    let mut finished_tick = None;

    for tick in 0..=1700u64 {
        let decision = arbiter.resolve(session.map().expect("world"), &session);
        let camera = session.presentation().camera.clone();
        let waiting = session.game_snapshot().scripts.pending_wait;
        if matches!(waiting, Some(PendingWaitSnapshot::Character { .. })) {
            character_wait_run += 1;
            max_character_wait = max_character_wait.max(character_wait_run);
        } else {
            character_wait_run = 0;
        }

        if camera.cut_count != last_cut_count {
            last_cut_count = camera.cut_count;
            let lower = camera
                .last_cut_args
                .iter()
                .map(|token| token.to_ascii_lowercase())
                .collect::<Vec<_>>();
            let joined = lower.join(" ");
            cut_names.push(joined.clone());
            assert_eq!(decision.source, CameraSource::Script);
            match joined.as_str() {
                "pos100" => assert_camera_close(decision.camera, pos100),
                "jetty04" => assert_camera_close(decision.camera, jetty04),
                "chat" => assert_camera_close(decision.camera, chat),
                "p 90" => {
                    let player = session
                        .entities()
                        .find_character_by_name("P")
                        .expect("P")
                        .position;
                    assert!((decision.camera.target[0] - f32::from(player.x)).abs() < 1.0);
                    assert!((decision.camera.target[1] - f32::from(player.y)).abs() < 1.0);
                    assert!((decision.camera.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
                }
                other => panic!("unexpected camera cut {other}"),
            }
            let old_frame =
                render_with_decision(&mut renderer, &mut view, &session, previous_decision);
            let new_frame = render_with_decision(&mut renderer, &mut view, &session, decision);
            assert_ne!(
                old_frame, new_frame,
                "camera cut {joined} must change the rendered cutscene frame"
            );
            cut_renders += 1;
        }
        if camera.pan_count != last_pan_count {
            last_pan_count = camera.pan_count;
            pan_names.push(
                camera
                    .last_pan_args
                    .iter()
                    .map(|token| token.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        if camera.moving && camera.pan_count > 0 {
            pan_poses.push(decision.camera.eye);
            pan_frames.push(render_with_decision(
                &mut renderer,
                &mut view,
                &session,
                decision,
            ));
        }
        if !camera.moving
            && camera.pan_count > 0
            && camera.current_preset.as_deref() == Some("chat")
            && !pan_final_checked
        {
            assert_camera_close(decision.camera, chat);
            pan_final_checked = true;
        }

        if let Some(animation) = session.character_animation("P") {
            if animation.kind == opensoulbringer::animation::AnimationClipKind::Capture
                && animation.pose.as_deref() == Some("cM_POINT")
            {
                p_capture_indices.insert(animation.frame_index);
                if animation.frame_index == 0 {
                    p_capture_frame0 = Some(render_with_decision(
                        &mut renderer,
                        &mut view,
                        &session,
                        decision,
                    ));
                } else if animation.frame_index == 5 {
                    p_capture_frame5 = Some(render_with_decision(
                        &mut renderer,
                        &mut view,
                        &session,
                        decision,
                    ));
                }
            }
        }
        if let Some(animation) = session.character_animation("ALLIS") {
            if animation.kind == opensoulbringer::animation::AnimationClipKind::Capture
                && animation.pose.as_deref() == Some("cM_TALK_AGREE1")
            {
                allis_capture_indices.insert(animation.frame_index);
                if animation.frame_index == 0 {
                    allis_capture_frame0 = Some(render_with_decision(
                        &mut renderer,
                        &mut view,
                        &session,
                        decision,
                    ));
                } else if animation.frame_index == 5 {
                    allis_capture_frame5 = Some(render_with_decision(
                        &mut renderer,
                        &mut view,
                        &session,
                        decision,
                    ));
                }
            }
        }

        let p = session
            .entities()
            .find_character_by_name("P")
            .map(|character| {
                (
                    i32::from(character.position.x),
                    i32::from(character.position.y),
                )
            });
        let allis = session
            .entities()
            .find_character_by_name("ALLIS")
            .map(|character| {
                (
                    i32::from(character.position.x),
                    i32::from(character.position.y),
                )
            });
        let near = |actual: Option<(i32, i32)>, target: (i32, i32)| -> bool {
            actual.is_some_and(|(x, y)| {
                let dx = x - target.0;
                let dy = y - target.1;
                dx * dx + dy * dy <= 80 * 80
            })
        };
        seen[0] |= near(p, p_point);
        seen[1] |= near(allis, allis_jump);
        seen[2] |= near(p, p_talk);
        seen[3] |= near(allis, allis_talk);
        seen[4] |= near(p, p_end);

        let snapshot = session.game_snapshot();
        if tick > 100
            && snapshot.scripts.pending_job.is_none()
            && session.flag("gd_played_intro").is_some()
        {
            finished_tick = Some(tick);
            break;
        }
        previous_decision = decision;
        session.tick();
    }

    assert!(
        finished_tick.is_some_and(|tick| tick <= 1650),
        "ErivFerryVig did not finish: finished_tick={finished_tick:?} errors={:?}",
        session.script_errors()
    );
    assert_eq!(session.script_errors(), &[]);
    assert_eq!(cut_names, vec!["pos100", "jetty04", "chat", "p 90"]);
    assert_eq!(pan_names, vec!["chat"]);
    assert_eq!(cut_renders, 4);
    assert!(pan_final_checked);
    assert!(
        max_character_wait >= 2 && max_character_wait <= 30,
        "UUComplete Character waits must finish promptly, max={max_character_wait}"
    );
    assert_eq!(seen, [true; 5], "missing cutscene movement milestones");
    assert_eq!(p_capture_indices, (0..=9).collect());
    assert_eq!(allis_capture_indices, (0..=9).collect());
    assert_ne!(
        p_capture_frame0.as_ref().expect("P capture frame 0"),
        p_capture_frame5.as_ref().expect("P capture frame 5"),
        "P capture gesture must animate in rendered frames"
    );
    assert_ne!(
        allis_capture_frame0
            .as_ref()
            .expect("ALLIS capture frame 0"),
        allis_capture_frame5
            .as_ref()
            .expect("ALLIS capture frame 5"),
        "ALLIS capture gesture must animate in rendered frames"
    );
    assert!(
        pan_poses.len() >= 4,
        "camera pan must resolve across multiple ticks: {}",
        pan_poses.len()
    );
    for pair in pan_poses.windows(2) {
        assert!(
            (pair[0][0] - pair[1][0]).abs() > 1.0 || (pair[0][1] - pair[1][1]).abs() > 1.0,
            "camera pan poses must interpolate: {pair:?}"
        );
    }
    for pair in pan_frames.windows(2) {
        assert_ne!(pair[0], pair[1], "camera pan frames must animate");
    }
    assert!(
        session
            .presentation()
            .teleports
            .moves
            .iter()
            .any(|record| record.character.eq_ignore_ascii_case("ALLIS")
                && record.posid.eq_ignore_ascii_case("pALLIS_IN_HUT"))
    );
    view.release(&mut renderer);
}
