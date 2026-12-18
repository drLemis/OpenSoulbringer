//! Manual LMB click/hold movement and pointer hit-testing tests.

#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::app::terrain::project_world_position;
use opensoulbringer::app::window::{
    LmbWorldHover, canvas_to_output_point, click_move_step, execute_world_context_click,
    is_double_click, screen_to_ground_point, world_hover_at_cursor,
};
use opensoulbringer::entity::{Alignment, CharacterSpawn, WorldPosition};
use opensoulbringer::render3d::default_camera;
use opensoulbringer::renderer::output_to_ui_point;
use opensoulbringer::session::{GameSession, SessionConfig};
use std::time::{Duration, Instant};

fn session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn place_player(session: &mut GameSession, x: u16, y: u16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P")
        .position = WorldPosition::new(x, y, z);
}

fn player_position(session: &GameSession) -> (i32, i32) {
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player P");
    (i32::from(player.position.x), i32::from(player.position.y))
}

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, z);
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

#[test]
fn click_destination_run_steps_and_blocked_paths_are_deterministic() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 101);
    place_player(&mut session, 100, 100);

    // A ground click destination is reached by fixed normal steps.
    let normal_first = click_move_step([100.0, 100.0], [260.0, 100.0], false);
    assert_eq!(normal_first, (96, 0));
    let run_first = click_move_step([100.0, 100.0], [260.0, 100.0], true);
    assert_eq!(run_first, (144, 0));
    assert!(run_first.0 > normal_first.0);

    for _ in 0..8 {
        let player = player_position(&session);
        let step = click_move_step([player.0 as f32, player.1 as f32], [260.0, 100.0], false);
        if step == (0, 0) {
            break;
        }
        assert!(session.move_player(step.0, step.1));
    }
    assert_eq!(player_position(&session), (260, 100));

    // Run closes the same distance in fewer ticks.
    place_player(&mut session, 100, 100);
    for _ in 0..8 {
        let player = player_position(&session);
        let step = click_move_step([player.0 as f32, player.1 as f32], [260.0, 100.0], true);
        if step == (0, 0) {
            break;
        }
        assert!(session.move_player(step.0, step.1));
    }
    assert_eq!(player_position(&session), (260, 100));

    // A destination inside a blocked cell stops at the boundary and never
    // enters unwalkable terrain.
    place_player(&mut session, 240, 300);
    assert!(session.map().unwrap().walkable_for_actor_at(240, 300));
    assert!(!session.map().unwrap().walkable_for_actor_at(300, 300));
    let blocked_step = click_move_step([240.0, 300.0], [300.0, 300.0], false);
    assert_eq!(blocked_step, (60, 0));
    assert!(!session.move_player(blocked_step.0, blocked_step.1));
    assert_eq!(player_position(&session), (240, 300));
}

#[test]
fn screen_click_projects_to_world_point_across_render_sizes_and_drives_hold() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 102);
    place_player(&mut session, 100, 100);
    let ground_z = session
        .map()
        .and_then(|world| world.height_at(200, 100))
        .unwrap_or(0) as f32;
    let camera = default_camera(session.map().expect("world"));

    for (width, height) in [(640u32, 480u32), (1024, 768)] {
        let anchor = project_world_position(camera, (width, height), [200.0, 100.0, ground_z])
            .expect("project ground point");
        let canvas = output_to_ui_point(anchor[0], anchor[1], width, height);
        let world_point = screen_to_ground_point(
            camera,
            (width, height),
            canvas,
            session.map().expect("world"),
            ground_z,
        )
        .expect("invert ground point");
        assert!(
            (world_point[0] - 200.0).abs() <= 1.0 && (world_point[1] - 100.0).abs() <= 1.0,
            "{width}x{height} mapped to {world_point:?}"
        );
        assert_eq!(
            canvas_to_output_point(canvas, (width, height)),
            (anchor[0], anchor[1])
        );
    }

    // Click the projected point and walk to it; holding toward a second
    // projected pointer point moves on the next tick.
    let anchor = project_world_position(camera, (640, 480), [200.0, 100.0, ground_z])
        .expect("project click point");
    let canvas = output_to_ui_point(anchor[0], anchor[1], 640, 480);
    let destination = screen_to_ground_point(
        camera,
        (640, 480),
        canvas,
        session.map().expect("world"),
        ground_z,
    )
    .expect("destination");
    for _ in 0..8 {
        let player = player_position(&session);
        let step = click_move_step([player.0 as f32, player.1 as f32], destination, false);
        if step == (0, 0) {
            break;
        }
        assert!(session.move_player(step.0, step.1));
    }
    let final_player = player_position(&session);
    assert!(
        (final_player.0 - 200).abs() <= 4 && (final_player.1 - 100).abs() <= 4,
        "click arrival {final_player:?} must land within the arrival radius"
    );

    let hold_anchor = project_world_position(camera, (640, 480), [240.0, 100.0, ground_z])
        .expect("project hold point");
    let hold_canvas = output_to_ui_point(hold_anchor[0], hold_anchor[1], 640, 480);
    let hold_destination = screen_to_ground_point(
        camera,
        (640, 480),
        hold_canvas,
        session.map().expect("world"),
        ground_z,
    )
    .expect("hold destination");
    let start_x = final_player.0;
    let step = click_move_step(
        [final_player.0 as f32, final_player.1 as f32],
        hold_destination,
        false,
    );
    assert!(step.0 > 0);
    assert!(session.move_player(step.0, step.1));
    assert!(player_position(&session).0 > start_x);
}

