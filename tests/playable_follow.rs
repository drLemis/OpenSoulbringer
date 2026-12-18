#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use common::Fixture;
use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::app::cli::PlayArgs;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::screens::{ScreenInput, screen_input_for_actions};
use opensoulbringer::app::terrain::{
    CameraPreference, CameraSource, CharacterProfileIndex, FOLLOW_CHARACTER_ELEVATION, TerrainView,
    follow_camera, follow_camera_for_position, follow_position_for_session, project_world_position,
    resolve_profile_for_character, select_camera,
};
use opensoulbringer::combat::{AttackPhase, CombatEvent};
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::render3d::{
    CharacterAnimationPose, CharacterPages, CharacterProfile, CharacterSkeleton, Projection,
    ScreenMapping, compose_character_sprites_animated, default_camera, quantize_rgb565_buffer,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{
    GameSession, PLAYER_ATTACK_RANGE, PLAYER_INTERACT_RANGE, PlayerAttackOutcome,
    PlayerInteractOutcome, SessionConfig,
};
use winit::keyboard::KeyCode;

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

fn terrain_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_terrain_assets(&fixture);
    fixture
}

fn session_with_demo(root: &Path) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root)).expect("session");
    session.load_map("demo").expect("load demo map");
    session
}

fn spawn_character(
    session: &mut GameSession,
    name: &str,
    x: u16,
    y: u16,
    hp: i16,
    max_hp: i16,
) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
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

#[test]
fn play_args_default_to_follow_while_replay_auto_stays_default() {
    assert_eq!(PlayArgs::default().camera, CameraPreference::Follow);
    let fixture = terrain_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    assert_eq!(
        select_camera(world, None, CameraPreference::Follow).source,
        CameraSource::Follow
    );
    assert_eq!(
        select_camera(world, None, CameraPreference::Auto).source,
        CameraSource::Default
    );
    assert_eq!(
        select_camera(world, None, CameraPreference::Auto).camera,
        default_camera(world)
    );
}

#[test]
fn follow_camera_preserves_default_geometry_and_clamps_to_map() {
    let fixture = terrain_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let base = default_camera(world).with_roll(0.25).with_zoom(512.0);
    let camera = follow_camera(base, [300.0, 400.0, 250.0]);
    assert_eq!(camera.target, [300.0, 400.0, 250.0]);
    assert_eq!(camera.eye, [300.0, 2448.0, 2298.0]);
    assert_eq!(camera.roll, base.roll);
    assert_eq!(camera.zoom, base.zoom);
    assert_eq!(
        camera.eye[0] - camera.target[0],
        base.eye[0] - base.target[0]
    );
    assert_eq!(
        camera.eye[1] - camera.target[1],
        base.eye[1] - base.target[1]
    );
    assert_eq!(
        camera.eye[2] - camera.target[2],
        base.eye[2] - base.target[2]
    );

    // Non-finite player components fall back to the base target component.
    let fallback = follow_camera(base, [f32::NAN, 400.0, f32::INFINITY]);
    assert_eq!(fallback.target, [base.target[0], 400.0, base.target[2]]);

    // Clamp xy to the map world rectangle [0, width*256] x [0, height*256].
    let clamped = follow_camera_for_position(base, world, [9999.0, -50.0, 123.0]);
    assert_eq!(clamped.target[0], 5.0 * 256.0);
    assert_eq!(clamped.target[1], 0.0);
    assert!(clamped.target[2].is_finite());
    assert_eq!(
        clamped.eye[0] - clamped.target[0],
        base.eye[0] - base.target[0]
    );
    assert_eq!(
        clamped.eye[1] - clamped.target[1],
        base.eye[1] - base.target[1]
    );
}

#[test]
fn prepare_following_centers_player_and_updates_on_threshold() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let (width, height) = (640u32, 480u32);
    let start = follow_position_for_session(session.map().expect("world"), &session)
        .expect("player position");
    assert_eq!(&start[..2], &[182.0, 282.0]);
    assert_eq!(start[2], 311.0);

    let mut renderer = Renderer::new(&RenderConfig::headless(width, height)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    assert_eq!(view.camera_source(), CameraSource::Follow);
    assert_eq!(view.camera().target, start);
    let centered = project_world_position(view.camera(), (width, height), start).expect("project");
    assert!((centered[0] - 267.0).abs() < 0.05);
    assert!((centered[1] - 270.0).abs() < 0.05);

    // With a static camera the player projection moves as the player moves.
    let static_camera = default_camera(session.map().expect("world"));
    let static_before = project_world_position(static_camera, (width, height), start).expect("p0");
    assert!(session.move_player(0, 96));
    let moved_once = follow_position_for_session(session.map().expect("world"), &session)
        .expect("player position");
    assert_eq!(&moved_once[..2], &[182.0, 378.0]);
    let static_after =
        project_world_position(static_camera, (width, height), moved_once).expect("p1");
    assert_ne!(static_before, static_after);

    // 96 units is below the 128-unit rebuild threshold: no rebuild yet.
    let pages_before = view.uploaded_terrain_pages();
    let world = session.map().expect("world");
    assert!(!view.update_follow_camera(&mut renderer, world, &session));
    assert_eq!(view.follow_rebuilds(), 0);
    assert_eq!(view.camera().target, start);

    // Second 96-unit step crosses the threshold and rebuilds the meshes with
    // the same uploaded texture pages.
    assert!(session.move_player(0, 96));
    let moved_twice = follow_position_for_session(session.map().expect("world"), &session)
        .expect("player position");
    assert_eq!(&moved_twice[..2], &[182.0, 474.0]);
    let world = session.map().expect("world");
    assert!(view.update_follow_camera(&mut renderer, world, &session));
    assert_eq!(view.follow_rebuilds(), 1);
    assert_eq!(view.camera().target, moved_twice);
    assert_eq!(view.uploaded_terrain_pages(), pages_before);
    let centered_after =
        project_world_position(view.camera(), (width, height), moved_twice).expect("project moved");
    assert!((centered_after[0] - 267.0).abs() < 0.05);
    assert!((centered_after[1] - 270.0).abs() < 0.05);

    // Static (non-follow) views ignore follow updates.
    let mut static_view = TerrainView::prepare(
        &mut renderer,
        &fixture.root,
        world,
        None,
        CameraPreference::Auto,
    )
    .expect("static prepare");
    assert!(!static_view.update_follow_camera(&mut renderer, world, &session));
    assert_eq!(static_view.follow_rebuilds(), 0);

    view.release(&mut renderer);
    static_view.release(&mut renderer);
}

