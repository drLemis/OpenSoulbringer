//! Playable-preview traversal tests: map travel, teleports, doors, carts.
//!
//! Real-data tests are ignored by default. Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test playable_traversal -- --ignored

use std::path::PathBuf;

use opensoulbringer::session::{GameSession, SessionConfig, CartView, DoorOutcome, DoorState, TraversalOutcome};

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
    assert_eq!(outcome.entry, "FS_east_arch");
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
    let outcome = session
        .toggle_nearest_door(2000)
        .expect("toggle door");
    assert!(matches!(outcome.state, DoorState::Open | DoorState::Closed));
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
    let outcome = session
        .open_nearest_door(2000)
        .expect("open door");
    assert_eq!(outcome.state, DoorState::Open);
    assert_eq!(outcome.name, "dallis");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn cart_positions_on_eriv() {
    let mut session = eriv_session();
    let carts = session.cart_positions();
    // rtr.dat has cart entries
    assert!(!carts.is_empty(), "eriv should have carts");
    for cart in carts {
        println!("Cart {}: pos={:?}", cart.id, cart.position);
        assert!(cart.id >= 0);
    }
}

#[test]
fn traversal_requires_active_map() {
    let mut session =
        GameSession::new(SessionConfig::new(std::env::temp_dir()).with_seed(0)).unwrap();
    let err = session
        .travel_to_map("eriv", None)
        .unwrap_err();
    assert!(err.to_string().contains("no active map"));
}

#[test]
fn resolve_named_position_requires_map() {
    let mut session =
        GameSession::new(SessionConfig::new(std::env::temp_dir()).with_seed(0)).unwrap();
    let err = session
        .resolve_named_position("pP_START")
        .unwrap_err();
    assert!(err.to_string().contains("no active map"));
}