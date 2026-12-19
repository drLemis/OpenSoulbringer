//! Collision, roof/wall walkability, and door blocking regression tests.

use crate::common::{Fixture, spt_record};
use opensoulbringer::ai::{GridCoord, NavGrid, PathProvider};
use opensoulbringer::app::presentation::{door_visual_states, effective_object_placements};
use opensoulbringer::entity::{DoorComponent, DoorState, WorldPosition};
use opensoulbringer::session::{GameSession, SessionConfig};
use std::collections::BTreeMap;

const WIDTH: usize = 5;
const HEIGHT: usize = 5;

#[derive(Clone, Copy)]
struct TestCell {
    height: i32,
    hcoll: u8,
    special: Option<(u8, i16, u16, u16)>,
}

impl TestCell {
    fn floor(height: i32) -> Self {
        Self {
            height,
            hcoll: 0,
            special: None,
        }
    }
}

fn write_test_level(fixture: &Fixture, cells: &[TestCell], dat: &str, doors: &str) {
    assert_eq!(cells.len(), WIDTH * HEIGHT);
    fixture.write_text(
        "levels/demo/demo.hed",
        "MAP NAME:demo.map\r\nDIMENSIONS: WIDTH:5 HEIGHT:5\r\nVER:4\r\n",
    );
    let mut spt_records = Vec::new();
    let mut map = Vec::with_capacity(WIDTH * HEIGHT * 56);
    for cell in cells {
        let mut record = [0u8; 56];
        for i in 0..4 {
            record[i * 4..i * 4 + 4]
                .copy_from_slice(&[0u32, 0x400000, 0x400000, 0][i].to_le_bytes());
            record[0x10 + i * 4..0x10 + i * 4 + 4]
                .copy_from_slice(&[0u32, 0, 0x400000, 0x400000][i].to_le_bytes());
        }
        record[0x24..0x28].copy_from_slice(&cell.height.to_le_bytes());
        record[0x29] = 1;
        if let Some((shape_type, dy, bound_a, bound_b)) = cell.special {
            let spt_id = spt_records.len() as u16;
            record[0x2a] = 0xF0;
            record[0x2c..0x2e].copy_from_slice(&spt_id.to_le_bytes());
            spt_records.push(spt_record(shape_type, [dy; 4], bound_a, bound_b));
        }
        record[0x30..0x34].copy_from_slice(&(-1i32).to_le_bytes());
        map.extend_from_slice(&record);
    }
    fixture.write("levels/demo/demo.map", &map);
    fixture.write("levels/demo/demo.spt", &spt_records.concat());
    fixture.write("levels/demo/demo.spg", &[]);
    fixture.write("levels/demo/demo.rom", &vec![0u8; 65_536]);
    let mut hcoll = vec![0u8; 65_536];
    for (index, cell) in cells.iter().enumerate() {
        hcoll[index] = cell.hcoll;
    }
    fixture.write("levels/demo/hcoll.dat", &hcoll);
    fixture.write("levels/demo/areas.dat", &[]);
    fixture.write_text("levels/demo/doors.dat", doors);
    fixture.write_text("levels/demo/demo.dat", dat);
    fixture.write_text("levels/demo/spos.dat", "");
    fixture.write_text("levels/demo/tele.dat", "");
    fixture.write_text("levels/demo/cam.dat", "");
    fixture.write_text("levels/demo/rtr.dat", "");
}

fn flat_cells() -> Vec<TestCell> {
    vec![TestCell::floor(0); WIDTH * HEIGHT]
}

fn set_cell(cells: &mut [TestCell], x: usize, y: usize, cell: TestCell) {
    cells[y * WIDTH + x] = cell;
}

fn empty_dat() -> &'static str {
    "SJLRESOURCEFILEV1.0\r\nMODELS=0\r\n"
}

fn session(fixture: &Fixture) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(7)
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

fn player_xy(session: &GameSession) -> (i32, i32) {
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player P");
    (i32::from(player.position.x), i32::from(player.position.y))
}