#[test]
fn follow_camera_rotation_rebuilds_scene_without_player_movement() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let (width, height) = (640u32, 480u32);
    let mut renderer = Renderer::new(&RenderConfig::headless(width, height)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    let base_camera = view.camera();
    let start = follow_position_for_session(session.map().expect("world"), &session)
        .expect("player position");
    let base_frame = render_scene(&mut renderer, &mut view, &session);

    view.add_camera_yaw(0.5);
    assert_eq!(view.camera_yaw(), 0.5);
    let world = session.map().expect("world");
    assert!(
        view.update_follow_camera(&mut renderer, world, &session),
        "yaw change must rebuild even when the player is stationary"
    );
    assert_eq!(view.follow_rebuilds(), 1);
    assert!((view.camera().yaw - 0.5).abs() < 1e-5);
    assert_eq!(view.camera().target, start);
    let rotated_frame = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        base_frame, rotated_frame,
        "rotated terrain must render differently"
    );

    // Projection helpers and sprite anchors agree with the rotated camera.
    let marker = [start[0] + 600.0, start[1] + 300.0, start[2]];
    let before = project_world_position(base_camera, (width, height), marker);
    let after = project_world_position(view.camera(), (width, height), marker);
    assert_ne!(
        before, after,
        "rotated projection must move off-center points"
    );

    // Pitch rotation also triggers a rebuild.
    view.add_camera_pitch(-0.25);
    let world = session.map().expect("world");
    assert!(view.update_follow_camera(&mut renderer, world, &session));
    assert_eq!(view.follow_rebuilds(), 2);
    assert!((view.camera().pitch + 0.25).abs() < 1e-5);

    // No rotation or target change -> no rebuild.
    assert!(!view.update_follow_camera(&mut renderer, world, &session));
    view.release(&mut renderer);
}

#[test]
fn follow_scene_draws_visible_player_and_npcs_and_scrolls() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");

    let player_only = render_scene(&mut renderer, &mut view, &session);
    assert!(player_only.iter().any(|&byte| byte != 0));

    // A living NPC near the player adds a visible marker to the world draw.
    spawn_character(&mut session, "ALLIS", 220, 282, 100, 100);
    let with_npc = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        player_only, with_npc,
        "visible NPC marker should change the rendered scene"
    );

    // Moving under the threshold moves the player marker without rebuilding;
    // crossing the threshold rebuilds/scrolls the terrain and changes frames.
    assert!(session.move_player(0, 96));
    assert!(!view.update_follow_camera(&mut renderer, session.map().expect("world"), &session));
    let moved_before_rebuild = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(with_npc, moved_before_rebuild);

    assert!(session.move_player(0, 96));
    assert!(view.update_follow_camera(&mut renderer, session.map().expect("world"), &session));
    let after_rebuild = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(moved_before_rebuild, after_rebuild);

    // Dead characters are not drawn.
    if let Some(npc) = session
        .entities_mut()
        .find_character_by_name("ALLIS")
        .map(|character| character.id)
    {
        let _ = session
            .entities_mut()
            .character_mut(npc)
            .map(|character| character.set_hp(0));
    }
    let without_dead_npc = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(after_rebuild, without_dead_npc);

    view.release(&mut renderer);
}

