//! Traversal wiring tests: map-arrival lifecycle, cart interaction/riding,
//! door state coherence, window transition model, and a deterministic
//! multi-map route with save/load.

#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::play_model::WindowMapModel;
use opensoulbringer::app::screens::{ScreenInput, screen_input_for_actions};
use opensoulbringer::entity::{DoorState, WorldPosition};
use opensoulbringer::session::{
    GameSession, SessionConfig, WorldInteractionOutcome, WorldTargetKind,
};
use winit::keyboard::KeyCode;

fn obj_line(id: &str) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = "1".to_owned();
    tokens[2] = "na0001".to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[6] = "0".to_owned();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = "100".to_owned();
    tokens[26] = "1".to_owned();
    tokens[27] = "3".to_owned();
    tokens[28] = "50".to_owned();
    tokens[29] = "0".to_owned();
    tokens[30] = "0".to_owned();
    tokens[31] = "25".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "0".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn write_item_data(fixture: &Fixture) {
    fixture.write_text("data/obj.dat", &obj_line("token"));
}

fn write_route_maps(fixture: &Fixture) {
    // demo <-> thard with a same-map teleport on demo.
    fixture.write_text(
        "levels/demo/tele.dat",
        concat!(
            "100,100,0.0,64,64\r\n",
            "DM_to_thard\r\n",
            "t_TD_TP\r\n",
            "400,400,0.0,64,64\r\n",
            "DM_same_out\r\n",
            "m_DM_start\r\n",
            "100,200,0.0,64,64\r\n",
            "DM_hut_out\r\n",
            "NULL\r\n",
        ),
    );
    fixture.write_text(
        "levels/thard/spos.dat",
        "200,200,0.0,64,64\r\nTD_TP\r\nNULL\r\n",
    );
    fixture.write_text(
        "levels/thard/tele.dat",
        concat!(
            "64,64,0.0,64,64\r\n",
            "TD_to_demo\r\n",
            "t_DM_hut_out\r\n",
            "300,300,0.0,64,64\r\n",
            "TD_RETURN\r\n",
            "t_DM_hut_out\r\n",
        ),
    );
}

fn write_route_data(fixture: &Fixture) {
    write_item_data(fixture);
    write_route_maps(fixture);
}

fn session_without_scripts(fixture: &Fixture, seed: u64) -> GameSession {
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

fn player_xy(session: &GameSession) -> (u16, u16) {
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("player P");
    (player.position.x, player.position.y)
}

fn has_item(session: &GameSession, object_id: &str) -> bool {
    session
        .character_inventory("P")
        .expect("player inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), object_id)
        .expect("find item")
        .is_some()
}

#[test]
fn multi_map_route_keeps_inventory_arrival_fade_and_save_load_state() {
    let fixture = Fixture::new();
    write_route_data(&fixture);
    let mut session = session_without_scripts(&fixture, 11);
    assert_eq!(session.map().expect("map").entry().level, "demo");
    session
        .execute_action("AwardOb", &["P", "token", "Token"])
        .expect("award token");
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .gold = 77;

    // One tick initializes the first-seen teleport rectangle, then walking
    // into the cross-map trigger travels demo -> thard.
    session.tick();
    place_player(&mut session, 120, 120);
    session.tick();
    assert_eq!(session.map().expect("map").entry().level, "thard");
    let arrival = session.last_map_arrival().expect("arrival").clone();
    assert_eq!(arrival.from_map, "demo");
    assert_eq!(arrival.to_map, "thard");
    assert_eq!(arrival.entry, "t_TD_TP");
    assert!(arrival.fade_started);
    assert!(session.presentation().fade.active);
    assert_eq!(session.presentation().fade.level, 100);
    assert!(has_item(&session, "token"), "inventory survives travel");
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        77
    );

    // Destination trigger suppression keeps the player on thard.
    for _ in 0..5 {
        session.tick();
    }
    assert_eq!(session.map().expect("map").entry().level, "thard");

    // Named teleport returns to demo and preserves inventory/gold.
    let outcome = session
        .trigger_named_teleport("P", "TD_RETURN", "t_DM_hut_out", None)
        .expect("return teleport");
    assert_eq!(outcome.from_map, "thard");
    assert_eq!(outcome.to_map, "demo");
    assert_eq!(outcome.entry, "t_DM_hut_out");
    assert_eq!(session.map().expect("map").entry().level, "demo");
    assert!(has_item(&session, "token"));
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        77
    );
    assert_eq!(
        session.last_map_arrival().map(|a| a.to_map.as_str()),
        Some("demo")
    );
    for _ in 0..5 {
        session.tick();
    }
    assert_eq!(session.map().expect("map").entry().level, "demo");

    // Open a door at a known spot, then save/reload the route state.
    place_player(&mut session, 120, 300);
    assert!(matches!(
        session.interact_nearest_world(),
        WorldInteractionOutcome::DoorOpened { .. }
    ));
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Open
    );
    let saved_position = player_xy(&session);
    let save_dir = fixture.path("route_save");
    session.save_to_path(&save_dir).expect("save route");

    let mut reloaded = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(99)
            .without_scripts(),
    )
    .expect("reload session");
    reloaded.load_from_path(&save_dir).expect("load route");
    assert_eq!(reloaded.map().expect("map").entry().level, "demo");
    assert_eq!(player_xy(&reloaded), saved_position);
    assert!(has_item(&reloaded, "token"));
    assert_eq!(
        reloaded.character_inventory("P").expect("P inventory").gold,
        77
    );
    assert_eq!(
        reloaded
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Open
    );
    assert_eq!(
        reloaded.last_map_arrival().map(|a| a.to_map.as_str()),
        Some("demo")
    );
    // Reloaded position does not immediately bounce on the next tick.
    reloaded.tick();
    assert_eq!(reloaded.map().expect("map").entry().level, "demo");
}

