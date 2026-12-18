//! Phase 7 P7.4 wave 2 synthetic tests: decoded surface categories,
//! path-query window/direct segment, `.tyy` record views, controller path
//! failure/leash/LOS branches, collision special-cell pass, and busy-guard
//! root field.

use opensoulbringer::ai::{
    AI_SURFACE_CATEGORY_REMAP, AI_SURFACE_RAW_CATEGORY, ATTACK_APPROACH_EXIT_DISTANCE,
    ATTACK_APPROACH_START_DISTANCE, ATTACK_COOLDOWN_BASE, ATTACK_COOLDOWN_JITTER, ActorId,
    ActorSpawn, AiConfig, AiEngine, AiSurface, CharacterRef, CollisionProxy, Controller,
    ControllerKind, ControllerLabel, EngageTarget, GridCoord, MovementState, NavCell, NavGrid,
    PathfindTyy, PathfindTyz, RESTRICTED_ATTACK_LEASH_DISTANCE, RESTRICTED_WANDER_LEASH_DISTANCE,
    RESTRICTED_WANDER_RETURN_DISTANCE, WANDER_MAX_REFILL_WAYPOINTS, WanderController, WanderPhase,
    WorldPoint, WorldRect, clear_special_cell_flag, direct_segment_hit,
    original_busy_guard_with_root, remap_surface_category, segment_intersects_extents,
    segment_intersects_proxy,
};

fn center(x: u32, y: u32) -> WorldPoint {
    GridCoord::new(x, y).center_world()
}

fn open_grid(width: u32, height: u32) -> NavGrid {
    NavGrid::from_walkable_fn(width, height, |_, _| true).unwrap()
}

fn spawn(engine: &mut AiEngine, name: &str, character: u32, position: WorldPoint) -> ActorId {
    engine
        .spawn_actor(ActorSpawn::new(CharacterRef(character), name, position))
        .unwrap()
}

#[test]
fn surface_category_remap_matches_fun_10003cc0() {
    let expected = [9u8, 1, 2, 3, 4, 8, 5, 6, 7, 0];
    assert_eq!(AI_SURFACE_CATEGORY_REMAP, expected);
    for (raw, mapped) in expected.iter().copied().enumerate() {
        assert_eq!(remap_surface_category(raw as u8), mapped);
        assert_eq!(
            remap_surface_category(raw as u8),
            AI_SURFACE_CATEGORY_REMAP[raw]
        );
        assert_eq!(AI_SURFACE_RAW_CATEGORY[mapped as usize], raw as u8);
    }
    // Values >= 10 map to 0.
    assert_eq!(remap_surface_category(10), 0);
    assert_eq!(remap_surface_category(15), 0);
    assert_eq!(remap_surface_category(255), 0);

    // Parameters are clamped to at least 2 by the EXE loader (`0058f810`).
    let surface = AiSurface::new(5, 0, 1);
    assert_eq!(surface.category, 8);
    assert_eq!((surface.param_a, surface.param_b), (2, 2));
    assert_eq!(surface.raw_category(), 5);

    let stored = AiSurface::from_stored_category(8, 3, 4);
    assert_eq!(stored, AiSurface::new(5, 3, 4));
    assert_eq!(AiSurface::PASSABLE_FLAT.category, 0);
    assert_eq!(AiSurface::PASSABLE_FLAT.raw_category(), 9);
    assert_eq!(AiSurface::HARD_COLLISION_FLAT.category, 9);
    assert_eq!(AiSurface::HARD_COLLISION_FLAT.raw_category(), 0);
}

