//! World interaction model and window-input tests.
//!
//! Real-data tests are ignored by default. Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test world_interaction -- --ignored --nocapture

#[path = "world_common.rs"]
mod common;

use std::fs;

use common::Fixture;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::screens::{ScreenInput, screen_input_for_actions};
use opensoulbringer::app::window::{
    LmbWorldHover, WorldClickOutcome, execute_world_context_click, world_hover_at_cursor,
};
use opensoulbringer::entity::{Alignment, CharacterSpawn, DoorState, WorldPosition};
use opensoulbringer::render3d::default_camera;
use opensoulbringer::renderer::output_to_ui_point;
use opensoulbringer::session::{
    ContainerRef, GameSession, SessionConfig, WORLD_INTERACT_RANGE, WorldInteractionOutcome,
    WorldTarget, WorldTargetKind,
};
use winit::keyboard::KeyCode;

fn obj_line(
    bucket: u8,
    id: &str,
    class: u16,
    durability: i32,
    weight: i32,
    value: i32,
    max_stack: u8,
    container: bool,
) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = "na0001".to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = weight.to_string();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[29] = if container {
        "1".to_owned()
    } else {
        "0".to_owned()
    };
    tokens[30] = if container {
        "500".to_owned()
    } else {
        "0".to_owned()
    };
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

fn write_synthetic_interaction_data(fixture: &Fixture) {
    let obj = [
        obj_line(1, "fish", 2, 100, 1, 3, 50, false),
        obj_line(1, "sack", 0, 0, 2, 5, 1, true),
        obj_line(1, "stone", 0, 0, 5, 1, 10, false),
        obj_line(1, "allis_key", 1, 0, 1, 100, 1, false),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &obj);
    fixture.write_text(
        "data/nwobj.dat",
        concat!(
            "2\r\n",
            "fish f1 demo 1 300 400 0 1 0 100\r\n",
            "sack s1 demo 1 500 600 0 1 2 100\r\n",
            "\tfish f2 1 100\r\n",
            "\tstone st1 2 100\r\n",
        ),
    );
}