#[test]
fn cart_targets_board_ride_and_carry_the_player() {
    let fixture = Fixture::new();
    fixture.write_text("levels/demo/rtr.dat", "100,100,ewcart\r\ncart1\r\n;\r\n");
    let mut session = session_without_scripts(&fixture, 21);
    let carts = session.cart_positions();
    assert_eq!(carts.len(), 1);
    assert_eq!(carts[0].id, 1);
    assert_eq!(carts[0].name.as_deref(), Some("cart1"));
    assert_eq!(carts[0].position, Some((100, 100)));
    assert_eq!(session.cart_position(1), Some((100, 100)));

    place_player(&mut session, 120, 120);
    let target = session.refresh_world_target().expect("cart target");
    assert_eq!(target.kind(), WorldTargetKind::Cart);
    assert_eq!(target.name(), "cart1");
    let boarded = session.interact_nearest_world();
    match &boarded {
        WorldInteractionOutcome::CartBoarded { id, name } => {
            assert_eq!(*id, 1);
            assert_eq!(name, "cart1");
        }
        other => panic!("expected cart board, got {other:?}"),
    }
    assert!(boarded.message().contains("cart1"));
    assert_eq!(session.riding_cart(), Some(1));
    assert_eq!(player_xy(&session), (100, 100));

    // Script MoveCart carries the rider.
    session
        .execute_action("MoveCart", &["1", "s"])
        .expect("move cart");
    assert_eq!(session.cart_position(1), Some((100, 356)));
    assert_eq!(player_xy(&session), (100, 356));

    // Window movement keys move the ridden cart through move_player.
    assert!(session.move_player(64, 0));
    assert_eq!(session.cart_position(1), Some((164, 356)));
    assert_eq!(player_xy(&session), (164, 356));

    // Interacting again leaves the cart at its current position.
    let left = session.interact_with_cart(1);
    assert!(matches!(
        left,
        WorldInteractionOutcome::CartLeft { id: 1, .. }
    ));
    assert_eq!(session.riding_cart(), None);
    assert_eq!(player_xy(&session), (164, 356));
}