#[test]
fn fallback_grid_remaps_invis_and_hcoll_categories() {
    let hcoll = [0, 1, 1, 0]; // 2x2 row-major
    let invis = [
        [0, 9, 0, 0],
        [1, 5, 1, 9], // active override on (1,0), raw category 5 -> stored 8
        [0, 7, 0, 0],
        [1, 12, 1, 1], // active override on (1,1), raw >= 10 -> stored 0
    ];
    let grid = NavGrid::from_hcoll_invis(2, 2, &hcoll, Some(&invis)).unwrap();
    // Passive cells use the flat constants: passable raw 9 -> stored 0;
    // blocked raw 0 -> stored 9.
    assert_eq!(grid.surface_at(0, 0), Some(AiSurface::PASSABLE_FLAT));
    assert_eq!(grid.surface_at(0, 0).unwrap().category, 0);
    assert_eq!(grid.surface_at(0, 1), Some(AiSurface::HARD_COLLISION_FLAT));
    assert_eq!(grid.surface_at(0, 1).unwrap().category, 9);
    assert_eq!(grid.surface_at(1, 0), Some(AiSurface::new(5, 1, 9)));
    assert_eq!(grid.surface_at(1, 0).unwrap().category, 8);
    assert_eq!(
        grid.surface_at(1, 1),
        Some(AiSurface::from_stored_category(0, 1, 1))
    );
    assert!(grid.walkable(0, 0));
    assert!(!grid.walkable(1, 0));
    assert!(!grid.walkable(0, 1));
    assert!(grid.walkable(1, 1));
}

#[test]
fn path_search_window_clamps_to_grid_bounds() {
    let grid = open_grid(10, 8);
    let window = grid.path_search_window(GridCoord::new(1, 1), 3);
    assert_eq!(
        (window.min_x, window.min_y, window.max_x, window.max_y),
        (0, 0, 4, 4)
    );
    assert!(window.contains(GridCoord::new(0, 0)));
    assert!(window.contains(GridCoord::new(4, 4)));
    assert!(!window.contains(GridCoord::new(5, 4)));

    let far = grid.path_search_window(GridCoord::new(9, 7), 3);
    assert_eq!((far.min_x, far.min_y, far.max_x, far.max_y), (6, 4, 9, 7));
    let whole = grid.path_search_window(GridCoord::new(5, 4), 100);
    assert_eq!(
        (whole.min_x, whole.min_y, whole.max_x, whole.max_y),
        (0, 0, 9, 7)
    );

    // Windowed A* finds the route around the wall only when the gap is inside
    // the window; a window that excludes the gap returns Unreachable.
    let wall = NavGrid::from_walkable_fn(7, 5, |x, y| !(x == 3 && y != 4)).unwrap();
    let path = wall
        .find_path_astar_in_window(center(1, 1), center(5, 1), 10)
        .unwrap();
    assert_eq!(path.cells.len(), 11);
    let narrow = wall.path_search_window(GridCoord::new(5, 1), 1);
    assert!(!narrow.contains(GridCoord::new(1, 1)));
    assert!(
        wall.find_path_astar_in_window(center(1, 1), center(5, 1), 1)
            .is_err()
    );
}

#[test]
fn direct_segment_clear_and_find_direct_path_use_walkability() {
    let wall = NavGrid::from_walkable_fn(7, 5, |x, y| !(x == 3 && y != 4)).unwrap();
    assert!(!wall.direct_segment_clear(center(1, 1), center(5, 1)));
    assert!(
        wall.direct_segment_cells(center(1, 1), center(5, 1))
            .is_none()
    );
    // Route through the gap row is clear.
    assert!(wall.direct_segment_clear(center(1, 4), center(5, 4)));
    let cells = wall
        .direct_segment_cells(center(1, 4), center(5, 4))
        .unwrap();
    assert!(cells.contains(&GridCoord::new(3, 4)));

    use opensoulbringer::ai::PathProvider;
    let blocked_direct = wall.find_direct_path(center(1, 1), center(5, 1));
    assert!(blocked_direct.is_none());
    let clear_direct = wall.find_direct_path(center(1, 4), center(5, 4)).unwrap();
    assert_eq!(clear_direct.waypoints, vec![center(5, 4)]);
    assert_eq!(clear_direct.cells.first(), Some(&GridCoord::new(1, 4)));
    assert_eq!(clear_direct.cells.last(), Some(&GridCoord::new(5, 4)));

    // Engine stores the direct path waypoint without A* cell expansion when
    // the line is clear.
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(open_grid(10, 10));
    let a = spawn(&mut engine, "A", 1, center(1, 1));
    engine
        .push_controller(
            a,
            Controller::engage(EngageTarget::Point(center(6, 1)), 0.0, false),
        )
        .unwrap();
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            let path = engage.movement.path().expect("direct path stored");
            assert_eq!(path.waypoints, vec![center(6, 1)]);
        }
        other => panic!("expected engage, got {other:?}"),
    }
}