#[test]
fn walls_roofs_step_limit_tunneling_and_valid_pier_surface() {
    let fixture = Fixture::new();
    let mut cells = flat_cells();
    // Flat shape-0 solid wall/roof cell.
    set_cell(
        &mut cells,
        1,
        1,
        TestCell {
            height: 0,
            hcoll: 0,
            special: Some((0, 512, 128, 128)),
        },
    );
    // Normal roof cell with a 512-unit elevation jump.
    set_cell(&mut cells, 2, 1, TestCell::floor(512));
    // Valid low height step (+64).
    set_cell(&mut cells, 3, 2, TestCell::floor(64));
    // Hard-collision wall cell for the long-step tunneling check.
    set_cell(
        &mut cells,
        1,
        3,
        TestCell {
            height: 0,
            hcoll: 1,
            special: None,
        },
    );
    // Shape-9 special floor cell with hcoll=1 (pier/ramp rule).
    set_cell(
        &mut cells,
        4,
        4,
        TestCell {
            height: 0,
            hcoll: 1,
            special: Some((9, 0, 128, 128)),
        },
    );
    write_test_level(&fixture, &cells, empty_dat(), "");
    let mut session = session(&fixture);
    let world = session.map().expect("world");
    assert!(!world.walkable_for_actor(1, 1), "shape-0 wall is solid");
    assert!(
        world.walkable_for_actor(2, 1),
        "normal roof cell is a surface"
    );
    assert!(
        world.walkable_for_actor(4, 4),
        "shape-9 pier surface stays walkable"
    );
    assert!(
        !world
            .walkable_for_actor_segment((2 * 256 + 128, 2 * 256 + 128), (2 * 256 + 128, 256 + 128)),
        "roof height jump must be rejected by the step sweep"
    );

    // Shape-0 wall blocks movement directly.
    place_player(&mut session, 384, 640);
    assert!(!session.move_player(0, -256));
    assert_eq!(player_xy(&session), (384, 640));

    // Elevated normal roof cell blocks due to the vertical step limit.
    place_player(&mut session, 640, 640);
    assert!(!session.move_player(0, -256));
    assert_eq!(player_xy(&session), (640, 640));

    // A small valid step remains traversable.
    assert!(session.move_player(256, 0));
    assert_eq!(player_xy(&session), (896, 640));

    // A long move cannot tunnel across a hard-collision cell.
    place_player(&mut session, 128, 896);
    assert!(!session.move_player(512, 0));
    assert_eq!(player_xy(&session), (128, 896));

    // Shape-9 special floor with hcoll=1 remains traversable.
    place_player(&mut session, 3 * 256 + 128, 4 * 256 + 128);
    assert!(session.move_player(256, 0));
    assert_eq!(player_xy(&session), (4 * 256 + 128, 4 * 256 + 128));
}

#[test]
fn ai_nav_grid_inherits_world_heights_and_rejects_roof_steps() {
    let fixture = Fixture::new();
    let mut cells = flat_cells();
    set_cell(&mut cells, 2, 1, TestCell::floor(512));
    write_test_level(&fixture, &cells, empty_dat(), "");
    let session = session(&fixture);
    let world = session.map().expect("world");
    let grid = NavGrid::from_map_source(world).expect("nav grid");
    assert_eq!(grid.height_at(2, 1), Some(512));
    assert!(!grid.step_allowed(GridCoord::new(2, 2), GridCoord::new(2, 1)));
    assert!(world.walkable_for_actor(2, 1));
    assert!(
        grid.find_path(
            opensoulbringer::ai::WorldPoint::new(640.0, 640.0),
            opensoulbringer::ai::WorldPoint::new(640.0, 384.0),
        )
        .is_err(),
        "grid pathfinding must not climb onto the raised roof cell"
    );
}

