//! Playable-preview traversal tests: map travel, teleports, doors, carts.
//!
//! Real-data tests are ignored by default. Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test playable_traversal -- --ignored

use std::path::PathBuf;

use opensoulbringer::entity::WorldPosition;
use opensoulbringer::session::{GameSession, SessionConfig};

fn set_player_position(session: &mut GameSession, x: u16, y: u16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    let player = session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P");
    player.position = WorldPosition::new(x, y, z);
}

fn player_xy(session: &GameSession) -> (u16, u16) {
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player P");
    (player.position.x, player.position.y)
}

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root")
}

fn eriv_session() -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(game_root()).with_seed(0)).expect("session");
    session.load_map("eriv").expect("load eriv");
    session
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn travel_to_map_eriv_to_faith_via_teleport() {
    let mut session = eriv_session();
    // ER_ALLIS_HUT_OUT on eriv links to m_ER_ALLIS_HUT_IN -> entry ER_ALLIS_HUT_IN on faith
    // tele.dat: ER_ALLIS_HUT_OUT (15360,3328) linked_id = m_ER_ALLIS_HUT_IN
    // maps.dat: faith entry_point = FS_east_arch ... wait, check actual data
    // Actually from tele.dat:
    // 15360,3328,4.711890,256,256
    // ER_ALLIS_HUT_OUT
    // m_ER_ALLIS_HUT_IN
    // 512,3072,1.570630,256,256
    // ER_ALLIS_HUT_IN
    // m_ER_ALLIS_HUT_OUT
    // So ER_ALLIS_HUT_OUT on eriv links to m_ER_ALLIS_HUT_IN (destination)
    // Need to find which map has entry_point = ER_ALLIS_HUT_IN
    // From maps.dat: none directly... but ER_ALLIS_HUT_IN is a teleport destination
    // Let me check: tele.dat has ER_ALLIS_HUT_IN with linked_id m_ER_ALLIS_HUT_OUT
    // This is a two-way teleport on the same map (eriv hut interior/exterior)

    // Test travel to a known map - eriv to faith via north arch
    // tele.dat ER_NORTH_ARCH links to t_FS_EAST_ARCH
    // maps.dat faith entry_point = FS_east_arch
    let outcome = session
        .trigger_named_teleport("P", "ER_NORTH_ARCH", "t_FS_EAST_ARCH", None)
        .expect("travel");
    assert_eq!(outcome.from_map, "eriv");
    assert_eq!(outcome.to_map, "faith");
    assert_eq!(outcome.entry, "t_FS_EAST_ARCH");
    // Player should be at the entry point on faith
    assert!(outcome.player_position.x > 0);
    assert!(outcome.player_position.y > 0);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn toggle_nearest_door_on_eriv() {
    let mut session = eriv_session();
    // Start at pP_TALK (on pier near Allis's door)
    session
        .place_player_at_named_point("pP_TALK")
        .expect("place player");
    // Allis's door (dallis) should be within range
    let outcome = session.toggle_nearest_door(6000).expect("toggle door");
    assert!(matches!(
        outcome.state,
        opensoulbringer::entity::DoorState::Open | opensoulbringer::entity::DoorState::Closed
    ));
    assert_eq!(outcome.name, "dallis");
    assert_eq!(outcome.map, "eriv");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn open_nearest_door_on_eriv() {
    let mut session = eriv_session();
    session
        .place_player_at_named_point("pP_TALK")
        .expect("place player");
    let outcome = session.open_nearest_door(6000).expect("open door");
    assert_eq!(outcome.state, opensoulbringer::entity::DoorState::Open);
    assert_eq!(outcome.name, "dallis");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn cart_positions_on_eriv() {
    let session = eriv_session();
    let carts = session.cart_positions();
    // rtr.dat has cart entries
    assert!(
        carts.is_empty(),
        "eriv has no carts (rtr.dat has no cart entries)"
    );
    for cart in carts {
        println!("Cart {}: pos={:?}", cart.id, cart.position);
        assert!(cart.id >= 0);
    }
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn pier_start_does_not_auto_teleport() {
    let mut session = eriv_session();
    assert!(
        session
            .place_player_at_named_point("pP_TALK")
            .expect("place")
    );
    for _ in 0..10 {
        session.tick();
    }
    assert_eq!(session.map().expect("map").entry().level, "eriv");
    assert_eq!(player_xy(&session), (19_025, 4_471));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn walking_onto_the_jetty_teleports_to_constep() {
    let mut session = eriv_session();
    assert!(
        session
            .place_player_at_named_point("pP_TALK")
            .expect("place")
    );
    session.tick();
    let mut arrived = false;
    for _ in 0..12 {
        let _ = session.move_player(96, 0);
        session.tick();
        if session.map().expect("map").entry().level == "constep" {
            arrived = true;
            break;
        }
    }
    assert!(
        arrived,
        "walking east onto ER_JETTY should travel to constep"
    );
    let p = player_xy(&session);
    let world = session.map().expect("world");
    assert!(
        world.walkable_for_actor_at(i32::from(p.0), i32::from(p.1)),
        "constep CT_JETTY landing {:?} must be walkable",
        p
    );
    assert!(
        (i32::from(p.0) - 5632).abs() < 1024 && (i32::from(p.1) - 21760).abs() < 1024,
        "landing {:?}",
        p
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn entering_north_arch_teleports_to_faith_without_bounce() {
    let mut session = eriv_session();
    session.tick();
    // Inside ER_NORTH_ARCH: x in 8704..8960, y in 20736..21504.
    set_player_position(&mut session, 8832, 21120);
    session.tick();
    let world = session.map().expect("world");
    assert_eq!(world.entry().level, "faith");
    let p = player_xy(&session);
    assert!(
        world.walkable_for_actor_at(i32::from(p.0), i32::from(p.1)),
        "faith FS_EAST_ARCH landing {:?} must be walkable",
        p
    );
    assert!(
        (i32::from(p.0) - 20608).abs() < 1024 && (i32::from(p.1) - 22400).abs() < 1024,
        "landing {:?}",
        p
    );
    // Standing inside the return gate must not bounce immediately. Entry
    // hooks/scripts may walk the player, but the map must stay `faith`.
    for _ in 0..5 {
        session.tick();
    }
    let world = session.map().expect("world");
    assert_eq!(world.entry().level, "faith");
    let p_after = player_xy(&session);
    assert!(
        world.walkable_for_actor_at(i32::from(p_after.0), i32::from(p_after.1)),
        "player should stay on walkable ground in faith"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn entering_allis_hut_out_teleports_within_eriv_and_does_not_bounce() {
    let mut session = eriv_session();
    session.tick();
    // Inside ER_ALLIS_HUT_OUT: x in 15360..15616, y in 3328..3584.
    set_player_position(&mut session, 15488, 3456);
    session.tick();
    let world = session.map().expect("world");
    assert_eq!(world.entry().level, "eriv");
    let p = player_xy(&session);
    assert_ne!(
        p,
        (15488, 3456),
        "player should leave the trigger rectangle"
    );
    assert!(
        world.walkable_for_actor_at(i32::from(p.0), i32::from(p.1)),
        "hut teleport landing {:?} must be walkable",
        p
    );
    for _ in 0..5 {
        session.tick();
    }
    assert_eq!(session.map().expect("world").entry().level, "eriv");
    assert_eq!(
        player_xy(&session),
        p,
        "must not bounce between teleport links"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn exiting_allis_hut_through_closed_door_offsets_clear_and_restores_input() {
    use opensoulbringer::session::{DOOR_EXIT_FORWARD_OFFSET, TRANSITION_INPUT_LOCK_TICKS};

    let root = game_root();
    // No scripts: `dallis` is loaded closed from `doors.dat` and the A/B
    // component leaves are at their source-backed ground positions.
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0).without_scripts())
        .expect("session");
    session.load_map("eriv").expect("load eriv");
    session.tick();
    let door = session
        .entities()
        .door_by_map_name("eriv", "dallis")
        .expect("dallis")
        .clone();
    assert_eq!(door.state, opensoulbringer::entity::DoorState::Closed);
    assert_eq!(door.closed_ratio, 1.0);

    // Step into ER_ALLIS_HUT_IN (512..768, 3072..3328). The linked same-map
    // destination ER_ALLIS_HUT_OUT is centered on the closed exterior leaf.
    let z = session
        .map()
        .expect("world")
        .height_at(640, 3200)
        .unwrap_or(0);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .position = WorldPosition::new(640, 3200, z);
    session.tick();

    let world = session.map().expect("world");
    assert_eq!(world.entry().level, "eriv");
    let p = player_xy(&session);
    let expected_x = 15_488u16 - DOOR_EXIT_FORWARD_OFFSET as u16;
    assert_eq!(
        p,
        (expected_x, 3_456),
        "door exit steps west, clear of the closed leaf"
    );
    assert!(p.0 < 15_488);
    assert!(
        world.walkable_for_actor_at(i32::from(p.0), i32::from(p.1)),
        "door exit landing {:?} must be walkable",
        p
    );
    assert!(session.transition_input_locked());
    assert!(session.player_input_locked());
    for tick in 0..TRANSITION_INPUT_LOCK_TICKS {
        if tick + 1 < TRANSITION_INPUT_LOCK_TICKS {
            session.tick();
            assert!(
                session.transition_input_locked(),
                "transition lock must stay active on tick {}",
                tick + 1
            );
        }
    }
    while session.transition_input_locked() {
        session.tick();
    }
    assert!(!session.player_input_locked());
    assert!(!session.presentation().fade.active);
    for _ in 0..5 {
        session.tick();
    }
    assert_eq!(
        player_xy(&session),
        p,
        "must not bounce back into the door trigger"
    );
}