#[test]
fn direct_segment_collision_query_uses_filters_and_shapes() {
    let self_proxy = CollisionProxy::circle(1, 1, 10, WorldPoint::new(0.0, 0.0), 8.0, 0);
    let box_proxy = CollisionProxy::aabb(2, 2, 20, WorldPoint::new(50.0, 0.0), 10.0, 10.0, 0);
    let circle_proxy = CollisionProxy::circle(3, 3, 30, WorldPoint::new(100.0, 0.0), 12.0, 0);

    // Miss above the box, hit through it, miss below the circle then hit.
    assert!(
        direct_segment_hit(
            WorldPoint::new(0.0, 30.0),
            WorldPoint::new(120.0, 30.0),
            &self_proxy,
            &[box_proxy.clone(), circle_proxy.clone()]
        )
        .is_none()
    );
    assert_eq!(
        direct_segment_hit(
            WorldPoint::new(0.0, 0.0),
            WorldPoint::new(120.0, 0.0),
            &self_proxy,
            &[box_proxy.clone(), circle_proxy.clone()]
        ),
        Some(2)
    );
    assert_eq!(
        direct_segment_hit(
            WorldPoint::new(80.0, 0.0),
            WorldPoint::new(120.0, 0.0),
            &self_proxy,
            &[box_proxy.clone(), circle_proxy.clone()]
        ),
        Some(3)
    );

    // Filters: same group, id, other & 0x800, self & 0xb00, other & 0x300,
    // and the low-byte 0x41 / 0x80 pair all skip a blocking proxy.
    let mut skipped = box_proxy.clone();
    skipped.group = 10;
    assert!(
        direct_segment_hit(
            WorldPoint::new(0.0, 0.0),
            WorldPoint::new(120.0, 0.0),
            &self_proxy,
            &[skipped]
        )
        .is_none()
    );
    let same_id = CollisionProxy::aabb(1, 2, 20, WorldPoint::new(50.0, 0.0), 10.0, 10.0, 0);
    assert!(
        direct_segment_hit(
            WorldPoint::new(0.0, 0.0),
            WorldPoint::new(120.0, 0.0),
            &self_proxy,
            &[same_id]
        )
        .is_none()
    );
    for flags in [0x800u32, 0x100, 0x200, 0x300] {
        let blocked = CollisionProxy::aabb(2, 2, 20, WorldPoint::new(50.0, 0.0), 10.0, 10.0, flags);
        assert!(
            direct_segment_hit(
                WorldPoint::new(0.0, 0.0),
                WorldPoint::new(120.0, 0.0),
                &self_proxy,
                &[blocked]
            )
            .is_none()
        );
    }
    let self_bad = CollisionProxy::circle(1, 1, 10, WorldPoint::new(0.0, 0.0), 8.0, 0x100);
    let blocker = CollisionProxy::aabb(2, 2, 20, WorldPoint::new(50.0, 0.0), 10.0, 10.0, 0);
    assert!(
        direct_segment_hit(
            WorldPoint::new(0.0, 0.0),
            WorldPoint::new(120.0, 0.0),
            &self_bad,
            &[blocker.clone()]
        )
        .is_none()
    );

    // Broad-phase and narrow-phase helpers.
    let extents = opensoulbringer::ai::BoundingExtents::from_corners(40.0, -10.0, 60.0, 10.0);
    assert!(segment_intersects_extents(
        WorldPoint::new(0.0, 0.0),
        WorldPoint::new(100.0, 0.0),
        &extents
    ));
    assert!(!segment_intersects_extents(
        WorldPoint::new(0.0, 20.0),
        WorldPoint::new(100.0, 20.0),
        &extents
    ));
    assert!(segment_intersects_proxy(
        WorldPoint::new(80.0, 0.0),
        WorldPoint::new(120.0, 0.0),
        &circle_proxy
    ));
    assert!(!segment_intersects_proxy(
        WorldPoint::new(80.0, 13.0),
        WorldPoint::new(120.0, 13.0),
        &circle_proxy
    ));
}