#[test]
fn static_col_shapes_and_closed_locked_doors_block_while_open_door_passes() {
    let fixture = Fixture::new();
    write_test_level(
        &fixture,
        &flat_cells(),
        concat!(
            "SJLRESOURCEFILEV1.0\r\n",
            "MODELS=2\r\n",
            "MODEL=wall.ob\r\n",
            "MODEL=door.ob\r\n",
            "O=0,X=384,Y=640,H=0,RX=0,SX=1,SY=1,SZ=1,DF=0,COL=0\r\n",
            "O=1,X=896,Y=640,H=0,RX=0,SX=1,SY=1,SZ=1,DF=0,COL=0\r\n",
        ),
        concat!(
            "DOOR dcoltest 1 1 0 0.03 1 0 demo\r\n",
            "1 896 0 640 896 0 640 0 1.5708\r\n",
        ),
    );
    fixture.write_text(
        "levels/demo/wall.col",
        "wall.col\r\n\r\nAXIS_RECTS: 1\r\nPOLYS:      0\r\nCIRCLES:    0\r\n\r\n\
         AXIS_RECTS:\r\n\r\n-10\r\n-64\r\n10\r\n64\r\n\r\n\
         POLYS:\r\n\r\nCIRCLES:\r\n\r\nFLAGS:\r\n\r\nCAN_COLLIDE\r\n",
    );
    fixture.write_text(
        "levels/demo/door.col",
        "door.col\r\n\r\nAXIS_RECTS: 1\r\nPOLYS:      0\r\nCIRCLES:    0\r\n\r\n\
         AXIS_RECTS:\r\n\r\n-10\r\n-128\r\n10\r\n128\r\n\r\n\
         POLYS:\r\n\r\nCIRCLES:\r\n\r\nFLAGS:\r\n\r\nCAN_COLLIDE\r\nIS_DOOR\r\n",
    );
    let mut session = session(&fixture);
    let world = session.map().expect("world");
    assert!(world.collider_for_object(0).is_some());
    let door_collider = world.collider_for_object(1).expect("door collider");
    assert!(door_collider.is_door);

    // Static wall rect blocks movement through its center, but the player can
    // go around its end.
    place_player(&mut session, 200, 640);
    assert!(!session.move_player(256, 0));
    assert_eq!(player_xy(&session), (200, 640));
    place_player(&mut session, 200, 800);
    assert!(session.move_player(256, 0));

    // Serialized component order is (x, height, y); presentation/collision
    // must use ground order (x, y, height).
    let world = session.map().expect("world");
    let states = door_visual_states(&session, world);
    let door_state = states
        .iter()
        .find(|state| state.name == "dcoltest")
        .expect("door visual state");
    assert_eq!(door_state.state, DoorState::Closed);
    assert_eq!(door_state.world_position, Some([896.0, 640.0, 0.0]));
    assert_eq!(door_state.matched_object_indices, vec![1]);
    let placements =
        effective_object_placements(world, &session, &BTreeMap::new(), &mut BTreeMap::new());
    assert_eq!(placements.placements[1].x, 896);
    assert_eq!(placements.placements[1].y, 640);
    assert_eq!(placements.placements[1].height, 0);

    // Closed and locked door states block the leaf; open state allows passage.
    place_player(&mut session, 700, 640);
    assert!(!session.move_player(256, 0), "closed door must block");
    assert_eq!(player_xy(&session), (700, 640));

    session
        .execute_action("IDoorLocked", &["dcoltest"])
        .expect("IDoorLocked");
    assert!(!session.move_player(256, 0), "locked door must block");
    assert_eq!(player_xy(&session), (700, 640));

    session
        .execute_action("IDoorOpen", &["dcoltest"])
        .expect("IDoorOpen");
    assert!(session.move_player(256, 0), "open door must allow passage");
    assert_eq!(player_xy(&session), (956, 640));

    place_player(&mut session, 700, 640);
    session
        .execute_action("IDoorClosed", &["dcoltest"])
        .expect("IDoorClosed");
    assert!(!session.move_player(256, 0), "closed door must block again");
    assert_eq!(player_xy(&session), (700, 640));

    // Component helper contract: raw tokens (x, height, y) interpolate into
    // ground order (x, y, height), with shortest-wrap angles.
    let component = DoorComponent {
        object_index: 0,
        closed_position: [100, 20, 200],
        open_position: [300, 40, 400],
        angle_1: 3.1,
        angle_2: -3.1,
    };
    assert_eq!(component.interpolated_position(1.0), [100.0, 200.0, 20.0]);
    assert_eq!(component.interpolated_position(0.0), [300.0, 400.0, 40.0]);
    assert!((component.interpolated_angle(1.0).sin() - 3.1f32.sin()).abs() < 1.0e-5);
    assert!((component.interpolated_angle(1.0).cos() - 3.1f32.cos()).abs() < 1.0e-5);
    assert!((component.interpolated_angle(0.0) + 3.1).abs() < 1.0e-5);
    assert!((component.interpolated_angle(0.5).abs() - std::f32::consts::PI).abs() < 0.02);
}

