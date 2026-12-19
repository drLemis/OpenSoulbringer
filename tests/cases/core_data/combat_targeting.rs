//! Synthetic tests for P8.3.1 combat targeting, shared hit geometry, and
//! entity collision blocking.

use crate::common::Fixture;
use opensoulbringer::ai::WorldPoint;
use opensoulbringer::app::common::cursor_to_canvas;
use opensoulbringer::app::input::{BindingMap, InputAction, TargetArrowPolicy};
use opensoulbringer::app::terrain::{
    TARGET_SCREEN_RADIUS, TARGET_SCREEN_Y_OFFSET, follow_camera, project_world_position,
    target_character_at_screen_position,
};
use opensoulbringer::combat::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, AttackGeometryMiss, MELEE_ATTACK_HALF_ARC, MELEE_ATTACK_REACH,
    check_attack_geometry,
};
use opensoulbringer::entity::{
    CharacterId, CharacterSpawn, DoorComponent, DoorSpawn, ObjectSpawn, WorldPosition,
};
use opensoulbringer::render3d::default_camera;
use opensoulbringer::renderer::PresentOptions;
use opensoulbringer::session::{
    GameSession, PLAYER_ATTACK_RANGE, PlayerAttackOutcome, SessionConfig, TargetSelectionOutcome,
};

fn demo_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session");
    session.load_map("demo").expect("load demo");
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

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

fn add_closed_door_at(session: &mut GameSession, name: &str, x: u16, y: u16) {
    let component = DoorComponent {
        object_index: 0,
        // Serialized door component order is (x, height, y).
        closed_position: [u32::from(x), 0, u32::from(y)],
        open_position: [u32::from(x), 0, u32::from(y)],
        angle_1: 0.0,
        angle_2: 0.0,
    };
    let spawn = DoorSpawn::new(name, "demo").with_component(component);
    session.entities_mut().add_door(spawn).expect("add door");
}

fn spawn_blocker_object(session: &mut GameSession, x: u16, y: u16) {
    let spawn = ObjectSpawn::new("blocker_object", "crate")
        .with_map("demo")
        .with_position(x, y, 0);
    session
        .entities_mut()
        .spawn_object(spawn)
        .expect("spawn object");
}

fn session_with_cart_at(fixture: &Fixture, x: u16, y: u16) -> GameSession {
    fixture.write_text(
        "levels/demo/rtr.dat",
        &format!("{x},{y},cart1\r\ncart1\r\nNULL\r\n"),
    );
    demo_session(fixture, 69)
}

#[test]
fn default_target_arrow_policy_is_explicit_and_preserves_movement() {
    assert_eq!(TargetArrowPolicy::DEFAULT, TargetArrowPolicy::ShortcutTable);
    let mut bindings = BindingMap::original();
    bindings.apply_target_arrow_policy(TargetArrowPolicy::DEFAULT);
    assert!(bindings.is_bound(
        InputAction::TargetNearest,
        winit::keyboard::KeyCode::ArrowDown
    ));
    assert!(bindings.is_bound(InputAction::TargetCancel, winit::keyboard::KeyCode::ArrowUp));
    assert!(bindings.is_bound(InputAction::TargetLeft, winit::keyboard::KeyCode::ArrowLeft));
    assert!(bindings.is_bound(
        InputAction::TargetRight,
        winit::keyboard::KeyCode::ArrowRight
    ));
    // Arrow movement remains bound alongside target commands.
    assert!(bindings.is_bound(InputAction::MoveUp, winit::keyboard::KeyCode::ArrowUp));
    assert!(bindings.is_bound(InputAction::MoveDown, winit::keyboard::KeyCode::ArrowDown));
    assert!(bindings.is_bound(InputAction::MoveLeft, winit::keyboard::KeyCode::ArrowLeft));
    assert!(bindings.is_bound(InputAction::MoveRight, winit::keyboard::KeyCode::ArrowRight));
}