#[test]
fn follow_scene_uses_character_profile_sprite_when_present() {
    let fixture = terrain_fixture();
    // Provide the documented DP1/Brigand1 profile so the existing .ty7 sprite
    // path is used instead of the fallback marker.
    let ty7 = |tpage: u32| {
        format!(
            "renders=1\r\nflags=0000\r\nrotation=0.000000\r\nelevation=1.963495\r\ntpage={tpage}\r\nu,v=10,10,60,10,60,70,10,70\r\noriginalu,originalv=0,0,50,0,50,60,0,60\r\nratio=1.000000\r\n"
        )
    };
    fixture.write_text("levels/demo/DP1/Brigand1/HEAD.ty7", &ty7(36));
    fixture.write_text("levels/demo/DP1/Brigand1/BODY.ty7", &ty7(35));
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    assert_eq!(view.camera_source(), CameraSource::Follow);
    let frame = render_scene(&mut renderer, &mut view, &session);
    assert!(frame.iter().any(|&byte| byte != 0));
    // Movement still scrolls/updates with profile sprites.
    assert!(session.move_player(0, 96));
    let moved = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(frame, moved);
    view.release(&mut renderer);
}

fn write_humanoid_character_profile(fixture: &Fixture) {
    let ty7 = "renders=1\r\nflags=0000\r\nrotation=0.000000\r\nelevation=1.963495\r\ntpage=36\r\nu,v=10,10,60,10,60,70,10,70\r\noriginalu,originalv=0,0,50,0,50,60,0,60\r\nratio=3.000000\r\n";
    for part in [
        "HEAD", "BODY", "ULEG", "LLEG", "FOOT", "RULEG", "RLLEG", "RFOOT", "UARM", "LARM", "RUARM",
        "RLARM",
    ] {
        fixture.write_text(&format!("levels/demo/DP1/Brigand1/{part}.ty7"), ty7);
    }
}

fn spawn_profiled_character(
    session: &mut GameSession,
    name: &str,
    profile: &str,
    x: u16,
    y: u16,
    hp: i16,
) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, profile);
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn profiled character")
}

fn pose_state_for_character(
    session: &GameSession,
    profile: &CharacterProfile,
    name: &str,
    camera: opensoulbringer::render3d::Camera,
    size: (u32, u32),
) -> (
    AnimationClipKind,
    u32,
    CharacterSkeleton,
    Vec<opensoulbringer::render3d::SpriteQuad>,
) {
    let snapshot = session
        .character_animation(name)
        .unwrap_or_else(|| panic!("missing animation snapshot for {name}"));
    let character = session
        .entities()
        .find_character_by_name(name)
        .unwrap_or_else(|| panic!("missing character {name}"))
        .clone();
    let pose = CharacterAnimationPose::from_snapshot(
        &snapshot,
        character.facing,
        FOLLOW_CHARACTER_ELEVATION,
    );
    let skeleton = CharacterSkeleton::for_animation_pose(&pose);
    let position = [
        f32::from(character.position.x),
        f32::from(character.position.y),
        character.position.z as f32,
    ];
    let quads = compose_character_sprites_animated(profile, &pose, position, camera, size);
    (snapshot.kind, snapshot.frame_index, skeleton, quads)
}