fn session_with_fixture(fixture: &Fixture, seed: u64) -> GameSession {
    write_synthetic_interaction_data(fixture);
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

fn has_item(session: &GameSession, object_id: &str) -> bool {
    session
        .character_inventory("P")
        .expect("player inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), object_id)
        .expect("find item")
        .is_some()
}

fn object_id(session: &GameSession, name: &str) -> opensoulbringer::entity::ObjectId {
    session
        .entities()
        .objects_named(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("object {name} not found"))
        .id
}

fn add_synthetic_key(session: &mut GameSession) {
    session
        .execute_action("AwardOb", &["P", "allis_key", "Allis Ham's Key"])
        .expect("award key");
}

fn lock_demo_door_with_key(session: &mut GameSession) {
    let door = session
        .entities_mut()
        .door_by_map_name_mut("demo", "d1")
        .expect("d1");
    door.state = DoorState::Locked;
    door.closed_ratio = 1.0;
    if !door.keys.iter().any(|key| key == "allis_key") {
        door.keys.push("allis_key".to_owned());
    }
}

#[test]
fn targeting_is_nearest_and_tie_break_is_deterministic() {
    let fixture = Fixture::new();
    let mut a = session_with_fixture(&fixture, 1);
    let mut b = session_with_fixture(&fixture, 1);
    place_player(&mut a, 300, 380);
    place_player(&mut b, 300, 380);
    let first = a.world_targets_in_range();
    let second = b.world_targets_in_range();
    assert_eq!(first, second, "target list must be deterministic");
    let nearest = a.nearest_world_target().expect("nearest target");
    assert_eq!(nearest.kind(), WorldTargetKind::Object);
    assert_eq!(nearest.name(), "f1");
    assert_eq!(nearest.display_name(), "fish");
    assert!(nearest.distance() <= WORLD_INTERACT_RANGE);
    assert!(a.refresh_world_target().is_some());
    assert_eq!(a.world_target().map(WorldTarget::name), Some("f1"));
    // Moved far away: no targets and selection state clears.
    place_player(&mut a, 2000, 2000);
    assert!(a.nearest_world_target().is_none());
    assert!(a.refresh_world_target().is_none());
    assert!(a.world_target().is_none());
}

#[test]
fn pickup_drop_examine_and_status_messages_work() {
    let fixture = Fixture::new();
    let mut session = session_with_fixture(&fixture, 2);
    place_player(&mut session, 300, 380);

    let examined = session.examine_nearest_world();
    match &examined {
        WorldInteractionOutcome::Examined { name, .. } => assert_eq!(name, "fish"),
        other => panic!("expected examine, got {other:?}"),
    }
    assert!(examined.message().contains("fish"));
    let fish_id = object_id(&session, "f1");
    assert!(
        session
            .entities()
            .object(fish_id)
            .expect("fish object")
            .is_identified()
    );

    let picked = session.interact_nearest_world();
    match &picked {
        WorldInteractionOutcome::PickedUp {
            item_type, count, ..
        } => {
            assert_eq!(item_type, "fish");
            assert_eq!(*count, 1);
        }
        other => panic!("expected pickup, got {other:?}"),
    }
    assert!(picked.message().contains("Picked up fish"));
    assert!(has_item(&session, "fish"));
    assert!(session.entities().objects_named("f1").is_empty());

    let dropped = session.drop_inventory_item("P", "fish");
    match &dropped {
        WorldInteractionOutcome::Dropped { item_type, .. } => assert_eq!(item_type, "fish"),
        other => panic!("expected drop, got {other:?}"),
    }
    assert!(dropped.message().contains("Dropped fish"));
    assert!(!has_item(&session, "fish"));
    let targets = session.world_targets_in_range();
    assert!(
        targets
            .iter()
            .any(|target| matches!(target, WorldTarget::WorldItem { .. })),
        "dropped fish must be a world item target: {targets:?}"
    );
    let picked_again = session.interact_nearest_world();
    assert!(matches!(
        picked_again,
        WorldInteractionOutcome::PickedUp { .. }
    ));
    assert!(has_item(&session, "fish"));

    let inv_examined = session.examine_inventory_item("P", "fish");
    assert!(matches!(
        inv_examined,
        WorldInteractionOutcome::Examined { .. }
    ));
    let found = session
        .character_inventory("P")
        .expect("P")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), "fish")
        .expect("find")
        .expect("fish id");
    assert!(
        session
            .items()
            .get_active(found)
            .expect("fish")
            .is_examined()
    );
}

#[test]
fn container_search_take_and_take_all_follow_inventory_rules() {
    let fixture = Fixture::new();
    let mut session = session_with_fixture(&fixture, 3);
    place_player(&mut session, 500, 580);

    let opened = session.interact_nearest_world();
    let view = match &opened {
        WorldInteractionOutcome::ContainerOpened { view } => view.clone(),
        other => panic!("expected container open, got {other:?}"),
    };
    assert_eq!(view.display_name, "sack");
    assert_eq!(view.items.len(), 2);
    assert_eq!(view.items[0].item_type, "fish");
    assert_eq!(view.items[1].item_type, "stone");
    assert_eq!(view.items[1].count, 2);
    assert!(session.open_container().is_some());

    let took_fish = session.take_container_item(view.container, "fish");
    match &took_fish {
        WorldInteractionOutcome::TookItem {
            item_type, count, ..
        } => {
            assert_eq!(item_type, "fish");
            assert_eq!(*count, 1);
        }
        other => panic!("expected took item, got {other:?}"),
    }
    assert!(took_fish.message().contains("from sack"));
    assert!(has_item(&session, "fish"));
    let remaining = session
        .container_view(ContainerRef::EntityObject(object_id(&session, "s1")))
        .expect("view");
    assert_eq!(remaining.items.len(), 1);
    assert_eq!(remaining.items[0].item_type, "stone");

    let looted = session.loot_container(view.container);
    match &looted {
        WorldInteractionOutcome::TookAll {
            taken, remaining, ..
        } => {
            assert_eq!(taken.len(), 1);
            assert_eq!(taken[0].item_type, "stone");
            assert_eq!(*remaining, 0);
        }
        other => panic!("expected take-all, got {other:?}"),
    }
    assert!(has_item(&session, "stone"));
    let empty = session
        .container_view(ContainerRef::EntityObject(object_id(&session, "s1")))
        .expect("view");
    assert!(empty.items.is_empty());
    let empty_outcome = session.take_all_from_container(view.container);
    assert!(matches!(
        empty_outcome,
        WorldInteractionOutcome::TookAll { ref taken, remaining: 0, .. } if taken.is_empty()
    ));
    // Container object itself remains; its children are gone.
    assert!(session.entities().objects_named("s1").len() == 1);
    assert!(
        session
            .entities()
            .object(object_id(&session, "s1"))
            .expect("s1")
            .child_ids()
            .is_empty()
    );
}