#[test]
fn target_selection_select_cycle_cancel_and_tie_break() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 7);
    let east = spawn_character(&mut session, "EAST", 220, 282, 100, 100);
    let north = spawn_character(&mut session, "NORTH", 182, 222, 100, 100);
    let south = spawn_character(&mut session, "SOUTH", 182, 342, 100, 100);

    assert_eq!(
        session.target_nearest(),
        TargetSelectionOutcome::Selected {
            target: east,
            target_name: "EAST".to_owned(),
        }
    );
    assert_eq!(session.combat_target(), Some(east));
    let info = session.combat_target_info().expect("target info");
    assert_eq!(info.name, "EAST");
    assert!(info.in_range);
    assert!(info.line_of_sight);

    // Angle order around the player: NORTH (-90 deg), EAST (0), SOUTH (+90).
    assert_eq!(
        session.target_right(),
        TargetSelectionOutcome::Selected {
            target: south,
            target_name: "SOUTH".to_owned(),
        }
    );
    assert_eq!(
        session.target_right(),
        TargetSelectionOutcome::Selected {
            target: north,
            target_name: "NORTH".to_owned(),
        }
    );
    assert_eq!(
        session.target_left(),
        TargetSelectionOutcome::Selected {
            target: south,
            target_name: "SOUTH".to_owned(),
        }
    );
    assert_eq!(
        session.target_select("NORTH"),
        TargetSelectionOutcome::Selected {
            target: north,
            target_name: "NORTH".to_owned(),
        }
    );
    assert_eq!(
        session.target_select("P"),
        TargetSelectionOutcome::UnknownTarget {
            name: "P".to_owned()
        }
    );
    let dead = spawn_character(&mut session, "DEAD", 220, 282, 0, 100);
    assert_eq!(
        session.target_select("DEAD"),
        TargetSelectionOutcome::TargetNotAlive {
            target: dead,
            target_name: "DEAD".to_owned(),
        }
    );
    assert_eq!(session.target_cancel(), TargetSelectionOutcome::Cleared);
    assert_eq!(session.combat_target(), None);
    assert_eq!(session.combat_target_info(), None);

    // Equal-distance tie-break: lower character id wins deterministically.
    let mut tie = demo_session(&fixture, 9);
    let west = spawn_character(&mut tie, "WEST", 144, 282, 100, 100);
    let east = spawn_character(&mut tie, "EAST", 220, 282, 100, 100);
    assert_eq!(
        tie.target_nearest(),
        TargetSelectionOutcome::Selected {
            target: west,
            target_name: "WEST".to_owned(),
        }
    );
    assert_ne!(west, east);
}

#[test]
fn range_mismatch_regression_uses_unified_reach_and_leaves_far_target_unharmed() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 11);
    assert_eq!(PLAYER_ATTACK_RANGE, MELEE_ATTACK_REACH);
    assert_eq!(MELEE_ATTACK_REACH, 70.0);
    assert_eq!(ATTACK_WRAPPER_ATTACK_DISTANCE, 1200.0);
    assert_ne!(PLAYER_ATTACK_RANGE, ATTACK_WRAPPER_ATTACK_DISTANCE);

    let far = spawn_character(&mut session, "FAR", 600, 282, 100, 100);
    // 418 units was inside the old 1200-unit heuristic but is outside melee reach.
    assert_eq!(
        session.target_nearest(),
        TargetSelectionOutcome::Selected {
            target: far,
            target_name: "FAR".to_owned(),
        }
    );
    assert_eq!(
        session.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfRange {
            target: far,
            target_name: "FAR".to_owned(),
            range: PLAYER_ATTACK_RANGE,
        }
    );
    assert_eq!(character_hp(&session, "FAR"), 100);
    assert_eq!(
        session.player_attack("FAR"),
        PlayerAttackOutcome::TargetOutOfRange {
            target: far,
            target_name: "FAR".to_owned(),
            range: PLAYER_ATTACK_RANGE,
        }
    );
    assert_eq!(character_hp(&session, "FAR"), 100);
    assert!(
        session
            .combat()
            .attack_snapshot(
                session
                    .entities()
                    .find_character_by_name("P")
                    .expect("P")
                    .id
                    .0
            )
            .is_none(),
        "out-of-range miss must not start an attack"
    );

    // Exact reach boundary hits.
    let mut edge = demo_session(&fixture, 12);
    let target = spawn_character(&mut edge, "EDGE", 252, 282, 100, 100);
    assert_eq!(
        edge.target_select("EDGE"),
        TargetSelectionOutcome::Selected {
            target,
            target_name: "EDGE".to_owned(),
        }
    );
    assert!(matches!(
        edge.player_attack_current(),
        PlayerAttackOutcome::Hit { target: hit, .. } if hit == target
    ));
    assert!(character_hp(&edge, "EDGE") < 100);
}