#[test]
fn special_cell_pass_clears_flag_2000() {
    assert_eq!(clear_special_cell_flag(0x2000), 0);
    assert_eq!(clear_special_cell_flag(0x2000 | 0x10 | 0x800), 0x10 | 0x800);
    assert_eq!(clear_special_cell_flag(0x10), 0x10);
}

fn tyy_with_records(b_records: &[[u8; 10]], c_records: &[[u8; 48]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in [0u32, b_records.len() as u32, c_records.len() as u32, 2, 2] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for record in b_records {
        bytes.extend_from_slice(record);
    }
    for record in c_records {
        bytes.extend_from_slice(record);
    }
    // No markers and two 2x2 grids (8 bytes each).
    for value in [0u32; 8] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

#[test]
fn pathfind_record_views_decode_b_and_c_fields() {
    let b_raw: [u8; 10] = [0x07, 0x04, 0x34, 0x12, 0x78, 0x56, 0xbc, 0x9a, 0xf0, 0xde];
    let mut c_raw = [0u8; 48];
    c_raw[0x18] = 0x73; // bit 0x10 bounded, direction 3
    c_raw[0x19] = 0x00;
    c_raw[0x1a] = 0x2a;
    c_raw[0x1b] = 0x11;
    c_raw[0x1c] = 0x55;
    c_raw[0x1d] = 0x22;
    let blob = tyy_with_records(&[b_raw], &[c_raw]);
    let tyy = PathfindTyy::parse(&blob).unwrap();
    let b = tyy.b_record(0).unwrap();
    assert!(b.cache_valid);
    assert_eq!(b.orientation, 4);
    assert_eq!((b.x1, b.y1, b.x2, b.y2), (0x1234, 0x5678, 0x9abc, 0xdef0));
    assert_eq!(b.raw, b_raw);
    assert!(tyy.b_record(1).is_none());

    let c = tyy.c_record(0).unwrap();
    assert_eq!(c.flags_0x18, 0x0073);
    assert_eq!(c.field_0x1a, 0x112a);
    assert_eq!(c.field_0x1c, 0x2255);
    assert_eq!(c.direction(), 3);
    assert!(c.bounded());
    assert_eq!(c.raw, c_raw);
    assert_eq!(tyy.decoded_b_records(), vec![b]);
    assert_eq!(tyy.decoded_c_records(), vec![c]);

    // A record whose byte-0 cached bit is clear reports `cache_valid == false`;
    // bit 0x10 clear reports unbounded direction 0.
    let mut b2 = b_raw;
    b2[0] = 0;
    let mut c2 = [0u8; 48];
    c2[0x18] = 0x01;
    let tyy2 = PathfindTyy::parse(&tyy_with_records(&[b2], &[c2])).unwrap();
    assert!(!tyy2.b_record(0).unwrap().cache_valid);
    let c2v = tyy2.c_record(0).unwrap();
    assert_eq!(c2v.direction(), 1);
    assert!(!c2v.bounded());
}

#[test]
fn pathfind_tyz_edge_views_and_table() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&3u32.to_le_bytes()); // N
    bytes.extend_from_slice(&2u32.to_le_bytes()); // E
    for value in [1u16, 2] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for value in [100u32, 200] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let table: Vec<u16> = (0..8).collect();
    for value in &table {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    let tyz = PathfindTyz::parse(&bytes).unwrap();
    assert_eq!(tyz.edge(0), Some((1, 100)));
    assert_eq!(tyz.edge(1), Some((2, 200)));
    assert_eq!(tyz.edge(2), None);
    assert_eq!(tyz.edges(), vec![(1, 100), (2, 200)]);
    assert_eq!(tyz.table_entry(7), Some(7));
    assert_eq!(tyz.table_entry(8), None);
}

#[test]
fn engage_path_failure_completes_and_clears_state() {
    // Solid wall at x=2 makes (0,1) -> (4,1) unreachable.
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap());
    let a = spawn(&mut engine, "A", 1, center(0, 1));
    engine
        .push_controller(
            a,
            Controller::engage(EngageTarget::Point(center(4, 1)), 0.0, false),
        )
        .unwrap();
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    assert_eq!(actor.active_label(), ControllerLabel::Engage);
    assert_eq!(actor.velocity, WorldPoint::ZERO);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            assert!(engage.path_failed_flag);
            assert!(engage.movement.path_failed == false);
        }
        other => panic!("expected engage, got {other:?}"),
    }
    engine.tick(0.05);
    assert!(engine.actor(a).unwrap().is_idle());
    assert_eq!(engine.actor(a).unwrap().velocity, WorldPoint::ZERO);
}

