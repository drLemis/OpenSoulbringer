//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::fs;
use crate::common::Fixture;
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

fn game_root() -> std::path::PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn find_object<'a>(session: &'a GameSession, name: &str) -> &'a opensoulbringer::entity::Object {
    session
        .entities()
        .objects_named(name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("object {name} not found"))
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