#[test]
fn door_exit_teleport_steps_forward_clear_of_closed_leaf_and_restores_input() {
    fn run() -> (((i32, i32), bool, bool), Vec<(bool, bool)>) {
        let fixture = Fixture::new();
        write_test_level(
            &fixture,
            &flat_cells(),
            concat!(
                "SJLRESOURCEFILEV1.0\r\n",
                "MODELS=2\r\n",
                "MODEL=wall.ob\r\n",
                "MODEL=door.ob\r\n",
                "O=0,X=384,Y=640,H=0,RX=0,SX=1,SY=1,SZ=1,DF=0,COL=0\r\n",
                "O=1,X=896,Y=640,H=0,RX=0,SX=1,SY=1,SZ=1,DF=0,COL=0\r\n",
            ),
            concat!(
                "DOOR dcoltest 1 1 0 0.03 1 0 demo\r\n",
                "1 896 0 640 896 0 640 0 0\r\n",
            ),
        );
        fixture.write_text(
            "levels/demo/door.col",
            "door.col\r\n\r\nAXIS_RECTS: 1\r\nPOLYS:      0\r\nCIRCLES:    0\r\n\r\n\
             AXIS_RECTS:\r\n\r\n-10\r\n-128\r\n10\r\n128\r\n\r\n\
             POLYS:\r\n\r\nCIRCLES:\r\n\r\nFLAGS:\r\n\r\nCAN_COLLIDE\r\nIS_DOOR\r\n",
        );
        // The source trigger teleports to `DM_door_exit`, whose rectangle
        // center (900, 640) is inside the closed door leaf. The door is paired
        // with a same-map `m_` link like original interior/exterior doors.
        fixture.write_text(
            "levels/demo/tele.dat",
            concat!(
                "100,100,0.0,64,64\r\n",
                "DM_door_exit_src\r\n",
                "m_DM_door_exit\r\n",
                "868,608,0.0,64,64\r\n",
                "DM_door_exit\r\n",
                "m_DM_door_exit_src\r\n",
            ),
        );
        let mut session = session(&fixture);
        session.tick();
        place_player(&mut session, 132, 132);
        session.tick();
        let position = player_xy(&session);
        let locked_move_blocked = !session.move_player(0, -48);
        let mut lock_states = vec![(
            session.transition_input_locked(),
            session.player_input_locked(),
        )];
        for _ in 0..opensoulbringer::session::TRANSITION_INPUT_LOCK_TICKS {
            session.tick();
            lock_states.push((
                session.transition_input_locked(),
                session.player_input_locked(),
            ));
        }
        let restored_move = session.move_player(0, 48);
        ((position, locked_move_blocked, restored_move), lock_states)
    }

    let (((x, y), locked_move_blocked, restored_move), lock_states) = run();
    // Center (900, 640) + 48-unit forward step exits the leaf to the east.
    assert_eq!((x, y), (948, 640));
    assert!(
        locked_move_blocked,
        "transition lock suppresses player movement"
    );
    assert!(
        lock_states[0].0 && lock_states[0].1,
        "transition lock starts active"
    );
    assert!(
        lock_states[1..].iter().any(|(locked, _)| *locked),
        "player stays locked briefly through the transition"
    );
    assert_eq!(
        lock_states.last().copied(),
        Some((false, false)),
        "input control returns after the transition lock"
    );
    assert!(
        restored_move,
        "player movement resumes after the transition lock"
    );
    assert_eq!(
        run().1,
        lock_states,
        "door exit transition lock is deterministic"
    );
}