#[test]
fn wander_unreachable_target_completes_instead_of_stuck() {
    let mut engine = AiEngine::new(AiConfig {
        seed: 7,
        wander_pause_seconds: 0.1,
        ..AiConfig::default()
    });
    engine.set_nav_grid(NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap());
    let a = spawn(&mut engine, "W", 1, center(0, 1));
    let home = center(0, 1);
    let controller = Controller::new(ControllerKind::Wander(WanderController {
        home,
        bounds: WorldRect::centered(home, 2000.0, 2000.0),
        restricted: false,
        return_home: true,
        pause_seconds: 0.1,
        attack_on_sight: false,
        attack_if_provoked_only: false,
        phase: WanderPhase::MovingToTarget,
        cycle: 0,
        destination: Some(center(4, 1)),
        wait_remaining: 0.0,
        path_length_threshold: 0.0,
        path_distance: 0.0,
        max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
        movement: MovementState::new(),
    }));
    engine.push_controller(a, controller).unwrap();
    engine.tick(0.05);
    // Path failure sets the Wander done flag path in original FUN_10021220 /
    // FUN_100215c0 which removes the controller on the next update.
    assert!(engine.actor(a).unwrap().is_idle());
}

#[test]
fn wander_path_distance_and_threshold_follow_fun_10021220() {
    let mut engine = AiEngine::new(AiConfig {
        walk_speed: 1000.0,
        run_speed: 2000.0,
        speed_scale: 1.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(open_grid(16, 16));
    let a = spawn(&mut engine, "W", 1, center(2, 2));
    let home = center(2, 2);
    let make = |destination: WorldPoint| {
        Controller::new(ControllerKind::Wander(WanderController {
            home,
            bounds: WorldRect::centered(home, 4000.0, 4000.0),
            restricted: false,
            return_home: true,
            pause_seconds: 0.1,
            attack_on_sight: false,
            attack_if_provoked_only: false,
            phase: WanderPhase::MovingToTarget,
            cycle: 0,
            destination: Some(destination),
            wait_remaining: 0.0,
            path_length_threshold: 0.0,
            path_distance: 0.0,
            max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
            movement: MovementState::new(),
        }))
    };
    engine.push_controller(a, make(center(12, 2))).unwrap();
    engine.tick(0.0001);
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(
                (wander.path_distance - 2560.0).abs() < 1.0,
                "distance {}",
                wander.path_distance
            );
            assert_eq!(wander.path_length_threshold, 2000.0);
        }
        other => panic!("expected wander, got {other:?}"),
    }

    engine.clear_controllers(a).unwrap();
    engine.actor_mut(a).unwrap().position = center(2, 2);
    engine.push_controller(a, make(center(3, 2))).unwrap();
    engine.tick(0.0001);
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(
                (wander.path_distance - 256.0).abs() < 1.0,
                "distance {}",
                wander.path_distance
            );
            assert_eq!(wander.path_length_threshold, 0.0);
        }
        other => panic!("expected wander, got {other:?}"),
    }
}

