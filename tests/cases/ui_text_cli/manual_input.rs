//! Manual LMB click/hold movement and pointer hit-testing tests.

use crate::common::Fixture;
use opensoulbringer::app::terrain::project_world_position;
use opensoulbringer::app::window::{
    LmbWorldHover, canvas_to_output_point, click_move_step, execute_world_context_click,
    is_double_click, player_click_step, player_keyboard_step, screen_to_ground_point,
    world_hover_at_cursor,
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
    assert_eq!(normal_first, (48, 0));
    let run_first = click_move_step([100.0, 100.0], [260.0, 100.0], true);
    assert_eq!(run_first, (72, 0));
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
    assert_eq!(blocked_step, (48, 0));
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

#[test]
fn player_manual_and_scripted_walk_run_speeds_are_calibrated_for_100ms_tick() {
    let config = opensoulbringer::ai::AiConfig::default();
    // Ambient AI controllers keep the #112 gameplay calibration.
    assert_eq!(config.walk_speed, 480.0);
    assert_eq!(config.run_speed, 600.0);
    assert_eq!(config.speed_scale, 1.0);
    assert!((config.run_speed / config.walk_speed - 1.25).abs() < 1e-6);
    assert!((config.walk_speed * 0.1 - 48.0).abs() < 1e-4);
    assert!((config.run_speed * 0.1 - 60.0).abs() < 1e-4);
    // Scripted MoveC/MoveCDir use the source approach-controller factors.
    assert_eq!(config.scripted_walk_speed, 2000.0);
    assert_eq!(config.scripted_run_speed, 2500.0);
    assert!((config.scripted_run_speed / config.scripted_walk_speed - 1.25).abs() < 1e-6);
    assert!((config.scripted_walk_speed * 0.1 - 200.0).abs() < 1e-4);
    assert!((config.scripted_run_speed * 0.1 - 250.0).abs() < 1e-4);

    // Player walk/run step per 100 ms tick: 48 / 72 units (1.5x run).
    let walk = click_move_step([0.0, 0.0], [1000.0, 0.0], false);
    let run = click_move_step([0.0, 0.0], [1000.0, 0.0], true);
    assert_eq!(walk, (48, 0));
    assert_eq!(run, (72, 0));
    assert!(run.0 > walk.0, "run must be clearly faster than walk");
    assert_eq!(
        player_keyboard_step((1.0, 0.0), None, false, false, false),
        walk
    );
    assert_eq!(
        player_keyboard_step((1.0, 0.0), None, true, false, false),
        run
    );

    // Scripted MoveC walking moves 200 units per tick and running 250 units
    // per tick from the source 2000/2500 units/s approach-controller speeds.
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\nDM_start\r\nNULL\r\n",
            "150,250,0.25,64,64\r\npP_START\r\nNULL\r\n",
            "618,68,0.0,64,64\r\npFAR\r\nNULL\r\n",
            "1118,168,0.0,64,64\r\npFAR_RUN\r\nNULL\r\n",
        ),
    );
    let mut session = session(&fixture, 104);
    spawn_character(&mut session, "ALLIS", 150, 100);
    spawn_character(&mut session, "RUNNER", 150, 200);
    session
        .execute_action("MoveC", &["ALLIS", "pFAR"])
        .expect("MoveC walk");
    session
        .execute_action("MoveC", &["RUNNER", "pFAR_RUN", "run"])
        .expect("MoveC run");
    for tick in 1..=2 {
        session.tick();
        let allis = session
            .entities()
            .find_character_by_name("ALLIS")
            .expect("ALLIS");
        let runner = session
            .entities()
            .find_character_by_name("RUNNER")
            .expect("RUNNER");
        let walked = 150 + tick as i32 * 200;
        let ran = 150 + tick as i32 * 250;
        assert!(
            (i32::from(allis.position.x) - walked).abs() <= 1,
            "tick {tick}: scripted walk x={} expected ~{walked}",
            allis.position.x
        );
        assert!(
            (i32::from(runner.position.x) - ran).abs() <= 1,
            "tick {tick}: scripted run x={} expected ~{ran}",
            runner.position.x
        );
    }
}

