//! Real-data pacing checks for scripted `MoveC`/`MoveCDir` cutscene movement (#122).
//!
//! These tests use the original `eriv`/`faith` maps and named points with
//! scripts disabled so the controller timing is measured directly. `MoveC` /
//! `MoveCDir` use the source approach-controller speeds (2000/2500 units/s),
//! separately from the calibrated ambient AI speeds (480/600 units/s).
use std::path::PathBuf;

use opensoulbringer::ai::normalize_angle;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root")
}

fn point_center(session: &GameSession, name: &str) -> (i32, i32) {
    let point = session
        .map()
        .expect("world")
        .text()
        .spos
        .iter()
        .find(|point| point.id.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("missing spos point {name}"));
    (
        point.x + i32::from(point.size_a) / 2,
        point.y + i32::from(point.size_b) / 2,
    )
}

fn point_angle(session: &GameSession, name: &str) -> f32 {
    session
        .map()
        .expect("world")
        .text()
        .spos
        .iter()
        .find(|point| point.id.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("missing spos point {name}"))
        .angle
}

fn character_state(session: &GameSession, name: &str) -> ((i32, i32), f32) {
    let character = session
        .entities()
        .find_character_by_name(name)
        .unwrap_or_else(|| panic!("missing character {name}"));
    (
        (
            i32::from(character.position.x),
            i32::from(character.position.y),
        ),
        character.facing,
    )
}

fn actor_idle(session: &GameSession, name: &str) -> bool {
    session
        .ai()
        .find_actor_by_name(name)
        .and_then(|id| session.ai().actor(id))
        .is_none_or(|actor| actor.is_idle())
}

fn tick_until_idle(session: &mut GameSession, name: &str, max_ticks: usize) -> usize {
    let mut ticks = 0usize;
    while !actor_idle(session, name) && ticks < max_ticks {
        session.tick();
        ticks += 1;
    }
    assert!(
        actor_idle(session, name),
        "{name} did not reach the markpoint within {max_ticks} ticks; errors={:?}",
        session.script_errors()
    );
    assert_eq!(session.script_errors(), &[]);
    ticks
}

fn run_eriv_road_walk() -> (usize, (i32, i32), u32) {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7).without_scripts())
        .expect("session");
    session.load_map("eriv").expect("load eriv");
    assert!(
        session
            .place_player_at_named_point("pP_TALK")
            .expect("place P at pP_TALK")
    );
    let target = point_center(&session, "pP_END");
    assert_eq!(
        character_state(&session, "P").0,
        point_center(&session, "pP_TALK")
    );
    session
        .execute_action("MoveC", &["P", "pP_END"])
        .expect("MoveC P pP_END");
    let ticks = tick_until_idle(&mut session, "P", 200);
    let ((x, y), facing) = character_state(&session, "P");
    let dx = i64::from(x) - i64::from(target.0);
    let dy = i64::from(y) - i64::from(target.1);
    assert!(
        dx * dx + dy * dy <= 70 * 70,
        "intro road walk stopped outside pP_END arrival radius: end=({x},{y}) target={target:?}"
    );
    (ticks, (x, y), facing.to_bits())
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_eriv_intro_road_walk_reaches_p_end_in_source_time() {
    let first = run_eriv_road_walk();
    let second = run_eriv_road_walk();
    assert_eq!(first, second, "intro road walk must be deterministic");
    let ticks = first.0;
    // pP_TALK center -> pP_END center is ~4872 units. Source scripted walk
    // speed is 2000 units/s = 200 units/tick, so the ~4802-unit trip after the
    // 70-unit arrival radius takes 25 ticks instead of ~101 at the #112 ambient
    // 480 units/s calibration.
    assert!(
        (20..=32).contains(&ticks),
        "intro road walk took {ticks} ticks; expected source scripted pacing (~25 ticks)"
    );
}

fn spawn_barth_at(session: &mut GameSession, point: &str) {
    let (x, y) = point_center(session, point);
    let z = session.map().expect("world").height_at(x, y).unwrap_or(0);
    let mut spawn = CharacterSpawn::new("BARTH", "BARTH");
    spawn.position = WorldPosition::new(x as u16, y as u16, z);
    spawn.facing = 0.0;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn BARTH");
    session
        .execute_action("PlaceC", &["BARTH", point])
        .expect("PlaceC BARTH");
}

fn run_apothecary_leave(run: bool) -> (usize, (i32, i32), u32) {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7).without_scripts())
        .expect("session");
    session.load_map("faith").expect("load faith");
    spawn_barth_at(&mut session, "pBART_FEST");
    let target = point_center(&session, "pBART_LEAVE_FEST");
    let args: &[&str] = if run {
        &["BARTH", "pBART_LEAVE_FEST", "run"]
    } else {
        &["BARTH", "pBART_LEAVE_FEST"]
    };
    session
        .execute_action("MoveCDir", args)
        .expect("MoveCDir BARTH pBART_LEAVE_FEST");
    let ticks = tick_until_idle(&mut session, "BARTH", 300);
    let ((x, y), facing) = character_state(&session, "BARTH");
    let dx = i64::from(x) - i64::from(target.0);
    let dy = i64::from(y) - i64::from(target.1);
    assert!(
        dx * dx + dy * dy <= 70 * 70,
        "apothecary MoveCDir stopped outside pBART_LEAVE_FEST arrival radius: end=({x},{y}) target={target:?}"
    );
    let expected_facing = point_angle(&session, "pBART_LEAVE_FEST");
    assert!(
        normalize_angle(facing - expected_facing).abs() < 1e-3,
        "MoveCDir must apply the named point arrival angle: {facing} vs {expected_facing}"
    );
    (ticks, (x, y), facing.to_bits())
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_faith_apothecary_leaving_town_reaches_markpoint_in_source_time() {
    let first = run_apothecary_leave(false);
    let second = run_apothecary_leave(false);
    assert_eq!(
        first, second,
        "apothecary cutscene move must be deterministic"
    );
    let walk_ticks = first.0;
    // pBART_FEST center -> pBART_LEAVE_FEST center is ~6192 units; with the
    // 70-unit arrival radius, source scripted walk (200 units/tick) takes 31
    // ticks (~3.1 s) instead of ~128 ticks at the old ambient calibration.
    assert!(
        (25..=40).contains(&walk_ticks),
        "apothecary walk took {walk_ticks} ticks; expected source scripted pacing (~31 ticks)"
    );

    let run = run_apothecary_leave(true);
    assert_eq!(
        run,
        run_apothecary_leave(true),
        "run move must be deterministic"
    );
    let run_ticks = run.0;
    // Source scripted run is 2500 units/s = 250 units/tick: ~25 ticks.
    assert!(
        (20..=32).contains(&run_ticks),
        "apothecary run took {run_ticks} ticks; expected source scripted run pacing (~25 ticks)"
    );
    assert!(
        run_ticks < walk_ticks,
        "scripted run ({run_ticks}) must be faster than scripted walk ({walk_ticks})"
    );
}