#[test]
fn double_click_window_classifies_ground_clicks() {
    let now = Instant::now();
    let previous = Some((now, (100.0, 100.0)));
    assert!(is_double_click(
        previous,
        now + Duration::from_millis(120),
        (103.0, 104.0)
    ));
    assert!(!is_double_click(
        previous,
        now + Duration::from_millis(500),
        (100.0, 100.0)
    ));
    assert!(!is_double_click(
        previous,
        now + Duration::from_millis(100),
        (140.0, 100.0)
    ));
    assert!(!is_double_click(None, now, (100.0, 100.0)));
}

#[test]
fn pointer_hover_and_context_hit_testing_scales_with_render_size() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 103);
    place_player(&mut session, 300, 380);
    spawn_character(&mut session, "ALLY", 220, 300);
    let z = session
        .map()
        .and_then(|world| world.height_at(220, 300))
        .unwrap_or(0) as f32;
    let camera = default_camera(session.map().expect("world"));

    for (width, height) in [(640u32, 480u32), (1024, 768)] {
        let anchor = project_world_position(camera, (width, height), [220.0, 300.0, z])
            .expect("project ally");
        let anchor_canvas = output_to_ui_point(anchor[0], anchor[1], width, height);
        let pointer = (
            anchor_canvas.0,
            anchor_canvas.1 - opensoulbringer::app::terrain::TARGET_SCREEN_Y_OFFSET,
        );
        let hover = world_hover_at_cursor(&session, camera, (width, height), pointer, 30.0)
            .expect("ally hover");
        assert!(matches!(
            hover,
            LmbWorldHover::Character {
                attackable: false,
                ..
            }
        ));
        // Distant pointer maps to normal ground movement in the cursor model.
        let state = hover.cursor_state(false, false);
        assert_eq!(
            state.click_action(),
            opensoulbringer::app::parity::CursorClickAction::TalkToCharacter
        );
        assert_eq!(
            world_hover_at_cursor(&session, camera, (width, height), (5.0, 5.0), 30.0),
            None
        );
    }

    // Hostile alignment resolves to the fight cursor and attack dispatch.
    let ally_id = session
        .entities()
        .find_character_by_name("ALLY")
        .expect("ALLY")
        .id;
    session
        .entities_mut()
        .character_by_name_mut("ALLY")
        .expect("ALLY mut")
        .ai
        .alignment = Some(Alignment::Bad);
    let anchor = project_world_position(camera, (640, 480), [220.0, 300.0, z]).expect("project");
    let anchor_canvas = output_to_ui_point(anchor[0], anchor[1], 640, 480);
    let pointer = (
        anchor_canvas.0,
        anchor_canvas.1 - opensoulbringer::app::terrain::TARGET_SCREEN_Y_OFFSET,
    );
    let hover =
        world_hover_at_cursor(&session, camera, (640, 480), pointer, 30.0).expect("hostile hover");
    assert_eq!(
        hover.hover_target(),
        opensoulbringer::app::parity::HoverTarget::AttackableCharacter
    );
    let state = hover.cursor_state(false, false);
    let action = state.click_action();
    let outcome = execute_world_context_click(&mut session, Some(&hover), action, false);
    assert!(matches!(
        outcome,
        opensoulbringer::app::window::WorldClickOutcome::Attack { .. }
    ));
    assert_eq!(session.combat_target(), Some(ally_id));

    // Cutscene cursor disables world clicks and never mutates the target.
    let cutscene_state = hover.cursor_state(true, false);
    assert_eq!(
        cutscene_state.click_action(),
        opensoulbringer::app::parity::CursorClickAction::Disabled
    );
    let outcome = execute_world_context_click(&mut session, Some(&hover), action, true);
    assert_eq!(
        outcome,
        opensoulbringer::app::window::WorldClickOutcome::Disabled
    );
}