#[test]
fn hit_los_blocking_and_shared_arc_rules() {
    let fixture = Fixture::new();
    let mut open = demo_session(&fixture, 21);
    let target = spawn_character(&mut open, "TARGET", 220, 282, 100, 100);
    assert_eq!(
        open.target_select("TARGET"),
        TargetSelectionOutcome::Selected {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert!(matches!(
        open.player_attack_current(),
        PlayerAttackOutcome::Hit { target: hit, .. } if hit == target
    ));
    assert!(character_hp(&open, "TARGET") < 100);

    // A character directly between attacker and target blocks LOS. Target
    // selection still names TARGET even though BLOCK is closer.
    let mut blocked = demo_session(&fixture, 22);
    let target = spawn_character(&mut blocked, "TARGET", 220, 282, 100, 100);
    let _block = spawn_character(&mut blocked, "BLOCK", 200, 282, 100, 100);
    assert_eq!(
        blocked.target_select("TARGET"),
        TargetSelectionOutcome::Selected {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(
        blocked.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfLineOfSight {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(character_hp(&blocked, "TARGET"), 100);
    assert_eq!(
        blocked.player_attack("TARGET"),
        PlayerAttackOutcome::TargetOutOfLineOfSight {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(character_hp(&blocked, "TARGET"), 100);

    // Player arc check: a target behind the current facing misses unharmed.
    let mut arc_session = demo_session(&fixture, 23);
    let target = spawn_character(&mut arc_session, "TARGET", 220, 282, 100, 100);
    let player_id = arc_session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id;
    arc_session
        .entities_mut()
        .character_mut(player_id)
        .expect("P mut")
        .facing = std::f32::consts::PI;
    assert_eq!(
        arc_session.player_attack("TARGET"),
        PlayerAttackOutcome::TargetOutOfArc {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(character_hp(&arc_session, "TARGET"), 100);

    // Shared arc check: a target behind the attacker misses when facing away.
    let origin = WorldPoint::new(100.0, 100.0);
    let behind = WorldPoint::new(40.0, 100.0);
    assert_eq!(
        opensoulbringer::combat::check_attack_range_and_arc(
            origin,
            0.0,
            behind,
            MELEE_ATTACK_REACH,
            MELEE_ATTACK_HALF_ARC
        ),
        Err(AttackGeometryMiss::OutOfArc)
    );
    let attacker = opensoulbringer::ai::CollisionProxy::circle(0, 0, 0, origin, 16.0, 0);
    assert_eq!(
        check_attack_geometry(
            origin,
            0.0,
            WorldPoint::new(160.0, 100.0),
            MELEE_ATTACK_REACH,
            MELEE_ATTACK_HALF_ARC,
            &attacker,
            &[opensoulbringer::ai::CollisionProxy::circle(
                1,
                0,
                0,
                WorldPoint::new(130.0, 100.0),
                8.0,
                0,
            )],
        ),
        Err(AttackGeometryMiss::LineOfSightBlocked)
    );
}

#[test]
fn attacks_are_blocked_by_objects_doors_and_carts() {
    let fixture = Fixture::new();
    let mut object_session = demo_session(&fixture, 31);
    let target = spawn_character(&mut object_session, "TARGET", 220, 282, 100, 100);
    spawn_blocker_object(&mut object_session, 200, 282);
    assert_eq!(
        object_session.target_select("TARGET"),
        TargetSelectionOutcome::Selected {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(
        object_session.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfLineOfSight {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(character_hp(&object_session, "TARGET"), 100);

    let mut door_session = demo_session(&fixture, 32);
    let target = spawn_character(&mut door_session, "TARGET", 220, 282, 100, 100);
    add_closed_door_at(&mut door_session, "blocker_door", 200, 282);
    door_session.target_select("TARGET");
    assert_eq!(
        door_session.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfLineOfSight {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(character_hp(&door_session, "TARGET"), 100);

    let cart_fixture = Fixture::new();
    let mut cart_session = session_with_cart_at(&cart_fixture, 200, 282);
    let target = spawn_character(&mut cart_session, "TARGET", 220, 282, 100, 100);
    cart_session.target_select("TARGET");
    assert_eq!(
        cart_session.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfLineOfSight {
            target,
            target_name: "TARGET".to_owned(),
        }
    );
    assert_eq!(character_hp(&cart_session, "TARGET"), 100);

    // Opening the door clears its blocker and permits the attack.
    let mut open_door = demo_session(&fixture, 33);
    spawn_character(&mut open_door, "TARGET", 220, 282, 100, 100);
    add_closed_door_at(&mut open_door, "blocker_door", 200, 282);
    open_door.target_select("TARGET");
    let door_id = open_door
        .entities()
        .doors_named("blocker_door")
        .first()
        .expect("door")
        .id;
    open_door
        .entities_mut()
        .door_mut(door_id)
        .expect("door mut")
        .open_direct();
    assert!(matches!(
        open_door.player_attack_current(),
        PlayerAttackOutcome::Hit { .. }
    ));
}

#[test]
fn movement_stops_for_characters_objects_doors_and_carts() {
    let fixture = Fixture::new();

    let mut character_session = demo_session(&fixture, 41);
    let blocker = spawn_character(&mut character_session, "BLOCK", 182, 330, 100, 100);
    assert!(!character_session.move_player(0, 96));
    let player = character_session
        .entities()
        .find_character_by_name("P")
        .expect("P");
    assert_eq!((player.position.x, player.position.y), (182, 282));
    character_session
        .entities_mut()
        .despawn_character(blocker)
        .expect("despawn blocker");
    assert!(character_session.move_player(0, 96));
    let player = character_session
        .entities()
        .find_character_by_name("P")
        .expect("P");
    assert_eq!((player.position.x, player.position.y), (182, 378));

    let mut object_session = demo_session(&fixture, 42);
    spawn_blocker_object(&mut object_session, 182, 330);
    assert!(!object_session.move_player(0, 96));
    let object_id = object_session
        .entities()
        .objects_named("blocker_object")
        .first()
        .expect("object")
        .id;
    object_session
        .entities_mut()
        .despawn_object(object_id)
        .expect("despawn object");
    assert!(object_session.move_player(0, 96));

    let mut door_session = demo_session(&fixture, 43);
    add_closed_door_at(&mut door_session, "blocker_door", 182, 330);
    assert!(!door_session.move_player(0, 96));
    let door_id = door_session
        .entities()
        .doors_named("blocker_door")
        .first()
        .expect("door")
        .id;
    door_session
        .entities_mut()
        .door_mut(door_id)
        .expect("door mut")
        .open_direct();
    assert!(door_session.move_player(0, 96));

    let cart_fixture = Fixture::new();
    let mut cart_session = session_with_cart_at(&cart_fixture, 182, 330);
    assert!(!cart_session.move_player(0, 96));
}

#[test]
fn target_selection_changes_attack_target_and_ai_uses_shared_los() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 51);
    let near = spawn_character(&mut session, "NEAR", 220, 282, 100, 100);
    // 200 units away: outside the 110-unit melee contact allowance
    // (70 swing reach + body radii and fixed-step residue).
    let far = spawn_character(&mut session, "FAR", 182, 482, 100, 100);
    assert_eq!(
        session.target_select("FAR"),
        TargetSelectionOutcome::Selected {
            target: far,
            target_name: "FAR".to_owned(),
        }
    );
    assert_eq!(
        session.player_attack_current(),
        PlayerAttackOutcome::TargetOutOfRange {
            target: far,
            target_name: "FAR".to_owned(),
            range: PLAYER_ATTACK_RANGE,
        }
    );
    assert_eq!(character_hp(&session, "NEAR"), 100);
    assert_eq!(character_hp(&session, "FAR"), 100);
    assert_eq!(
        session.target_select("NEAR"),
        TargetSelectionOutcome::Selected {
            target: near,
            target_name: "NEAR".to_owned(),
        }
    );
    assert!(matches!(
        session.player_attack_current(),
        PlayerAttackOutcome::Hit { target: hit, .. } if hit == near
    ));
    assert!(character_hp(&session, "NEAR") < 100);
    assert_eq!(character_hp(&session, "FAR"), 100);

    // AI melee uses the same LOS blocker rules as the player attack path.
    let mut ai_session = demo_session(&fixture, 52);
    spawn_character(&mut ai_session, "TARGET", 220, 282, 100, 100);
    spawn_character(&mut ai_session, "BLOCK", 200, 282, 100, 100);
    ai_session
        .execute_action("AttackDemo2", &["P", "TARGET"])
        .expect("issue AI attack");
    for _ in 0..20 {
        ai_session.tick();
    }
    assert_eq!(character_hp(&ai_session, "TARGET"), 100);
    assert!(ai_session.tick_count() >= 20);
}

#[test]
fn deterministic_target_selection_and_attack_output() {
    let fixture = Fixture::new();
    let mut a = demo_session(&fixture, 4242);
    let mut b = demo_session(&fixture, 4242);
    for session in [&mut a, &mut b] {
        spawn_character(session, "WEST", 144, 282, 100, 100);
        spawn_character(session, "EAST", 220, 282, 100, 100);
    }
    assert_eq!(a.target_nearest(), b.target_nearest());
    assert_eq!(a.target_right(), b.target_right());
    assert_eq!(a.target_left(), b.target_left());
    let first = a.player_attack_current();
    let second = b.player_attack_current();
    assert_eq!(first, second);
    assert_eq!(a.combat_target(), b.combat_target());
    assert_eq!(a.recent_combat_events(), b.recent_combat_events());
    assert_eq!(a.combat_rng_state(), b.combat_rng_state());
    assert_eq!(a.game_snapshot(), b.game_snapshot());
}

#[test]
fn pointer_hover_and_click_target_helper_finds_living_npcs_only() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 61);
    let target = spawn_character(&mut session, "TARGET", 220, 282, 100, 100);
    let (camera, pointer) = {
        let world = session.map().expect("world");
        let z = world
            .height_at(220, 282)
            .map(|height| height as f32)
            .unwrap_or(0.0);
        let camera = follow_camera(default_camera(world), [182.0, 282.0, z]);
        let anchor =
            project_world_position(camera, (640, 480), [220.0, 282.0, z]).expect("project");
        (camera, (anchor[0], anchor[1] - TARGET_SCREEN_Y_OFFSET))
    };
    let world = session.map().expect("world");
    assert_eq!(
        target_character_at_screen_position(
            &session,
            Some(world),
            camera,
            (640, 480),
            pointer,
            30.0
        ),
        Some(target)
    );
    assert_eq!(
        target_character_at_screen_position(
            &session,
            Some(world),
            camera,
            (640, 480),
            (5.0, 5.0),
            30.0
        ),
        None
    );
    // Dead characters are not hover targets.
    session
        .entities_mut()
        .character_mut(target)
        .expect("target mut")
        .set_hp(0);
    let world = session.map().expect("world");
    assert_eq!(
        target_character_at_screen_position(
            &session,
            Some(world),
            camera,
            (640, 480),
            pointer,
            30.0
        ),
        None
    );
}

#[test]
fn pointer_hover_scales_with_render_size_and_present_mapping() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 62);
    let target = spawn_character(&mut session, "TARGET", 220, 282, 100, 100);
    let world = session.map().expect("world");
    let z = world
        .height_at(220, 282)
        .map(|height| height as f32)
        .unwrap_or(0.0);
    let camera = follow_camera(default_camera(world), [182.0, 282.0, z]);

    for (width, height) in [(640u32, 480u32), (1024, 768), (1024, 600)] {
        let anchor = project_world_position(camera, (width, height), [220.0, 282.0, z])
            .expect("project target");
        // The target indicator body center is offset in 640x480 canvas units.
        let body_center = (
            anchor[0],
            anchor[1] - TARGET_SCREEN_Y_OFFSET * height as f32 / 480.0,
        );
        let pointer = cursor_to_canvas(
            (f64::from(body_center.0), f64::from(body_center.1)),
            (width, height),
            (width, height),
            PresentOptions::default(),
        );
        assert_eq!(
            target_character_at_screen_position(
                &session,
                Some(world),
                camera,
                (width, height),
                pointer,
                TARGET_SCREEN_RADIUS,
            ),
            Some(target),
            "pointer hover must map through render size at {width}x{height}"
        );
    }
}
