#[path = "world_common.rs"]
mod common;

use std::fs;

use common::Fixture;
use opensoulbringer::session::{GameSession, SessionConfig, SessionError};
use opensoulbringer::world::WorldError;

fn session(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session")
}

#[test]
fn session_loads_tables_and_requires_a_loaded_map() {
    let fixture = Fixture::new();
    let session = session(&fixture, 0);
    assert_eq!(session.maps().entries().len(), 2);
    assert_eq!(session.nwobj().record_count(), 6);
    assert!(session.world().is_none());
    assert!(session.map().is_none());
    assert_eq!(session.tick_count(), 0);
    assert_eq!(session.seed(), 0);
    let err = session.snapshot().expect_err("no map");
    assert_eq!(err, SessionError::NoMapLoaded);
    assert!(err.to_string().contains("no map"));
}

#[test]
fn load_map_is_case_insensitive_and_replaces_world() {
    let fixture = Fixture::new();
    let mut session = session(&fixture, 7);
    let world = session.load_map("DEMO").expect("load demo");
    assert_eq!(world.dimensions(), (5, 5));
    assert_eq!(world.entry().level, "demo");
    let snapshot = session.map_snapshot().expect("snapshot");
    assert_eq!(snapshot, session.snapshot().expect("alias snapshot"));
    assert_eq!(snapshot.map_id, "demo");
    assert_eq!(snapshot.placement_count, 5);
    assert_eq!(snapshot.player_start.expect("start").name, "pP_START");
    assert_eq!(snapshot.entry_start.expect("entry").name, "DM_hut_out");

    session.load_map("thard").expect("load thard");
    let snapshot = session.snapshot().expect("thard snapshot");
    assert_eq!(snapshot.map_id, "thard");
    assert_eq!(snapshot.header_version, 4);
    assert_eq!(snapshot.map_file, "thar.map");

    // A failed load leaves the previous world active.
    let err = session.load_map("does_not_exist").expect_err("unknown map");
    assert!(matches!(
        err,
        SessionError::Map(WorldError::UnknownMap { .. })
    ));
    assert_eq!(session.map().expect("still thard").entry().level, "thard");
    assert_eq!(session.tick_count(), 0);
}

#[test]
fn session_startup_and_load_errors_are_typed() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.path("data/nwobj.dat")).expect("remove nwobj");
    let err = GameSession::new(SessionConfig::new(&fixture.root)).expect_err("missing nwobj");
    assert!(matches!(err, SessionError::NwObj { .. }));
    assert!(err.to_string().contains("nwobj.dat"));

    let fixture = Fixture::new();
    fs::remove_file(fixture.path("data/maps.dat")).expect("remove maps");
    let err = GameSession::new(SessionConfig::new(&fixture.root)).expect_err("missing maps");
    assert!(matches!(
        err,
        SessionError::MapsTable(WorldError::MissingFile { .. })
    ));

    let fixture = Fixture::new();
    fixture.overwrite("levels/demo/demo.map", &[0u8; 20]);
    let mut session = session(&fixture, 0);
    let err = session.load_map("demo").expect_err("truncated map");
    assert!(matches!(
        err,
        SessionError::Map(WorldError::InvalidMapData { .. })
    ));
    assert!(session.world().is_none());
}

#[test]
fn ticks_and_rng_are_deterministic_and_replay_friendly() {
    let fixture = Fixture::new();
    let mut a = session(&fixture, 12345);
    let mut b = session(&fixture, 12345);
    let mut c = session(&fixture, 99999);
    a.load_map("demo").expect("load");
    b.load_map("demo").expect("load");
    c.load_map("demo").expect("load");

    assert_eq!(a.rng_state(), b.rng_state());
    assert_eq!(a.tick(), 1);
    assert_eq!(b.tick(), 1);
    assert_eq!(a.tick_count(), 1);
    assert_eq!(a.last_random(), b.last_random());
    assert_eq!(a.rng_state(), b.rng_state());

    assert_eq!(a.advance_ticks(4), 5);
    assert_eq!(b.advance_ticks(4), 5);
    assert_eq!(a.last_random(), b.last_random());
    assert_eq!(a.rng_state(), b.rng_state());
    assert_eq!(a.snapshot().expect("snap"), b.snapshot().expect("snap"));

    c.tick();
    assert_ne!(a.last_random(), c.last_random());
    assert_ne!(a.rng_state(), c.rng_state());

    let direct = b.next_random_u64();
    assert_eq!(direct, a.next_random_u64());
    assert_eq!(a.tick_count(), 5, "direct RNG draw does not advance tick");
}