#[test]
fn door_key_use_unlocks_via_e_key_q_and_item_use() {
    let fixture = Fixture::new();
    let mut session = session_with_fixture(&fixture, 4);
    lock_demo_door_with_key(&mut session);
    add_synthetic_key(&mut session);
    place_player(&mut session, 120, 300);

    // E/default interaction on the locked door unlocks it with the held key.
    let door_target = session
        .world_targets_in_range()
        .into_iter()
        .find(|target| matches!(target, WorldTarget::Door { .. }))
        .expect("door target");
    let outcome = session.interact_with_world_target(&door_target);
    match &outcome {
        WorldInteractionOutcome::DoorUnlocked { name, state, key } => {
            assert_eq!(name, "d1");
            assert_eq!(*state, DoorState::Open);
            assert_eq!(key, "allis_key");
        }
        other => panic!("expected unlocked door, got {other:?}"),
    }
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Open
    );

    // Q/use-key path on a newly locked door.
    lock_demo_door_with_key(&mut session);
    let outcome = session.use_key_on_nearest_door();
    assert!(matches!(
        outcome,
        WorldInteractionOutcome::DoorUnlocked { .. }
    ));
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Open
    );

    // Missing key reports a locked door without changing state.
    let key_item = session
        .character_inventory("P")
        .expect("P")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), "allis_key")
        .expect("lookup")
        .expect("key");
    session.drop_item_id("P", key_item, WorldPosition::new(120, 300, 0));
    lock_demo_door_with_key(&mut session);
    let locked = session.use_key_on_nearest_door();
    match &locked {
        WorldInteractionOutcome::DoorLocked { name, key_hint } => {
            assert_eq!(name, "d1");
            assert_eq!(key_hint.as_deref(), Some("allis_key"));
        }
        other => panic!("expected locked door, got {other:?}"),
    }
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Locked
    );

    // Item-use key hook (`use_item`) unlocks the nearest matching locked door.
    add_synthetic_key(&mut session);
    lock_demo_door_with_key(&mut session);
    let used = session.use_item("P", "allis_key").expect("use key");
    assert!(used.is_some_and(|outcome| outcome.applied));
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Open
    );
}