#[test]
fn session_animation_poses_change_across_ticks_for_all_clips() {
    let fixture = terrain_fixture();
    write_humanoid_character_profile(&fixture);
    let mut session = session_with_demo(&fixture.root);
    spawn_profiled_character(&mut session, "VICTIM", "Brigand1", 220, 282, 100);
    let profile = CharacterProfile::load(&fixture.path("levels/demo/DP1/Brigand1"))
        .expect("load synthetic humanoid profile");
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    let camera = view.camera();
    let size = view.size();

    // Idle: default 4 frames at 250 ms; 3 session ticks enter frame 1.
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind0, AnimationClipKind::Idle);
    for _ in 0..3 {
        session.tick();
    }
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind1, AnimationClipKind::Idle);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "idle breathing changes skeleton");
    assert_ne!(quads1, quads0, "idle breathing changes rendered quads");

    // Walk: movement selects walk and the next tick advances its frame.
    assert!(session.move_player(0, 96));
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind0, AnimationClipKind::Walk);
    session.tick();
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind1, AnimationClipKind::Walk);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "walk stride changes skeleton");
    assert_ne!(quads1, quads0, "walk stride changes rendered quads");

    // Run: distinct clip with a wider stride than walk.
    session
        .execute_action("SetWalkType", &["P", "run"])
        .expect("SetWalkType run");
    assert!(session.move_player(0, 96));
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind0, AnimationClipKind::Run);
    let mut walk_probe = CharacterAnimationPose::idle(0.0, FOLLOW_CHARACTER_ELEVATION);
    walk_probe.clip_kind = AnimationClipKind::Walk;
    walk_probe.frame_count = 6;
    walk_probe.frame_index = frame0.min(5);
    assert_ne!(
        skeleton0,
        CharacterSkeleton::for_animation_pose(&walk_probe),
        "run pose differs from walk pose"
    );
    session.tick();
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind1, AnimationClipKind::Run);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "run stride changes skeleton");
    assert_ne!(quads1, quads0, "run stride changes rendered quads");

    // Attack: keyframed attack arms change on the next tick.
    session
        .execute_action("AttackDemo2", &["P", "VICTIM"])
        .expect("AttackDemo2");
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind0, AnimationClipKind::Attack);
    session.tick();
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind1, AnimationClipKind::Attack);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "attack swing changes skeleton");
    assert_ne!(quads1, quads0, "attack swing changes rendered quads");
    let mut terminal_attack = CharacterAnimationPose::idle(0.0, FOLLOW_CHARACTER_ELEVATION);
    terminal_attack.clip_kind = AnimationClipKind::Attack;
    terminal_attack.frame_count = 4;
    terminal_attack.frame_index = 3;
    assert_eq!(
        CharacterSkeleton::for_animation_pose(&terminal_attack),
        CharacterSkeleton::rest(),
        "attack returns to rest on its final frame"
    );
    assert_ne!(skeleton1, CharacterSkeleton::rest());

    // Hurt: the 2-frame one-shot keeps a visible recoil on each tick.
    session
        .execute_action("NormalDamage", &["VICTIM", "5"])
        .expect("non-lethal damage");
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "VICTIM", camera, size);
    assert_eq!(kind0, AnimationClipKind::Hurt);
    assert_ne!(skeleton0, CharacterSkeleton::rest());
    session.tick();
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "VICTIM", camera, size);
    assert_eq!(kind1, AnimationClipKind::Hurt);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "hurt recoil changes skeleton");
    assert_ne!(quads1, quads0, "hurt recoil changes rendered quads");
    assert_ne!(skeleton1, CharacterSkeleton::rest());

    // Death: 5-frame collapse at 150 ms; two ticks enter frame 1.
    session
        .execute_action("NormalDamage", &["VICTIM", "200"])
        .expect("lethal damage");
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "VICTIM", camera, size);
    assert_eq!(kind0, AnimationClipKind::Death);
    session.tick();
    session.tick();
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "VICTIM", camera, size);
    assert_eq!(kind1, AnimationClipKind::Death);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "death collapse changes skeleton");
    assert_ne!(quads1, quads0, "death collapse changes rendered quads");
    assert!(skeleton1.head_top[2] < skeleton0.head_top[2]);

    // Capture: scripted capture clip frames blend the named gesture.
    session
        .execute_action("TDCapture", &["P", "cM_RING_BELL2", "pRING_BELL", "400"])
        .expect("TDCapture");
    let (kind0, frame0, skeleton0, quads0) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind0, AnimationClipKind::Capture);
    session.tick();
    let (kind1, frame1, skeleton1, quads1) =
        pose_state_for_character(&session, &profile, "P", camera, size);
    assert_eq!(kind1, AnimationClipKind::Capture);
    assert_ne!(frame1, frame0);
    assert_ne!(skeleton1, skeleton0, "capture frames blend gesture");
    assert_ne!(quads1, quads0, "capture frames change rendered quads");

    view.release(&mut renderer);
}

#[test]
fn follow_scene_character_idle_attack_capture_hurt_death_frames_change_on_screen() {
    let fixture = terrain_fixture();
    write_humanoid_character_profile(&fixture);
    let mut session = session_with_demo(&fixture.root);
    spawn_profiled_character(&mut session, "VICTIM", "Brigand1", 220, 282, 100);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");

    // Idle animation changes rendered pixels across ticks with no input.
    let idle_before = render_scene(&mut renderer, &mut view, &session);
    for _ in 0..3 {
        session.tick();
    }
    let idle_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(idle_before, idle_after, "idle animation draws new frame");

    // Attack animation changes rendered pixels on the following tick.
    session
        .execute_action("AttackDemo2", &["P", "VICTIM"])
        .expect("AttackDemo2");
    let attack_before = render_scene(&mut renderer, &mut view, &session);
    session.tick();
    let attack_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        attack_before, attack_after,
        "attack animation draws new frame"
    );

    // Scripted capture animation changes rendered pixels during cutscene hold.
    session
        .execute_action("TDCapture", &["P", "cM_RING_BELL2", "pRING_BELL", "400"])
        .expect("TDCapture");
    let capture_before = render_scene(&mut renderer, &mut view, &session);
    session.tick();
    let capture_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        capture_before, capture_after,
        "cutscene capture draws new frame"
    );

    // Hurt and death frames are both visibly drawn for a profiled character.
    session
        .execute_action("NormalDamage", &["VICTIM", "5"])
        .expect("hurt");
    let hurt_before = render_scene(&mut renderer, &mut view, &session);
    session.tick();
    let hurt_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(hurt_before, hurt_after, "hurt animation draws new frame");

    session
        .execute_action("NormalDamage", &["VICTIM", "200"])
        .expect("death");
    let death_before = render_scene(&mut renderer, &mut view, &session);
    session.tick();
    session.tick();
    let death_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(death_before, death_after, "death animation draws new frame");

    view.release(&mut renderer);
}

#[test]
fn follow_scene_character_walk_and_run_frames_change_on_screen() {
    let fixture = terrain_fixture();
    write_humanoid_character_profile(&fixture);
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");

    assert!(session.move_player(0, 96));
    assert_eq!(
        session.character_animation("P").expect("walk").kind,
        AnimationClipKind::Walk
    );
    let walk_before = render_scene(&mut renderer, &mut view, &session);
    session.tick();
    let walk_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(walk_before, walk_after, "walk animation draws new frame");

    session
        .execute_action("SetWalkType", &["P", "run"])
        .expect("SetWalkType run");
    assert!(session.move_player(0, 96));
    assert_eq!(
        session.character_animation("P").expect("run").kind,
        AnimationClipKind::Run
    );
    let run_before = render_scene(&mut renderer, &mut view, &session);
    session.tick();
    let run_after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(run_before, run_after, "run animation draws new frame");

    view.release(&mut renderer);
}

