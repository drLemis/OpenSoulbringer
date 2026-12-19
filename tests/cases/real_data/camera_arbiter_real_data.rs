//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.

use crate::common::{Fixture, render_scene, session_with_demo, write_synthetic_terrain_assets};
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
use std::path::Path;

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

    for tick in 0..=2000u64 {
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
        finished_tick.is_some_and(|tick| tick <= 1900),
        "ErivFerryVig did not finish: finished_tick={finished_tick:?} errors={:?}",
        session.script_errors()
    );
    assert_eq!(session.script_errors(), &[]);
    assert_eq!(cut_names, vec!["pos100", "jetty04", "chat", "p 90"]);
    assert_eq!(pan_names, vec!["chat"]);
    assert_eq!(cut_renders, 4);
    assert!(pan_final_checked);
    // Source scripted MoveC walk speed is 2000 units/s: the ~4872-unit walk
    // to pP_END spans ~25 ticks, while the shorter moves complete faster.
    assert!(
        max_character_wait >= 12 && max_character_wait <= 60,
        "UUComplete Character waits must follow source scripted walk pacing, max={max_character_wait}"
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