#[test]
fn container_and_removed_objects_persist_across_save_load() {
    let fixture = Fixture::new();
    let mut session = session_with_fixture(&fixture, 5);
    // Pick up the loose fish and empty the sack.
    place_player(&mut session, 300, 380);
    assert!(matches!(
        session.interact_nearest_world(),
        WorldInteractionOutcome::PickedUp { .. }
    ));
    place_player(&mut session, 500, 580);
    let opened = session.interact_nearest_world();
    let container = match opened {
        WorldInteractionOutcome::ContainerOpened { view } => view.container,
        other => panic!("expected container, got {other:?}"),
    };
    assert!(matches!(
        session.take_all_from_container(container),
        WorldInteractionOutcome::TookAll { .. }
    ));
    // Drop the loose fish back into the world and unlock the door.
    let dropped = session.drop_inventory_item("P", "fish");
    assert!(matches!(dropped, WorldInteractionOutcome::Dropped { .. }));
    lock_demo_door_with_key(&mut session);
    add_synthetic_key(&mut session);
    place_player(&mut session, 120, 300);
    assert!(matches!(
        session.use_key_on_nearest_door(),
        WorldInteractionOutcome::DoorUnlocked { .. }
    ));

    let save_dir = fixture.path("interaction_save");
    session.save_to_path(&save_dir).expect("save");

    let mut reloaded = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(99)
            .without_scripts(),
    )
    .expect("reload session");
    reloaded.load_from_path(&save_dir).expect("load save");
    assert!(reloaded.script_errors().is_empty());
    // Removed top-level fish and container children are suppressed.
    assert!(reloaded.entities().objects_named("f1").is_empty());
    let sack = reloaded
        .entities()
        .objects_named("s1")
        .into_iter()
        .next()
        .expect("sack respawned");
    assert!(
        sack.child_ids().is_empty(),
        "taken children must stay removed"
    );
    // Player inventory survived.
    assert!(has_item(&reloaded, "stone"));
    assert!(!has_item(&reloaded, "fish"));
    // Dropped fish is a world item and can be picked up after load.
    place_player(&mut reloaded, 500, 580);
    let targets = reloaded.world_targets_in_range();
    let world_fish = targets
        .iter()
        .find_map(|target| match target {
            WorldTarget::WorldItem {
                id, display_name, ..
            } if display_name == "fish" => Some(*id),
            _ => None,
        })
        .expect("dropped fish world item");
    let outcome = reloaded.pickup_world_item(world_fish);
    assert!(matches!(
        outcome,
        WorldInteractionOutcome::PickedUp { ref item_type, .. } if item_type == "fish"
    ));
    assert!(has_item(&reloaded, "fish"));
    // Door state persisted.
    assert_eq!(
        reloaded
            .entities()
            .door_by_map_name("demo", "d1")
            .expect("d1")
            .state,
        DoorState::Open
    );
}

#[test]
fn window_input_bindings_cover_world_interaction_actions() {
    let map = BindingMap::original();
    assert!(map.is_bound(InputAction::Interact, KeyCode::KeyE));
    assert!(map.is_bound(InputAction::Examine, KeyCode::KeyX));
    assert!(map.is_bound(InputAction::TakeAll, KeyCode::KeyG));
    assert!(map.is_bound(InputAction::UseKey, KeyCode::KeyQ));
    assert!(map.is_bound(InputAction::Drop, KeyCode::KeyB));
    for action in [
        InputAction::Interact,
        InputAction::Examine,
        InputAction::TakeAll,
        InputAction::UseKey,
        InputAction::Drop,
    ] {
        assert!(InputAction::all().contains(&action));
        assert_eq!(InputAction::parse_name(&action.name()), Some(action));
    }
    for action in [
        InputAction::Interact,
        InputAction::Examine,
        InputAction::TakeAll,
        InputAction::UseKey,
        InputAction::Drop,
    ] {
        assert_eq!(
            screen_input_for_actions(&[action]),
            None,
            "world interaction action {action:?} must not be consumed by menu screens"
        );
    }
    assert_eq!(
        screen_input_for_actions(&map.actions_for_key(KeyCode::KeyE)),
        Some(ScreenInput::Equip),
        "E equips only while the inventory screen is open"
    );
    assert!(
        WorldInteractionOutcome::NoTarget {
            range: WORLD_INTERACT_RANGE
        }
        .message()
        .contains("Nothing nearby")
    );
}

// ---------------------------------------------------------------------------
// Ignored original-data acceptance test
// ---------------------------------------------------------------------------