#[test]
fn set_pcmodel_changes_player_profile_resolution() {
    let fixture = terrain_fixture();
    let minimal_ty7 = "renders=0\r\nflags=0000\r\n";
    fixture.write_text("data/PCStage1/PCStage1/HEAD.ty7", minimal_ty7);
    fixture.write_text("data/PCStage2/PCStage2/HEAD.ty7", minimal_ty7);
    let mut session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let index = CharacterProfileIndex::scan(&fixture.root, world.level_dir(), &world.entry().code);
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player")
        .clone();
    assert!(resolve_profile_for_character(&index, &session, &player).is_none());

    session
        .execute_action("SetPCModel", &["PCstage1"])
        .expect("SetPCModel PCstage1");
    let first = resolve_profile_for_character(&index, &session, &player).expect("PCStage1");
    assert_eq!(first.folder.to_ascii_lowercase(), "pcstage1");

    session
        .execute_action("SetPCModel", &["PCstage2"])
        .expect("SetPCModel PCstage2");
    let second = resolve_profile_for_character(&index, &session, &player).expect("PCStage2");
    assert_eq!(second.folder.to_ascii_lowercase(), "pcstage2");
    assert_ne!(first.folder, second.folder);
}

#[test]
fn missing_or_invalid_profile_uses_marker_with_warning() {
    let fixture = terrain_fixture();
    fixture.write_text(
        "levels/demo/DP1/BadModel/HEAD.ty7",
        "renders=1\r\nflags=0000\r\n",
    );
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    let before = render_scene(&mut renderer, &mut view, &session);

    let mut missing = CharacterSpawn::new("MYSTERY", "no_such_profile");
    missing.position = WorldPosition::new(220, 282, 0);
    missing.hp = 100;
    missing.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(missing)
        .expect("spawn missing-profile character");
    let mut invalid = CharacterSpawn::new("BAD", "BadModel");
    invalid.position = WorldPosition::new(240, 300, 0);
    invalid.hp = 100;
    invalid.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(invalid)
        .expect("spawn invalid-profile character");
    let with_fallback = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(before, with_fallback);
    let warnings = view.warnings().join("\n");
    assert!(
        warnings.contains("character profile missing for 'MYSTERY'")
            && warnings.contains("fallback marker"),
        "warnings: {warnings}"
    );
    assert!(
        warnings.contains("character profile 'BadModel' failed to load")
            && warnings.contains("fallback marker"),
        "warnings: {warnings}"
    );

    if let Some(id) = session
        .entities_mut()
        .find_character_by_name("MYSTERY")
        .map(|character| character.id)
    {
        let _ = session
            .entities_mut()
            .character_mut(id)
            .map(|character| character.set_hp(0));
    }
    if let Some(id) = session
        .entities_mut()
        .find_character_by_name("BAD")
        .map(|character| character.id)
    {
        let _ = session
            .entities_mut()
            .character_mut(id)
            .map(|character| character.set_hp(0));
    }
    let after_dead = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(before, after_dead, "dead characters are not drawn");
    view.release(&mut renderer);
}

#[test]
fn missing_pages_uses_fallback_and_geometry_cull_does_not() {
    let fixture = terrain_fixture();
    let ty7 = "renders=1\r\nflags=0000\r\nrotation=0.000000\r\nelevation=1.963495\r\ntpage=36\r\nu,v=10,10,60,10,60,70,10,70\r\noriginalu,originalv=0,0,50,0,50,60,0,60\r\nratio=1.000000\r\n";
    // Valid profile files in a code directory with no b16s/tpage pages.
    fixture.write_text("levels/demo/DP2/NoPages/HEAD.ty7", ty7);
    // Valid profile plus synthetic DP1 pages for an off-screen character.
    fixture.write_text("levels/demo/DP1/Brigand1/HEAD.ty7", ty7);
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    let before = render_scene(&mut renderer, &mut view, &session);

    let mut no_pages = CharacterSpawn::new("NOPAGES", "NoPages");
    no_pages.position = WorldPosition::new(220, 282, 0);
    no_pages.hp = 100;
    no_pages.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(no_pages)
        .expect("spawn no-pages character");
    let mut offscreen = CharacterSpawn::new("OFFSCREEN", "Brigand1");
    offscreen.position = WorldPosition::new(5000, 5000, 0);
    offscreen.hp = 100;
    offscreen.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(offscreen)
        .expect("spawn offscreen character");

    let after = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(before, after, "missing-pages fallback marker is visible");
    let warnings = view.warnings().join("\n");
    assert!(
        warnings.contains("character pages for 'NoPages' unavailable")
            && warnings.contains("fallback marker"),
        "warnings: {warnings}"
    );
    assert!(
        !warnings.contains("OFFSCREEN") && !warnings.contains("Brigand1"),
        "geometry-culled valid profile must not draw a fallback marker: {warnings}"
    );
    view.release(&mut renderer);
}

