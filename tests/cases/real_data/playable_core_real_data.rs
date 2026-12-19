//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.

use opensoulbringer::app::camera::camera_relative_movement;
use opensoulbringer::render3d::Camera;
use opensoulbringer::session::{GameSession, SessionConfig};
use std::path::PathBuf;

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

fn player_position(session: &GameSession) -> (u16, u16, i32) {
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player P");
    (player.position.x, player.position.y, player.position.z)
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn eriv_pier_cells_are_walkable_for_the_player() {
    let session = eriv_session();
    let world = session.map().expect("world");
    // The boat deck and the shape-9 pier ramp from the boat to the shore.
    for (x, y) in [
        (78, 17),
        (77, 17),
        (76, 17),
        (75, 17),
        (74, 17),
        (73, 17),
        (72, 17),
        (71, 17),
        (70, 17),
    ] {
        assert!(
            world.walkable_for_actor(x, y),
            "pier cell ({x},{y}) should be walkable for the player"
        );
    }
    // Hard-collision water next to the pier must stay blocked.
    assert!(!world.walkable_for_actor(77, 18));
    assert!(!world.walkable_for_actor(79, 17));
    // Snapshot/parity walkability stays hcoll-only.
    assert!(world.walkable(78, 17));
    assert!(!world.walkable(77, 17));
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn player_walks_off_the_boat_onto_the_pier_and_shore() {
    let mut session = eriv_session();
    assert_eq!(player_position(&session), (20102, 4464, 240));
    // Move west in one-cell steps; the pier ramp must let the player reach the shore.
    for _ in 0..24 {
        let _ = session.move_player(-256, 0);
    }
    let (x, y, _) = player_position(&session);
    assert!(
        x < 18_500,
        "player should reach the shore west of the pier, got ({x},{y})"
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn windowed_preview_start_places_player_on_the_pier() {
    let mut session = eriv_session();
    assert!(
        session
            .place_player_at_named_point("pP_TALK")
            .expect("place")
    );
    let (x, y, z) = player_position(&session);
    assert_eq!((x, y), (19_025, 4_471));
    assert_eq!(z, 256);
    // The same helper is a no-op for an unknown point.
    assert!(
        !session
            .place_player_at_named_point("pNO_SUCH_POINT")
            .expect("place")
    );
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn camera_relative_movement_uses_rotated_yaw_on_real_eriv_pier() {
    let mut session = eriv_session();
    assert!(
        session
            .place_player_at_named_point("pP_TALK")
            .expect("place")
    );
    let start = player_position(&session);

    // With the camera yawed 90 degrees, S moves west (-X) along the pier.
    let camera =
        Camera::new([0.0, 2048.0, 2048.0], [0.0, 0.0, 0.0]).with_yaw(std::f32::consts::FRAC_PI_2);
    let (world_x, world_y) = camera_relative_movement((0.0, 1.0), camera);
    assert!((world_x + 1.0).abs() < 1e-4 && world_y.abs() < 1e-4);
    let step = (
        (world_x * 48.0).round() as i32,
        (world_y * 48.0).round() as i32,
    );
    assert_eq!(step, (-48, 0));

    assert!(
        session.move_player(step.0, step.1),
        "rotated movement must move the player from {:?}",
        start
    );
    let moved = player_position(&session);
    assert_eq!(i32::from(moved.0), i32::from(start.0) - 48);
    assert_eq!(moved.1, start.1);
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn new_game_starts_player_and_allis_on_the_boat_and_starts_ferry_cutscene() {
    let mut session =
        GameSession::new(SessionConfig::new(game_root()).with_seed(0)).expect("session");
    session.load_map("eriv").expect("load eriv");

    // Original `eriv.s` SETUP places P at `pP_START` and ALLIS at
    // `pALLIS_START`, both on the boat. No windowed pier preview placement runs.
    assert_eq!(player_position(&session), (20_102, 4_464, 240));
    let allis = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS");
    assert_eq!(
        (allis.position.x, allis.position.y, allis.position.z),
        (20_097, 4_185, 240)
    );
    assert_eq!(session.flag("gd_PLAYED_INTRO"), None);

    session.tick();
    assert!(
        session.flag("gd_PLAYED_INTRO").is_some(),
        "ErivFerryVig must start on the first tick"
    );
    assert!(session.dialogue().widescreen());
    assert!(session.player_input_locked());
    assert!(
        session.game_snapshot().scripts.pending_job.is_some(),
        "opening ferry cutscene owns the script job"
    );
    assert_eq!(player_position(&session), (20_102, 4_464, 240));
    let allis = session
        .entities()
        .find_character_by_name("ALLIS")
        .expect("ALLIS");
    assert_eq!(
        (allis.position.x, allis.position.y),
        (20_097, 4_185),
        "ALLIS stays on the boat at cutscene start"
    );
    assert_eq!(session.map().expect("world").entry().level, "eriv");
}