fn game_root() -> std::path::PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_ferryman_house_search_fish_key_and_door_unlock() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert!(session.script_errors().is_empty());

    // The ferryman-house loose fish `erfish` is an NWOBJ entity object.
    let fish_object = find_object(&session, "erfish").clone();
    let fish_x = fish_object.x;
    let fish_y = fish_object.y;
    place_player(&mut session, fish_x, fish_y);
    let pickup = session.interact_nearest_world();
    match &pickup {
        WorldInteractionOutcome::PickedUp { item_type, .. } => {
            assert_eq!(item_type, "fish");
        }
        other => panic!("expected fish pickup, got {other:?}"),
    }
    assert!(has_item(&session, "fish"));
    assert!(session.entities().objects_named("erfish").is_empty());

    // Search the ferryman-house container `erstone` and take/take-all its items.
    let sack_object = find_object(&session, "erstone").clone();
    let sack_x = sack_object.x;
    let sack_y = sack_object.y;
    place_player(&mut session, sack_x, sack_y);
    let opened = session.interact_nearest_world();
    let container = match opened {
        WorldInteractionOutcome::ContainerOpened { view } => {
            assert_eq!(view.display_name, "sack");
            assert!(!view.items.is_empty(), "erstone sack should contain stones");
            view.container
        }
        other => panic!("expected sack search, got {other:?}"),
    };
    let take_one = session.take_container_index(container, 0);
    match &take_one {
        WorldInteractionOutcome::TookItem { item_type, .. } => {
            assert_eq!(item_type, "big_stone");
        }
        other => panic!("expected take one stone, got {other:?}"),
    }
    let looted = session.take_all_from_container(container);
    match &looted {
        WorldInteractionOutcome::TookAll {
            taken, remaining, ..
        } => {
            assert!(!taken.is_empty());
            assert_eq!(*remaining, 0);
        }
        other => panic!("expected take-all stones, got {other:?}"),
    }

    // Award Allis Ham's Key, lock the real Allis/Ferryman door `dallis`, and
    // unlock it through the world interaction / key path.
    session
        .execute_action("AwardOb", &["P", "allis_key", "Allis Ham's Key"])
        .expect("award allis_key");
    let door_id = {
        let door = session
            .entities_mut()
            .door_by_map_name_mut("eriv", "dallis")
            .expect("dallis door");
        if !door
            .keys
            .iter()
            .any(|key| key.eq_ignore_ascii_case("allis_key"))
        {
            door.keys.push("allis_key".to_owned());
        }
        door.state = DoorState::Locked;
        door.closed_ratio = 1.0;
        door.id
    };
    let door = session.entities().door(door_id).expect("door").clone();
    let component = door
        .components
        .iter()
        .find(|component| component.closed_position != [0, 0, 0])
        .expect("door component");
    let door_x = component.closed_position[0].min(u32::from(u16::MAX)) as u16;
    let door_y = component.closed_position[2].min(u32::from(u16::MAX)) as u16;
    place_player(&mut session, door_x, door_y);

    let target = session
        .world_targets_in_range()
        .into_iter()
        .find(|target| matches!(target, WorldTarget::Door { .. }))
        .expect("dallis door target");
    let unlocked = session.interact_with_world_target(&target);
    match &unlocked {
        WorldInteractionOutcome::DoorUnlocked { name, state, key } => {
            assert_eq!(name, "dallis");
            assert_eq!(*state, DoorState::Open);
            assert_eq!(key, "allis_key");
        }
        other => panic!("expected dallis unlocked, got {other:?}"),
    }
    assert_eq!(
        session
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Open
    );

    // Persist and reload: fish/stones stay in inventory, removed objects stay
    // removed, and the door stays open.
    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_world_interaction_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("save");
    let mut reloaded =
        GameSession::new(SessionConfig::new(&root).with_seed(2)).expect("reload session");
    reloaded.load_from_path(&out_dir).expect("load");
    assert!(has_item(&reloaded, "fish"));
    assert!(has_item(&reloaded, "big_stone"));
    assert!(reloaded.entities().objects_named("erfish").is_empty());
    assert_eq!(
        reloaded
            .entities()
            .door_by_map_name("eriv", "dallis")
            .expect("dallis")
            .state,
        DoorState::Open
    );
    let _ = fs::remove_dir_all(&out_dir);
}