#[test]
fn door_toggle_open_keys_and_window_input_are_coherent() {
    let fixture = Fixture::new();
    let mut session = session_without_scripts(&fixture, 31);
    {
        let door = session
            .entities_mut()
            .door_by_map_name_mut("demo", "d1")
            .expect("d1");
        door.state = DoorState::Closed;
        door.closed_ratio = 1.0;
    }
    place_player(&mut session, 120, 300);

    // #79 E interaction opens and closes with coherent closed ratio.
    let opened = session.interact_nearest_world();
    assert!(matches!(
        opened,
        WorldInteractionOutcome::DoorOpened {
            state: DoorState::Open,
            ..
        }
    ));
    let door = session
        .entities()
        .door_by_map_name("demo", "d1")
        .expect("d1");
    assert_eq!(door.state, DoorState::Open);
    assert_eq!(door.closed_ratio, 0.0);

    let closed = session.interact_nearest_world();
    assert!(matches!(
        closed,
        WorldInteractionOutcome::DoorClosed {
            state: DoorState::Closed,
            ..
        }
    ));
    let door = session
        .entities()
        .door_by_map_name("demo", "d1")
        .expect("d1");
    assert_eq!(door.state, DoorState::Closed);
    assert_eq!(door.closed_ratio, 1.0);

    // Traversal API toggle/open return coherent state and ratio too.
    let toggled = session.toggle_nearest_door(1200).expect("toggle");
    assert_eq!(toggled.state, DoorState::Open);
    let door = session
        .entities()
        .door_by_map_name("demo", "d1")
        .expect("d1");
    assert_eq!(door.state, DoorState::Open);
    assert_eq!(door.closed_ratio, 0.0);

    let opened = session.open_nearest_door(1200).expect("open");
    assert_eq!(opened.state, DoorState::Open);
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .closed_ratio,
        0.0
    );

    // Window input keeps E as the unified interact/use key in the world. The
    // inventory screen intentionally consumes E for equip.
    let bindings = BindingMap::original();
    assert!(bindings.is_bound(InputAction::Interact, KeyCode::KeyE));
    assert_eq!(
        screen_input_for_actions(&[InputAction::Interact]),
        None
    );
    assert_eq!(
        screen_input_for_actions(&bindings.actions_for_key(KeyCode::KeyE)),
        Some(ScreenInput::Equip)
    );
}

#[test]
fn window_map_model_reports_cross_map_and_same_map_arrivals() {
    let fixture = Fixture::new();
    write_route_data(&fixture);
    let mut session = session_without_scripts(&fixture, 41);
    let mut model = WindowMapModel::new();
    model.sync(&session);
    assert_eq!(model.current_map(), Some("demo"));
    let idle = model.observe(&session);
    assert!(!idle.map_changed);
    assert!(idle.arrival.is_none());
    assert!(idle.status.is_none());

    // Cross-map teleport through the tick loop. Tick once first so the
    // teleport tracker records the starting rectangle.
    session.tick();
    place_player(&mut session, 120, 120);
    session.tick();
    let cross = model.observe(&session);
    assert!(cross.map_changed);
    assert!(cross.needs_world_refresh());
    let arrival = cross.arrival.as_ref().expect("cross-map arrival");
    assert_eq!(arrival.from_map, "demo");
    assert_eq!(arrival.to_map, "thard");
    assert!(
        cross
            .status
            .as_deref()
            .is_some_and(|line| line.contains("thard"))
    );
    let after = model.observe(&session);
    assert!(!after.map_changed);
    assert!(after.arrival.is_none());

    // Fade hook runs to transparent over MAP_ARRIVAL_FADE_TICKS.
    assert!(session.presentation().fade.active);
    let fade_ticks = opensoulbringer::session::MAP_ARRIVAL_FADE_TICKS;
    for _ in 0..fade_ticks {
        session.tick();
    }
    assert!(!session.presentation().fade.active);
    assert_eq!(session.presentation().fade.level, 0);

    // Same-map teleport keeps the map id, reports an arrival, and requests a
    // camera sync rather than a terrain rebuild.
    let mut same = session_without_scripts(&fixture, 42);
    let mut same_model = WindowMapModel::new();
    same_model.sync(&same);
    same.tick();
    place_player(&mut same, 420, 420);
    same.tick();
    assert_eq!(same.map().expect("map").entry().level, "demo");
    let same_obs = same_model.observe(&same);
    assert!(!same_obs.map_changed);
    assert!(same_obs.needs_camera_sync());
    let arrival = same_obs.arrival.expect("same-map arrival");
    assert!(arrival.is_same_map());
    assert_eq!(arrival.entry, "m_DM_start");
    assert!(
        same_obs
            .status
            .as_deref()
            .is_some_and(|line| line.contains("DM_start"))
    );
    assert_eq!(player_xy(&same), (132, 232));
}