#[test]
fn cross_map_door_exit_uses_arrival_offset_clear_of_closed_polygon_leaf() {
    fn write_cross_map_fixture(fixture: &Fixture) {
        write_test_level(fixture, &flat_cells(), empty_dat(), "");
        fixture.write_text(
            "levels/demo/tele.dat",
            concat!(
                "100,100,0.0,64,64\r\n",
                "DM_door_out\r\n",
                "t_TD_door_in\r\n",
            ),
        );
        fixture.write_text(
            "levels/thard/tele.dat",
            concat!(
                "384,384,0.0,256,256\r\n",
                "TD_door_in\r\n",
                "t_DM_door_out\r\n",
            ),
        );
        fixture.write_text(
            "levels/thard/doors.dat",
            concat!(
                "DOOR dcross 1 1 0 0.03 1 0 thard\r\n",
                "0 512 0 512 512 0 512 0 0\r\n",
            ),
        );
        fixture.write_text(
            "levels/thard/thar.dat",
            concat!(
                "SJLRESOURCEFILEV1.0\r\n",
                "MODELS=1\r\n",
                "MODEL=door.ob\r\n",
                "O=0,X=512,Y=512,H=0,RX=0.000000,SX=1.000000,SY=1.000000,SZ=1.000000,DF=0,COL=0\r\n",
            ),
        );
        fixture.write_text(
            "levels/thard/door.col",
            concat!(
                "door.col\r\n\r\nPOLYS: 1\r\n\r\nPOLYS:\r\n\r\n4\r\n",
                "249,-10\r\n-9,-11\r\n-9,9\r\n248,11\r\n\r\n",
                "FLAGS:\r\n\r\nCAN_COLLIDE\r\nIS_DOOR\r\n",
            ),
        );
    }

    let run = || {
        let fixture = Fixture::new();
        write_cross_map_fixture(&fixture);
        let mut session = GameSession::new(
            SessionConfig::new(&fixture.root)
                .with_seed(7)
                .without_scripts(),
        )
        .expect("session");
        session.load_map("demo").expect("load demo");
        session.tick();

        place_player(&mut session, 132, 132);
        session.tick();
        assert_eq!(session.map().expect("world").entry().level, "thard");
        // The destination record center (512,512) lies inside the closed
        // door1-style polygon leaf; original FUN_00549c8c angle 0 places the
        // arrival at the south quarter (512,576).
        let world = session.map().expect("world");
        let door_collider = world.collider_for_object(0).expect("door collider").clone();
        let center = [512.0, 512.0];
        assert!(door_collider.blocked_by_segment(
            center,
            [center[0] + 0.01, center[1]],
            opensoulbringer::combat::CHARACTER_COLLISION_RADIUS,
        ));
        let arrival = session.last_map_arrival().expect("arrival").clone();
        assert_eq!(arrival.from_map, "demo");
        assert_eq!(arrival.to_map, "thard");
        assert_eq!(arrival.entry, "t_TD_door_in");
        assert!(arrival.fade_started);
        assert_eq!(session.game_snapshot().save.last_teleport, "t_TD_door_in");
        let door = session
            .entities()
            .door_by_map_name("thard", "dcross")
            .expect("dcross")
            .clone();
        assert_eq!(door.state, DoorState::Closed);
        assert_eq!(door.closed_ratio, 1.0);

        let placed = player_xy(&session);
        assert_eq!(placed, (512, 576));
        let world = session.map().expect("world");
        assert!(world.walkable_for_actor_at(placed.0, placed.1));
        let arrival_point = [placed.0 as f32, placed.1 as f32];
        assert!(!door_collider.blocked_by_segment(
            arrival_point,
            [arrival_point[0] + 0.01, arrival_point[1]],
            opensoulbringer::combat::CHARACTER_COLLISION_RADIUS,
        ));
        assert!(
            !door_collider
                .proxy_circles_with_pose(
                    opensoulbringer::combat::CHARACTER_COLLISION_RADIUS,
                    512.0,
                    512.0,
                    0.0,
                )
                .into_iter()
                .any(|(center, radius)| {
                    let dx = arrival_point[0] - center.x;
                    let dy = arrival_point[1] - center.y;
                    dx * dx + dy * dy <= radius * radius
                }),
            "cross-map arrival must be outside closed door proxies"
        );

        assert!(session.transition_input_locked());
        assert!(session.player_input_locked());
        let locked_blocked = !session.move_player(0, 64);
        let mut lock_states = vec![session.transition_input_locked()];
        for _ in 0..opensoulbringer::session::TRANSITION_INPUT_LOCK_TICKS {
            session.tick();
            lock_states.push(session.transition_input_locked());
        }
        assert_eq!(session.transition_input_lock_ticks(), 0);
        assert!(!session.player_input_locked());
        assert!(!session.presentation().fade.active);
        assert_eq!(player_xy(&session), placed);
        for _ in 0..5 {
            session.tick();
        }
        assert_eq!(session.map().expect("world").entry().level, "thard");
        assert_eq!(
            player_xy(&session),
            placed,
            "must not bounce back into the demo return trigger"
        );
        let restored_move = session.move_player(0, 64);
        let moved = player_xy(&session);
        (
            placed,
            locked_blocked,
            lock_states,
            restored_move,
            moved,
            session.map().expect("world").entry().level.clone(),
        )
    };

    let (placed, locked_blocked, lock_states, restored_move, moved, level) = run();
    assert_eq!(placed, (512, 576));
    assert!(locked_blocked, "transition lock suppresses player movement");
    assert!(lock_states[0]);
    assert!(lock_states[1..].iter().any(|locked| *locked));
    assert_eq!(lock_states.last().copied(), Some(false));
    assert!(restored_move);
    assert_eq!(moved, (512, 640));
    assert_eq!(level, "thard");

    let repeat = run();
    assert_eq!(repeat.0, placed);
    assert_eq!(repeat.2, lock_states);
    assert_eq!(repeat.4, moved);
    assert_eq!(repeat.5, level);
}