#[test]
fn session_lock_suppresses_keyboard_and_click_movement_until_released() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 105);
    place_player(&mut session, 100, 100);
    let locked = |session: &GameSession| session.player_input_locked();
    let dead = |session: &GameSession| !session.player_is_alive();
    let forward = (0.0, -1.0);

    // Baseline: movement and ground clicks are available.
    assert!(!locked(&session));
    assert_eq!(
        player_keyboard_step(forward, None, false, locked(&session), dead(&session)),
        (0, -48)
    );
    assert_eq!(
        player_click_step(
            [100.0, 100.0],
            [260.0, 100.0],
            false,
            locked(&session),
            dead(&session)
        ),
        Some((48, 0))
    );
    let lock = locked(&session);
    assert_eq!(
        execute_world_context_click(
            &mut session,
            None,
            opensoulbringer::app::parity::CursorClickAction::MoveToLocation,
            lock
        ),
        opensoulbringer::app::window::WorldClickOutcome::MoveToLocation
    );

    // Dialogue speech locks keyboard, hold/click movement, and world clicks.
    session
        .dialogue_mut()
        .quick_say("as0001", None)
        .expect("quick say");
    assert!(locked(&session));
    assert_eq!(
        player_keyboard_step(forward, None, false, locked(&session), dead(&session)),
        (0, 0)
    );
    assert_eq!(
        player_click_step(
            [100.0, 100.0],
            [260.0, 100.0],
            true,
            locked(&session),
            dead(&session)
        ),
        None
    );
    let lock = locked(&session);
    assert_eq!(
        execute_world_context_click(
            &mut session,
            None,
            opensoulbringer::app::parity::CursorClickAction::MoveToLocation,
            lock
        ),
        opensoulbringer::app::window::WorldClickOutcome::Disabled
    );
    session.skip_speech();
    assert!(!locked(&session));
    assert_eq!(
        player_keyboard_step(forward, None, false, locked(&session), dead(&session)),
        (0, -48)
    );
    assert_eq!(
        player_click_step(
            [100.0, 100.0],
            [260.0, 100.0],
            false,
            locked(&session),
            dead(&session)
        ),
        Some((48, 0))
    );

    // Choice menus lock input and choosing a row restores it.
    session
        .execute_action("ResetChoice", &[])
        .expect("ResetChoice");
    session
        .execute_action("AddChoice", &["1", "tx0001"])
        .expect("AddChoice");
    session
        .dialogue_mut()
        .register_character("NPC", "Tcitizen_Npc")
        .expect("register NPC profile");
    session
        .execute_action("GetChoice", &["NPC"])
        .expect("GetChoice");
    assert!(session.dialogue().menu_active());
    assert!(locked(&session));
    assert_eq!(
        player_keyboard_step(forward, None, false, locked(&session), dead(&session)),
        (0, 0)
    );
    session.choose_row(0).expect("choose row");
    assert!(!session.dialogue().menu_active());
    assert!(!locked(&session));

    // Widescreen cutscene flag locks and restores world clicks.
    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    assert!(locked(&session));
    let lock = locked(&session);
    assert_eq!(
        execute_world_context_click(
            &mut session,
            None,
            opensoulbringer::app::parity::CursorClickAction::MoveToLocation,
            lock
        ),
        opensoulbringer::app::window::WorldClickOutcome::Disabled
    );
    session
        .execute_action("Widescreen", &["FALSE"])
        .expect("Widescreen FALSE");
    assert!(!locked(&session));

    // PlayerControl off locks manual input even outside a widescreen cutscene.
    session
        .execute_action("PlayerControl", &["off"])
        .expect("PlayerControl off");
    assert!(!session.dialogue().player_control());
    assert!(locked(&session));
    assert_eq!(
        player_click_step(
            [100.0, 100.0],
            [260.0, 100.0],
            false,
            locked(&session),
            dead(&session)
        ),
        None
    );
    session
        .execute_action("PlayerControl", &["on"])
        .expect("PlayerControl on");
    assert!(!locked(&session));
    assert_eq!(
        player_keyboard_step(forward, None, true, locked(&session), dead(&session)),
        (0, -72)
    );
}