#[test]
fn player_attack_is_deterministic_and_reports_reasons() {
    let fixture = terrain_fixture();
    let mut a = session_with_demo(&fixture.root);
    let mut b = session_with_demo(&fixture.root);
    spawn_character(&mut a, "TARGET", 220, 282, 100, 100);
    spawn_character(&mut b, "TARGET", 220, 282, 100, 100);

    let first = a.player_attack_nearest();
    let second = b.player_attack_nearest();
    assert_eq!(
        first, second,
        "identical sessions must return identical outcomes"
    );
    let (damage, hp_before, hp_after, cooldown_ms) = match &first {
        PlayerAttackOutcome::Hit {
            target_name,
            damage,
            hp_before,
            hp_after,
            cooldown_ms,
            ..
        } => {
            assert_eq!(target_name, "TARGET");
            assert!(*damage > 0);
            assert_eq!(*hp_before, 100);
            assert_eq!(i32::from(*hp_after), 100 - *damage);
            assert_eq!(*cooldown_ms, 2500.0);
            (*damage, *hp_before, *hp_after, *cooldown_ms)
        }
        other => panic!("expected hit, got {other:?}"),
    };
    assert_eq!(i32::from(hp_before - hp_after), damage);
    assert_eq!(a.combat_rng_state(), b.combat_rng_state());
    assert_eq!(a.recent_combat_events(), b.recent_combat_events());
    assert!(
        a.recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::AttackStarted { .. }))
    );
    let expected_hp_after = hp_after;
    assert!(a.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::DamageApplied { hp_after, .. } if *hp_after == expected_hp_after
    )));
    assert_eq!(cooldown_ms, 2500.0);

    // Immediate second attack is rejected while the active/cooldown slot exists.
    match a.player_attack_nearest() {
        PlayerAttackOutcome::Busy {
            phase, cooldown_ms, ..
        } => {
            assert_eq!(phase, AttackPhase::Active);
            assert_eq!(cooldown_ms, 2500.0);
        }
        other => panic!("expected busy, got {other:?}"),
    }

    // After the 1200 ms window + 2500 ms cooldown expire the player can attack again.
    let mut ready = false;
    for _ in 0..50 {
        a.tick();
        match a.player_attack_nearest() {
            PlayerAttackOutcome::Busy { .. } => continue,
            PlayerAttackOutcome::Hit { .. } | PlayerAttackOutcome::Skipped { .. } => {
                ready = true;
                break;
            }
            other => panic!("unexpected post-cooldown outcome {other:?}"),
        }
    }
    assert!(ready, "attack did not become ready after cooldown");

    // No targets / out of range / dead / unknown reasons.
    let mut empty = session_with_demo(&fixture.root);
    assert_eq!(
        empty.player_attack_nearest(),
        PlayerAttackOutcome::NoTargetInRange {
            range: PLAYER_ATTACK_RANGE
        }
    );
    spawn_character(&mut empty, "FAR", 5000, 5000, 100, 100);
    assert_eq!(
        empty.player_attack_nearest(),
        PlayerAttackOutcome::NoTargetInRange {
            range: PLAYER_ATTACK_RANGE
        }
    );
    let far_id = empty
        .entities()
        .find_character_by_name("FAR")
        .expect("FAR")
        .id;
    assert_eq!(
        empty.player_attack("FAR"),
        PlayerAttackOutcome::TargetOutOfRange {
            target: far_id,
            target_name: "FAR".to_owned(),
            range: PLAYER_ATTACK_RANGE,
        }
    );
    assert_eq!(
        empty.player_attack("NO_SUCH"),
        PlayerAttackOutcome::UnknownTarget {
            name: "NO_SUCH".to_owned()
        }
    );
    let dead_id = spawn_character(&mut empty, "DEAD", 220, 282, 0, 100);
    assert!(matches!(
        empty.player_attack("DEAD"),
        PlayerAttackOutcome::TargetDead { target, .. } if target == dead_id
    ));
    assert_eq!(
        empty.player_attack_nearest(),
        PlayerAttackOutcome::NoTargetInRange {
            range: PLAYER_ATTACK_RANGE
        }
    );
}

#[test]
fn player_interact_posts_nearest_character_topic() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    assert_eq!(
        session.interact_nearest(),
        PlayerInteractOutcome::NoTargetInRange {
            range: PLAYER_INTERACT_RANGE
        }
    );
    session
        .load_script_source(
            "talk_probe.s",
            "VIG ProbeTalk MSG-iALLIS\r\n    Add gg_talk\r\nEND\r\n",
        )
        .expect("load probe script");
    let allis = spawn_character(&mut session, "ALLIS", 220, 282, 100, 100);
    let outcome = session.interact_nearest();
    assert_eq!(
        outcome,
        PlayerInteractOutcome::Interacted {
            target: allis,
            target_name: "ALLIS".to_owned(),
            topic: "iALLIS".to_owned(),
        }
    );
    assert!(
        session
            .dialogue()
            .message_queue()
            .iter()
            .any(|topic| topic == "iALLIS")
    );
    session.tick();
    assert!(session.flag("gg_talk").is_some());
    assert_eq!(
        session.interact_with("NO_SUCH"),
        PlayerInteractOutcome::UnknownTarget {
            name: "NO_SUCH".to_owned()
        }
    );
}