#[test]
fn restricted_wander_leash_returns_toward_home() {
    let mut engine = AiEngine::new(AiConfig {
        walk_speed: 2000.0,
        run_speed: 2000.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(open_grid(32, 32));
    let a = spawn(&mut engine, "W", 1, center(10, 10));
    let home = center(10, 10);
    engine
        .push_controller(
            a,
            Controller::new(ControllerKind::Wander(WanderController {
                home,
                bounds: WorldRect::centered(home, 9000.0, 9000.0),
                restricted: true,
                return_home: true,
                pause_seconds: 1.0,
                attack_on_sight: false,
                attack_if_provoked_only: false,
                phase: WanderPhase::WaitingAtHome,
                cycle: 0,
                destination: None,
                wait_remaining: 0.0,
                path_length_threshold: 0.0,
                path_distance: 0.0,
                max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
                movement: MovementState::new(),
            })),
        )
        .unwrap();
    // Move the actor outside the 2800 leash without moving home.
    engine.actor_mut(a).unwrap().position = center(25, 10); // 3840 units away
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    assert!(actor.position.distance(home) < 3840.0);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_eq!(wander.phase, WanderPhase::ReturningHome);
            assert_eq!(wander.destination, Some(home));
        }
        other => panic!("expected wander, got {other:?}"),
    }
    // Continue until the leash release distance (350) is reached and the
    // controller stops returning home.
    for _ in 0..120 {
        engine.tick(0.05);
        if engine.actor(a).unwrap().position.distance(home)
            <= RESTRICTED_WANDER_RETURN_DISTANCE + 1.0
        {
            break;
        }
    }
    let actor = engine.actor(a).unwrap();
    assert!(actor.position.distance(home) <= RESTRICTED_WANDER_RETURN_DISTANCE + 1.0);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_ne!(wander.phase, WanderPhase::ReturningHome);
        }
        other => panic!("expected wander, got {other:?}"),
    }
    assert_eq!(RESTRICTED_WANDER_LEASH_DISTANCE, 2800.0);
    assert_eq!(RESTRICTED_ATTACK_LEASH_DISTANCE, 3938.0);
}

#[test]
fn wander_attack_on_sight_requires_line_of_sight_and_provocation_gate() {
    // Solid wall at x=2 splits the map.
    let grid = NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap();
    let mut engine = AiEngine::new(AiConfig {
        seed: 3,
        sight_range: 10_000.0,
        attack_windup_seconds: 0.05,
        wander_pause_seconds: 100.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(grid);
    let a = spawn(&mut engine, "W", 1, center(0, 1));
    let b = spawn(&mut engine, "B", 2, center(4, 1));
    engine
        .push_controller(
            a,
            Controller::new(ControllerKind::Wander(WanderController {
                home: center(0, 1),
                bounds: WorldRect::centered(center(0, 1), 500.0, 500.0),
                restricted: false,
                return_home: true,
                pause_seconds: 100.0,
                attack_on_sight: true,
                attack_if_provoked_only: false,
                phase: WanderPhase::WaitingAtHome,
                cycle: 0,
                destination: None,
                wait_remaining: 100.0,
                path_length_threshold: 0.0,
                path_distance: 0.0,
                max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
                movement: MovementState::new(),
            })),
        )
        .unwrap();
    engine.set_target(a, Some(b)).unwrap();
    engine.tick(0.05);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Wander,
        "wall blocks line of sight"
    );

    // Move the target to the same side of the wall.
    engine.actor_mut(b).unwrap().position = center(1, 2);
    engine.tick(0.05);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Attack
    );

    // IfProvoked variant stays on Wander without actor.provoked.
    engine.clear_controllers(a).unwrap();
    let mut engine2 = AiEngine::new(AiConfig {
        seed: 3,
        sight_range: 10_000.0,
        wander_pause_seconds: 100.0,
        ..AiConfig::default()
    });
    engine2.set_nav_grid(open_grid(8, 8));
    let c = spawn(&mut engine2, "C", 3, center(1, 1));
    let d = spawn(&mut engine2, "D", 4, center(3, 1));
    engine2
        .push_controller(
            c,
            Controller::new(ControllerKind::Wander(WanderController {
                home: center(1, 1),
                bounds: WorldRect::centered(center(1, 1), 1000.0, 1000.0),
                restricted: false,
                return_home: true,
                pause_seconds: 100.0,
                attack_on_sight: true,
                attack_if_provoked_only: true,
                phase: WanderPhase::WaitingAtHome,
                cycle: 0,
                destination: None,
                wait_remaining: 100.0,
                path_length_threshold: 0.0,
                path_distance: 0.0,
                max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
                movement: MovementState::new(),
            })),
        )
        .unwrap();
    engine2.set_target(c, Some(d)).unwrap();
    engine2.tick(0.05);
    assert_eq!(
        engine2.actor(c).unwrap().active_label(),
        ControllerLabel::Wander
    );
    engine2.notify_provoked(c, d).unwrap();
    engine2.tick(0.05);
    assert_eq!(
        engine2.actor(c).unwrap().active_label(),
        ControllerLabel::Attack
    );
}

