//! Real-data collision and door regression tests for `eriv`.

use std::path::PathBuf;

use opensoulbringer::app::presentation::door_visual_states;
use opensoulbringer::entity::{DoorState, WorldPosition};
use opensoulbringer::session::{GameSession, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root")
}

fn eriv_session() -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(game_root())
            .with_seed(0)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("eriv").expect("load eriv");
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

fn player_xy(session: &GameSession) -> (u16, u16) {
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player P");
    (player.position.x, player.position.y)
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_smithy_door_placement_collision_and_roof_blocking() {
    let mut session = eriv_session();
    let world = session.map().expect("world");

    // The smithy door set has four components matching smithdr.ob placements.
    let door = session
        .entities()
        .door_by_map_name("eriv", "dhammer")
        .expect("dhammer")
        .clone();
    assert_eq!(door.populated_component_count(), 4);
    assert_eq!(door.closed_ratio, 1.0);
    assert!(matches!(door.state, DoorState::Closed | DoorState::Locked));
    let expected = [
        (96usize, 13184i32, 23424i32, 384i32),
        (88, 13952, 23424, 384),
        (95, 1920, 30080, 576),
        (94, 2688, 30080, 576),
    ];
    for (component, &(index, x, y, height)) in door
        .components
        .iter()
        .filter(|component| component.is_present())
        .zip(expected.iter())
    {
        assert_eq!(component.object_index as usize, index);
        assert_eq!(
            component.interpolated_position(1.0),
            [x as f32, y as f32, height as f32],
            "door {index} must use ground order (x, y, height)"
        );
        let placement = &world.objects()[index];
        assert_eq!(placement.model, "smithdr.ob");
        assert_eq!((placement.x, placement.y), (x, y));
        let collider = world
            .collider_for_object(index)
            .expect("smithdr collision resource");
        assert!(collider.is_door);
        assert!(
            collider.blocked_by_segment_with_pose(
                [x as f32 + 120.0, y as f32 + 80.0],
                [x as f32 + 120.0, y as f32 - 80.0],
                16.0,
                x as f32,
                y as f32,
                0.0,
            ),
            "closed smithdr leaf {index} must block its span"
        );
    }

    let visual = door_visual_states(&session, world)
        .into_iter()
        .find(|state| state.name == "dhammer")
        .expect("dhammer visual state");
    assert_eq!(visual.world_position, Some([13184.0, 23424.0, 384.0]));
    assert_eq!(visual.matched_object_indices, vec![96, 88, 95, 94]);

    // Allis/Ferryman door uses door1.ob at its real ground placement.
    let dallis = session
        .entities()
        .door_by_map_name("eriv", "dallis")
        .expect("dallis")
        .clone();
    let comp = dallis
        .components
        .iter()
        .find(|component| component.is_present())
        .expect("dallis component");
    assert_eq!(comp.object_index, 90);
    assert_eq!(comp.interpolated_position(1.0), [15491.0, 3340.0, 384.0]);
    let placement = &world.objects()[90];
    assert_eq!(placement.model, "door1.ob");
    assert_eq!((placement.x, placement.y), (15491, 3340));
    let dallis_visual = door_visual_states(&session, world)
        .into_iter()
        .find(|state| state.name == "dallis")
        .expect("dallis visual state");
    assert_eq!(dallis_visual.world_position, Some([15491.0, 3340.0, 384.0]));
    assert_eq!(dallis_visual.matched_object_indices, vec![90, 93]);

    // Walls/roofs around the smithy are not walkable (shape-0 cells) and
    // normal raised roof cells are rejected by the step-height sweep.
    assert!(!world.walkable_for_actor(52, 82));
    assert!(!world.walkable_for_actor(50, 85));
    assert!(!world.walkable_for_actor(55, 90));
    assert!(
        world.walkable_for_actor(74, 17),
        "pier ramp remains walkable"
    );
    assert!(
        !world.walkable_for_actor_segment(
            (52 * 256 + 128, 92 * 256 + 128),
            (52 * 256 + 128, 86 * 256 + 128)
        ),
        "the raised smithy roof must not be reachable from the floor"
    );

    // The closed smithy leaf blocks movement; opening it clears the leaf.
    place_player(&mut session, 13300, 23480);
    let before = player_xy(&session);
    assert!(
        !session.move_player(0, -96),
        "closed dhammer leaf must block crossing the smithy doorway"
    );
    assert_eq!(player_xy(&session), before);
    session
        .execute_action("IDoorOpen", &["dhammer"])
        .expect("IDoorOpen dhammer");
    assert!(
        session.move_player(0, -96),
        "open dhammer leaf must permit doorway traversal"
    );
    assert_eq!(player_xy(&session), (13300, 23480 - 96));
}