fn find_object<'a>(session: &'a GameSession, name: &str) -> &'a opensoulbringer::entity::Object {
    session
        .entities()
        .objects_named(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("object {name} not found"))
}

fn spawn_near(
    session: &mut GameSession,
    name: &str,
    x: u16,
    y: u16,
) -> opensoulbringer::entity::CharacterId {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, z);
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn screen_pointer_for_world(
    session: &GameSession,
    world_point: [f32; 3],
) -> ((f32, f32), opensoulbringer::render3d::Camera) {
    let camera = default_camera(session.map().expect("world"));
    let anchor =
        opensoulbringer::app::terrain::project_world_position(camera, (640, 480), world_point)
            .expect("project world point");
    let canvas = output_to_ui_point(anchor[0], anchor[1], 640, 480);
    (
        (
            canvas.0,
            canvas.1 - opensoulbringer::app::terrain::TARGET_SCREEN_Y_OFFSET,
        ),
        camera,
    )
}

#[test]
fn lmb_context_clicks_pickup_talk_fight_and_cutscene_suppression() {
    let fixture = Fixture::new();
    let mut session = session_with_fixture(&fixture, 21);
    place_player(&mut session, 300, 380);
    let world_height = session
        .map()
        .and_then(|world| world.height_at(300, 400))
        .unwrap_or(0) as f32;

    // Object context: hover the fish object and pick it up.
    let ((px, py), camera) = screen_pointer_for_world(&session, [300.0, 400.0, world_height]);
    let hover =
        world_hover_at_cursor(&session, camera, (640, 480), (px, py), 30.0).expect("fish hover");
    assert!(matches!(hover, LmbWorldHover::Target { .. }));
    assert_eq!(
        hover.hover_target(),
        opensoulbringer::app::parity::HoverTarget::UsableObject
    );
    let outcome = execute_world_context_click(
        &mut session,
        Some(&hover),
        hover.cursor_state(false, false).click_action(),
        false,
    );
    assert!(matches!(
        outcome,
        WorldClickOutcome::Interaction {
            outcome: WorldInteractionOutcome::PickedUp { .. },
            ..
        }
    ));
    assert!(has_item(&session, "fish"));

    // Talk context: neutral character posts the interaction topic.
    let ally = spawn_near(&mut session, "ALLY", 300, 400);
    place_player(&mut session, 300, 380);
    let ((px, py), camera) = screen_pointer_for_world(&session, [300.0, 400.0, world_height]);
    let hover =
        world_hover_at_cursor(&session, camera, (640, 480), (px, py), 30.0).expect("ally hover");
    assert!(matches!(
        hover,
        LmbWorldHover::Character {
            attackable: false,
            ..
        }
    ));
    let talk = execute_world_context_click(
        &mut session,
        Some(&hover),
        hover.cursor_state(false, false).click_action(),
        false,
    );
    assert!(matches!(
        talk,
        WorldClickOutcome::Interaction {
            outcome: WorldInteractionOutcome::Talked { ref target_name, .. },
            ..
        } if target_name == "ALLY"
    ));

    // Fight context: hostile character selects and attacks.
    session
        .entities_mut()
        .character_by_name_mut("ALLY")
        .expect("ALLY")
        .ai
        .alignment = Some(Alignment::Bad);
    let hover =
        world_hover_at_cursor(&session, camera, (640, 480), (px, py), 30.0).expect("hostile hover");
    assert_eq!(
        hover.hover_target(),
        opensoulbringer::app::parity::HoverTarget::AttackableCharacter
    );
    let action = hover.cursor_state(false, false).click_action();
    let attack = execute_world_context_click(&mut session, Some(&hover), action, false);
    assert!(matches!(attack, WorldClickOutcome::Attack { .. }));
    assert_eq!(session.combat_target(), Some(ally));

    // Cutscene suppression: the same click does nothing.
    let before = session.game_snapshot();
    let blocked = execute_world_context_click(&mut session, Some(&hover), action, true);
    assert_eq!(blocked, WorldClickOutcome::Disabled);
    assert_eq!(session.game_snapshot(), before);
}