#[test]
fn busy_guard_formula_includes_actor_root_field() {
    assert!(!original_busy_guard_with_root(0, 0, 0));
    assert!(original_busy_guard_with_root(1, 0, 0));
    // When 0x114 == 0 the guard returns actor[0] directly, ignoring 0x98.
    assert!(original_busy_guard_with_root(1, 0, 99));
    // When 0x114 != 0 the guard returns (actor[0x98] == 0).
    assert!(original_busy_guard_with_root(0, 1, 0));
    assert!(!original_busy_guard_with_root(1, 1, 1));

    let mut engine = AiEngine::new(AiConfig::default());
    let actor = spawn(&mut engine, "A", 1, center(1, 1));
    assert!(
        engine
            .set_busy_guard_fields_with_root(actor, 1, 0, 0)
            .unwrap()
    );
    let entry = engine.snapshot().actor(actor).unwrap().clone();
    assert!(entry.busy_guard);
    assert_eq!(
        (
            entry.busy_guard_root,
            entry.busy_guard_114,
            entry.busy_guard_98
        ),
        (1, 0, 0)
    );
    assert!(
        !engine
            .set_busy_guard_fields_with_root(actor, 1, 1, 1)
            .unwrap()
    );
    assert!(
        !engine
            .set_busy_guard_fields_with_root(actor, 0, 0, 0)
            .unwrap()
    );
}

#[test]
fn attack_wrapper_constants_match_ai_dll() {
    // FUN_10004940 wrapper object: +0x10 1200.0f, +0x14 2500.0f, +0x18 2500.0f;
    // FUN_1005c5f0(1100.0) jitter added to the 2500 base.
    assert_eq!(ATTACK_APPROACH_EXIT_DISTANCE, 1200.0);
    assert_eq!(ATTACK_APPROACH_START_DISTANCE, 2500.0);
    assert_eq!(ATTACK_COOLDOWN_BASE, 2500.0);
    assert_eq!(ATTACK_COOLDOWN_JITTER, 1100.0);
}

#[test]
fn nav_surface_cell_struct_preserves_api() {
    let grid = NavGrid::from_cells(
        1,
        1,
        vec![NavCell {
            surface: AiSurface::new(5, 16, 32),
            passable: true,
        }],
    )
    .unwrap();
    assert_eq!(grid.surface_at(0, 0), Some(AiSurface::new(5, 16, 32)));
}

#[test]
fn move_to_path_failure_completes_instead_of_stuck() {
    // Solid wall at x=2 makes (0,1) -> (4,1) unreachable. MoveC/MoveCDir use
    // the original Engage approach controller, whose path-failure flag
    // completes the controller instead of leaving UUComplete waiting forever.
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap());
    let a = spawn(&mut engine, "A", 1, center(0, 1));
    let world = opensoulbringer::ai::NamedPositions::new().with("pWALL", center(4, 1));
    assert_eq!(
        engine
            .handle_script_command("MoveC", &["A", "pWALL"], &world)
            .unwrap(),
        opensoulbringer::ai::CommandOutcome::Applied
    );
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    assert!(actor.is_idle(), "blocked MoveC must complete");
    assert_eq!(actor.position, center(0, 1));
    assert_eq!(actor.velocity, WorldPoint::ZERO);
}