#[test]
fn window_input_bindings_include_attack_and_interact() {
    let map = BindingMap::original();
    assert!(map.is_bound(InputAction::Attack, KeyCode::KeyF));
    assert!(map.is_bound(InputAction::Interact, KeyCode::KeyE));
    assert_eq!(
        screen_input_for_actions(&map.actions_for_key(KeyCode::KeyF)),
        Some(ScreenInput::Filter)
    );
    assert_eq!(
        screen_input_for_actions(&map.actions_for_key(KeyCode::KeyE)),
        Some(ScreenInput::Equip)
    );
    assert_eq!(
        screen_input_for_actions(&map.actions_for_key(KeyCode::KeyU)),
        Some(ScreenInput::Unequip)
    );
    assert_eq!(
        screen_input_for_actions(&map.actions_for_key(KeyCode::KeyG)),
        Some(ScreenInput::Drop)
    );
    assert_eq!(
        screen_input_for_actions(&map.actions_for_key(KeyCode::KeyX)),
        Some(ScreenInput::Examine)
    );
    assert!(InputAction::all().contains(&InputAction::Attack));
    assert!(InputAction::all().contains(&InputAction::Interact));
    assert_eq!(InputAction::parse_name("attack"), Some(InputAction::Attack));
    assert_eq!(
        InputAction::parse_name("interact"),
        Some(InputAction::Interact)
    );
}

#[test]
fn replay_camera_follow_is_accepted_and_deterministic() {
    let fixture = terrain_fixture();
    let follow_a = fixture.path("follow_a");
    let follow_b = fixture.path("follow_b");
    for dir in [&follow_a, &follow_b] {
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
                "follow",
            ],
        );
        assert!(output.status.success(), "stderr: {}", stderr(&output));
    }
    let default_dir = fixture.path("default");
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
    let follow_frame = fs::read(follow_a.join("frame_0.png")).expect("follow frame");
    assert_eq!(
        follow_frame,
        fs::read(follow_b.join("frame_0.png")).expect("second follow frame")
    );
    assert_ne!(
        follow_frame,
        fs::read(default_dir.join("frame_0.png")).expect("default frame"),
        "--camera follow must differ from the default level-center camera"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_follow_rebuild_cost_and_visible_characters() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let mut session =
        GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("real session");
    session.load_map("eriv").expect("load eriv");
    let world = session.map().expect("world");
    let start = follow_position_for_session(world, &session).expect("player position");
    let alive = session
        .entities()
        .characters()
        .filter(|character| character.is_alive())
        .count();
    eprintln!(
        "real eriv: alive_characters={alive} player_start={start:?} dimensions={:?}",
        world.dimensions()
    );
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view =
        TerrainView::prepare_following(&mut renderer, &root, world, &session).expect("prepare");
    let mut frame = render_scene(&mut renderer, &mut view, &session);
    assert!(frame.iter().any(|&byte| byte != 0));
    let mut timings = Vec::new();
    let base_x = start[0] as i32;
    let base_y = start[1] as i32;
    let mut found = 0;
    'search: for ring in 1..=24i32 {
        for (dx, dy) in [
            (ring, 0),
            (0, ring),
            (ring, ring),
            (-ring, 0),
            (0, -ring),
            (-ring, -ring),
        ] {
            let x = base_x + dx * 256;
            let y = base_y + dy * 256;
            if x < 0 || y < 0 {
                continue;
            }
            let world = session.map().expect("world");
            if !world.walkable_at(x, y) {
                continue;
            }
            let z = world.height_at(x, y).unwrap_or(0);
            if let Ok(player) = session.entities_mut().character_by_name_mut("P") {
                player.position = WorldPosition::new(x as u16, y as u16, z);
            }
            let world = session.map().expect("world");
            if view.update_follow_camera(&mut renderer, world, &session) {
                frame = render_scene(&mut renderer, &mut view, &session);
                timings.push(view.last_rebuild_micros());
                found += 1;
                if found >= 5 {
                    break 'search;
                }
            }
        }
    }
    assert!(found >= 1, "no follow rebuild was triggered on real eriv");
    let average = timings.iter().sum::<u64>() / timings.len() as u64;
    eprintln!(
        "real eriv follow rebuilds={found} timings_us={timings:?} avg_us={average} terrain_triangles={}",
        view.stats().triangles_emitted
    );
    assert!(frame.iter().any(|&byte| byte != 0));
    view.release(&mut renderer);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_eriv_character_profiles_resolve_and_render() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let mut session =
        GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("real session");
    session.load_map("eriv").expect("load eriv");
    let world = session.map().expect("world");
    let index = CharacterProfileIndex::scan(&root, world.level_dir(), &world.entry().code);
    assert!(!index.is_empty());
    let expected = [
        ("P", "pcstage1"),
        ("ALLIS", "allisham"),
        ("ER_BRIG_2", "brigand1"),
        ("ER_SPIDER_2", "spider"),
    ];
    let mut resolved = Vec::new();
    for (name, expected_folder) in expected {
        let character = session
            .entities()
            .find_character_by_name(name)
            .unwrap_or_else(|| panic!("missing character {name}"))
            .clone();
        let location = resolve_profile_for_character(&index, &session, &character)
            .unwrap_or_else(|| panic!("no profile for {name} ({})", character.profile));
        eprintln!(
            "eriv {name}: script_profile={} resolved_folder={} dir={}",
            character.profile,
            location.folder,
            location.dir.display()
        );
        assert_eq!(
            location.folder.to_ascii_lowercase(),
            expected_folder,
            "unexpected profile for {name}"
        );
        CharacterProfile::load(&location.dir)
            .unwrap_or_else(|error| panic!("profile load failed for {name}: {error}"));
        CharacterPages::load_for_profile(&location.dir)
            .unwrap_or_else(|error| panic!("pages load failed for {name}: {error}"));
        resolved.push(location.folder.to_ascii_lowercase());
    }
    resolved.sort();
    resolved.dedup();
    assert_eq!(resolved.len(), 4, "all four profiles must differ");

    // Bring all four living characters on screen around the follow target.
    let start = follow_position_for_session(world, &session).expect("start");
    let placements = [
        ("ALLIS", -180.0, -120.0),
        ("ER_BRIG_2", 180.0, -120.0),
        ("ER_SPIDER_2", 0.0, 160.0),
    ];
    let mut updates = Vec::new();
    for (name, dx, dy) in placements {
        let x = (start[0] + dx).round() as i32;
        let y = (start[1] + dy).round() as i32;
        let z = world.height_at(x, y).unwrap_or(0);
        updates.push((name, WorldPosition::new(x as u16, y as u16, z)));
    }
    for (name, position) in updates {
        session
            .entities_mut()
            .character_by_name_mut(name)
            .expect("character")
            .position = position;
    }

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");
    let frame = render_scene(&mut renderer, &mut view, &session);
    assert!(frame.iter().any(|&byte| byte != 0));
    let warnings = view.warnings().join("\n");
    assert!(
        !warnings.contains("character profile")
            && !warnings.contains("character pages")
            && !warnings.contains("fallback marker"),
        "real profiles must render without fallback warnings: {warnings}"
    );

    // Killing each positioned character changes the frame because its alive
    // pose is replaced by the collapsed death pose.
    let mut previous = frame;
    for name in ["ALLIS", "ER_BRIG_2", "ER_SPIDER_2"] {
        if let Some(id) = session
            .entities_mut()
            .find_character_by_name(name)
            .map(|character| character.id)
        {
            let _ = session
                .entities_mut()
                .character_mut(id)
                .map(|character| character.set_hp(0));
        }
        let frame = render_scene(&mut renderer, &mut view, &session);
        assert_ne!(previous, frame, "killing {name} must change the frame");
        previous = frame;
    }

    session
        .execute_action("SetPCModel", &["PCstage2"])
        .expect("SetPCModel PCstage2");
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player")
        .clone();
    let changed = resolve_profile_for_character(&index, &session, &player).expect("PCStage2");
    assert_eq!(changed.folder.to_ascii_lowercase(), "pcstage2");
    view.release(&mut renderer);
}

