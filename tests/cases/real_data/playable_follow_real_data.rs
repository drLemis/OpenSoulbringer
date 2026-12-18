//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use crate::common::{
    Fixture, binary, render_scene, run_replay, session_with_demo, stderr, terrain_fixture,
    write_synthetic_terrain_assets,
};
use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::app::cli::PlayArgs;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::screens::{ScreenInput, screen_input_for_actions};
use opensoulbringer::app::terrain::{
    CameraPreference, CameraSource, CharacterProfileIndex, FOLLOW_CHARACTER_ELEVATION, TerrainView,
    follow_camera, follow_camera_for_position, follow_camera_for_session,
    follow_position_for_session, project_world_position, resolve_profile_for_character,
    select_camera,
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
        let first_skeleton = profile.sample_skeleton(&first);
        let middle_skeleton = profile.sample_skeleton(&middle);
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