#[test]
fn follow_projection_helpers_match_projection_center() {
    let fixture = terrain_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let camera = follow_camera(default_camera(world), [182.0, 282.0, 200.0]);
    let projection = Projection::new(camera, ScreenMapping::reference());
    let direct = projection.project(182.0, 282.0, 200.0).expect("direct");
    let helper = project_world_position(camera, (640, 480), [182.0, 282.0, 200.0]).expect("helper");
    assert!((helper[0] - direct.sx).abs() < 1e-4);
    assert!((helper[1] - direct.sy).abs() < 1e-4);
    assert!(project_world_position(camera, (640, 480), [182.0, 5000.0, 5000.0]).is_none());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_eriv_hammer_profile_animates_all_clips() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let profile = CharacterProfile::load(&root.join("levels/eriv/ER1/Hammer"))
        .expect("load real Hammer profile");
    assert_eq!(profile.parts.len(), 12);
    let camera = opensoulbringer::render3d::Camera::new([0.0, 1000.0, 240.0], [0.0, 0.0, 240.0]);
    let base = CharacterAnimationPose::idle(0.0, FOLLOW_CHARACTER_ELEVATION);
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
        let mut first = base.clone();
        first.clip_kind = kind;
        first.frame_count = frame_count;
        first.frame_index = 0;
        first.pose = pose_name.map(str::to_owned);
        let mut middle = first.clone();
        middle.frame_index = (frame_count / 2).max(1);
        let first_skeleton = CharacterSkeleton::for_animation_pose(&first);
        let middle_skeleton = CharacterSkeleton::for_animation_pose(&middle);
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
        assert_eq!(first_quads.len(), 12, "{kind:?} first frame quads");
        assert_eq!(middle_quads.len(), 12, "{kind:?} middle frame quads");
        assert_ne!(
            first_skeleton, middle_skeleton,
            "{kind:?} must change the real Hammer skeleton across frames"
        );
        assert_ne!(
            first_quads, middle_quads,
            "{kind:?} must change rendered real Hammer quads across frames"
        );
    }
}
