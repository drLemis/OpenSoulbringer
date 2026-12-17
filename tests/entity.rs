use std::collections::BTreeMap;

use opensoulbringer::entity::*;

#[derive(Debug, Default)]
struct TestContext {
    map: Option<String>,
    positions: BTreeMap<String, NamedPosition>,
    areas: BTreeMap<String, Vec<(u16, u16, u16, u16)>>,
    carts: BTreeMap<u32, (u16, u16)>,
    heights: BTreeMap<(u16, u16), i32>,
    default_height: Option<i32>,
    flags: BTreeMap<String, i64>,
    messages: Vec<EntityMessage>,
}

impl TestContext {
    fn with_map(map: &str) -> Self {
        Self {
            map: Some(map.to_owned()),
            ..Self::default()
        }
    }

    fn add_area(&mut self, name: &str, rects: &[(u16, u16, u16, u16)]) {
        self.areas.insert(name.to_ascii_lowercase(), rects.to_vec());
    }

    fn add_position(&mut self, position: NamedPosition) {
        self.positions
            .insert(position.name.to_ascii_lowercase(), position);
    }
}

impl EntityContext for TestContext {
    fn current_map(&self) -> Option<&str> {
        self.map.as_deref()
    }

    fn find_position(&self, name: &str) -> Option<NamedPosition> {
        self.positions.get(&name.to_ascii_lowercase()).cloned()
    }

    fn point_in_area(&self, area: &str, x: u16, y: u16) -> bool {
        self.areas
            .get(&area.to_ascii_lowercase())
            .map(|rects| {
                rects
                    .iter()
                    .any(|&(x1, y1, x2, y2)| x >= x1 && x <= x2 && y >= y1 && y <= y2)
            })
            .unwrap_or(false)
    }

    fn cart_position(&self, cart_id: u32) -> Option<(u16, u16)> {
        self.carts.get(&cart_id).copied()
    }

    fn terrain_height(&self, x: u16, y: u16) -> Option<i32> {
        self.heights.get(&(x, y)).copied().or(self.default_height)
    }

    fn script_flag_value(&self, name: &str) -> Option<i64> {
        self.flags.get(&name.to_ascii_lowercase()).copied()
    }

    fn message(&mut self, message: EntityMessage) {
        self.messages.push(message);
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

fn add_character_commands(store: &mut EntityStore, name: &str, profile: &str) {
    store
        .handle_command("AddCharacter", &strings(&[name, profile]), &mut ())
        .expect("AddCharacter");
}

fn place_character(
    store: &mut EntityStore,
    ctx: &mut dyn EntityContext,
    name: &str,
    position: &str,
) -> CharacterId {
    match store
        .handle_command("PlaceC", &strings(&[name, position]), ctx)
        .expect("PlaceC")
    {
        CommandResult::CharacterPlaced { character_id, .. } => character_id,
        other => panic!("unexpected PlaceC result: {other:?}"),
    }
}

fn spawn_simple_character(store: &mut EntityStore, name: &str) -> CharacterId {
    store
        .spawn_character(CharacterSpawn::new(name, format!("model_{name}")))
        .expect("spawn character")
}

#[test]
fn entity_character_spawn_lookup_mutation_and_lifecycle_errors() {
    let mut store = EntityStore::new();
    let mut spawn = CharacterSpawn::new("P", "player_model");
    spawn.position = WorldPosition::new(256, 512, 10);
    spawn.facing = 1.5;
    spawn.hp = 50;
    spawn.max_hp = 100;
    spawn.gold = 7;
    let p = store.spawn_character(spawn).expect("spawn P");
    assert_eq!(p, CharacterId(1));
    assert_eq!(store.character_count(), 1);
    assert_eq!(store.character(p).expect("by id").script_id, "P");
    assert_eq!(store.character_by_name("p").expect("ci lookup").id, p);
    assert_eq!(store.character_by_name("P").expect("exact lookup").id, p);
    assert_eq!(
        store.character(CharacterId(99)).expect_err("missing id"),
        EntityError::CharacterNotFound(CharacterId(99))
    );
    assert_eq!(
        store
            .character_by_name("missing")
            .expect_err("missing name"),
        EntityError::CharacterNameNotFound("missing".to_owned())
    );

    let err = store
        .spawn_character(CharacterSpawn::new("p", "other"))
        .expect_err("duplicate name is case-insensitive");
    assert_eq!(err, EntityError::DuplicateCharacter("p".to_owned()));
    assert_eq!(store.character_count(), 1);

    // A failed duplicate spawn does not consume an ID.
    let allis = store
        .spawn_character(CharacterSpawn::new("ALLIS", "citizen"))
        .expect("spawn ALLIS");
    assert_eq!(allis, CharacterId(2));

    let character = store.character_mut(p).expect("mutable");
    assert!(character.is_alive());
    assert_eq!(character.gold, 7);
    character.set_hp(0);
    assert!(character.is_dead());
    assert!(!character.heal());
    character.set_hp(20);
    assert!(character.is_alive());
    assert!(character.heal());
    assert_eq!(character.hp, 100);

    // Default serial IDs start at 10000 and increment.
    assert_eq!(store.character(p).expect("P").serial_id, 10_000);
    assert_eq!(store.character(allis).expect("ALLIS").serial_id, 10_001);

    let removed = store.despawn_character(p).expect("despawn");
    assert_eq!(removed.id, p);
    assert_eq!(
        store.character(p).expect_err("removed lookup"),
        EntityError::CharacterNotFound(p)
    );
    assert_eq!(
        store.character_by_name("P").expect_err("removed name"),
        EntityError::CharacterNameNotFound("P".to_owned())
    );
    // IDs are never reused.
    let next = store
        .spawn_character(CharacterSpawn::new("NEW", "model"))
        .expect("new");
    assert_eq!(next, CharacterId(3));

    // Despawn by name and by reference.
    store
        .despawn_character_by_name("allis")
        .expect("despawn by name");
    assert!(store.character_by_name("ALLIS").is_err());
    store
        .despawn(EntityRef::Character(next))
        .expect("despawn ref");
    assert!(store.character(next).is_err());
}

#[test]
fn entity_definitions_pending_templates_and_placec_variants() {
    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("demo");
    ctx.add_position(NamedPosition {
        name: "pP_START".to_owned(),
        x: 20_070,
        y: 4_432,
        angle: 0.785_315,
        size_a: 64,
        size_b: 64,
        linked_id: None,
    });
    ctx.add_position(NamedPosition {
        name: "pSECOND".to_owned(),
        x: 1_000,
        y: 2_000,
        angle: 3.0,
        size_a: 10,
        size_b: 20,
        linked_id: Some("mDest".to_owned()),
    });
    ctx.heights.insert((20_102, 4_464), 1_728);
    ctx.heights.insert((1_005, 2_010), 1_900);

    store
        .handle_command("AddCharacter", &strings(&["P", "P"]), &mut ctx)
        .expect("AddCharacter");
    assert_eq!(
        store
            .handle_command("AddCharacter", &strings(&["p", "again"]), &mut ctx)
            .expect_err("duplicate definition"),
        EntityError::DuplicateCharacterDefinition("p".to_owned())
    );
    assert_eq!(store.definition("p").expect("definition").profile, "P");
    let mut definition = CharacterDefinition::new("ALLIS", "Mcitizen_AllisHam");
    definition.default_hp = 40;
    definition.default_max_hp = 40;
    store.define_character(definition).expect("define ALLIS");

    let placed = place_character(&mut store, &mut ctx, "p", "pP_START");
    assert_eq!(placed, CharacterId(1));
    let character = store.character(placed).expect("P");
    assert_eq!(character.script_id, "P");
    assert_eq!(character.profile, "P");
    assert_eq!(character.position, WorldPosition::new(20_102, 4_464, 1_728));
    assert!((character.facing - 0.785_315).abs() < 1e-6);
    assert_eq!(character.hp, DEFAULT_CHARACTER_MAX_HP);
    assert_eq!(character.max_hp, DEFAULT_CHARACTER_MAX_HP);

    // Placing an active character moves it and keeps the ID.
    let moved = place_character(&mut store, &mut ctx, "P", "pSECOND");
    assert_eq!(moved, placed);
    let character = store.character(placed).expect("moved P");
    assert_eq!(character.position, WorldPosition::new(1_005, 2_010, 1_900));
    assert_eq!(store.character_count(), 1);

    // Four-token form with `mcap` and a pending template.
    let mut pending = PendingCharacter::new("Q", "model_q");
    pending.hp = 7;
    pending.max_hp = 9;
    pending.stats[0] = 12;
    pending.gold = 3;
    store.add_pending_character(pending).expect("pending");
    let err = store
        .add_pending_character(PendingCharacter::new("q", "dup"))
        .expect_err("duplicate pending");
    assert_eq!(err, EntityError::DuplicatePendingCharacter("q".to_owned()));
    let result = store
        .handle_command("PlaceC", &strings(&["Q", "pP_START", "mcap"]), &mut ctx)
        .expect("PlaceC mcap pending");
    assert_eq!(
        result,
        CommandResult::CharacterPlaced {
            character_id: CharacterId(2),
            moved: false
        }
    );
    let q = store.character(CharacterId(2)).expect("Q");
    assert!(q.mcap);
    assert_eq!((q.hp, q.max_hp), (7, 9));
    assert_eq!(q.stats[0], 12);
    assert_eq!(q.gold, 3);
    assert_eq!(store.pending_character("Q"), None);

    let allis = place_character(&mut store, &mut ctx, "ALLIS", "pSECOND");
    assert_eq!(store.character(allis).expect("ALLIS").hp, 40);

    assert_eq!(
        store
            .handle_command("PlaceC", &strings(&["P", "pMISSING"]), &mut ctx)
            .expect_err("unknown position"),
        EntityError::UnknownPosition("pMISSING".to_owned())
    );
    assert_eq!(
        store
            .handle_command("PlaceC", &strings(&["NOBODY", "pP_START"]), &mut ctx)
            .expect_err("unknown character"),
        EntityError::UnknownCharacterDefinition("NOBODY".to_owned())
    );
    assert!(matches!(
        store
            .handle_command("PlaceC", &strings(&["P"]), &mut ctx)
            .expect_err("arity"),
        EntityError::WrongArgumentCount { .. }
    ));

    // Pending-only RemoveC removes the template.
    store
        .add_pending_character(PendingCharacter::new("PENDING_ONLY", "model"))
        .expect("pending");
    assert_eq!(
        store
            .handle_command("RemoveC", &strings(&["pending_only"]), &mut ctx)
            .expect("remove pending"),
        CommandResult::PendingCharacterRemoved {
            name: "PENDING_ONLY".to_owned()
        }
    );
    assert_eq!(
        store
            .handle_command("RemoveC", &strings(&["PENDING_ONLY"]), &mut ctx)
            .expect_err("now missing"),
        EntityError::CharacterNameNotFound("PENDING_ONLY".to_owned())
    );

    let cleared = store
        .handle_command("ClearCharList", &[], &mut ctx)
        .expect("clear");
    assert_eq!(
        cleared,
        CommandResult::CharacterListCleared { definitions: 2 }
    );
    assert_eq!(store.definitions().count(), 0);
}

#[test]
fn entity_sethp_heal_kill_and_remove_commands() {
    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("demo");
    ctx.add_position(NamedPosition {
        name: "pA".to_owned(),
        x: 100,
        y: 100,
        angle: 0.0,
        size_a: 0,
        size_b: 0,
        linked_id: None,
    });
    add_character_commands(&mut store, "ALLIS", "citizen");
    add_character_commands(&mut store, "BOB", "citizen");
    place_character(&mut store, &mut ctx, "ALLIS", "pA");
    place_character(&mut store, &mut ctx, "BOB", "pA");

    let result = store
        .handle_command("SetHP", &strings(&["allis", "12"]), &mut ctx)
        .expect("SetHP");
    assert_eq!(
        result,
        CommandResult::HpSet {
            character_id: CharacterId(1),
            hp: 12
        }
    );
    assert_eq!(store.character_by_name("ALLIS").expect("ALLIS").hp, 12);
    assert_eq!(
        store
            .handle_command("SetHP", &strings(&["ALLIS", "0"]), &mut ctx)
            .expect("set zero"),
        CommandResult::HpSet {
            character_id: CharacterId(1),
            hp: 0
        }
    );
    assert!(store.character_by_name("ALLIS").expect("ALLIS").is_dead());
    assert_eq!(
        store
            .handle_command("SetHP", &strings(&["ALLIS", "5"]), &mut ctx)
            .expect_err("dead target"),
        EntityError::CharacterDead {
            name: "ALLIS".to_owned()
        }
    );
    assert_eq!(
        store
            .handle_command("HealCharacter", &strings(&["ALLIS"]), &mut ctx)
            .expect_err("dead target heal"),
        EntityError::CharacterDead {
            name: "ALLIS".to_owned()
        }
    );
    assert_eq!(
        store
            .handle_command("SetHP", &strings(&["ALLIS", "abc"]), &mut ctx)
            .expect_err("bad int"),
        EntityError::InvalidArgument {
            command: "sethp".to_owned(),
            argument: "abc".to_owned()
        }
    );
    assert_eq!(
        store
            .handle_command("SetHP", &strings(&["NOBODY", "5"]), &mut ctx)
            .expect_err("missing"),
        EntityError::CharacterNameNotFound("NOBODY".to_owned())
    );

    store
        .handle_command("SetHP", &strings(&["BOB", "3"]), &mut ctx)
        .expect("hurt BOB");
    let healed = store
        .handle_command("HealCharacter", &strings(&["bob"]), &mut ctx)
        .expect("heal BOB");
    assert_eq!(
        healed,
        CommandResult::Healed {
            character_id: CharacterId(2),
            hp: DEFAULT_CHARACTER_MAX_HP
        }
    );

    assert_eq!(
        store
            .handle_command("KillC", &strings(&["BOB"]), &mut ctx)
            .expect("kill BOB"),
        CommandResult::CharacterRemoved {
            character_id: CharacterId(2),
            name: "BOB".to_owned(),
            killed: true
        }
    );
    assert!(store.character_by_name("BOB").is_err());
    assert!(store.handle_predicate("ISDEAD-BOB", &ctx).expect("ISDEAD"));
    assert!(!store.handle_predicate("ONMAP-BOB", &ctx).expect("ONMAP"));

    let removed = store
        .handle_command("RemoveC", &strings(&["ALLIS"]), &mut ctx)
        .expect("remove ALLIS");
    assert_eq!(
        removed,
        CommandResult::CharacterRemoved {
            character_id: CharacterId(1),
            name: "ALLIS".to_owned(),
            killed: false
        }
    );
    assert_eq!(
        store
            .handle_command("KillC", &strings(&["ALLIS"]), &mut ctx)
            .expect_err("missing kill"),
        EntityError::CharacterNameNotFound("ALLIS".to_owned())
    );
}

#[test]
fn entity_character_simple_commands_update_actor_hooks() {
    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("demo");
    let id = spawn_simple_character(&mut store, "P");
    assert_eq!(
        store
            .handle_command("MakeInvisible", &strings(&["P"]), &mut ctx)
            .expect("hide"),
        CommandResult::CharacterVisibilityChanged {
            character_id: id,
            visible: false
        }
    );
    assert!(!store.character(id).expect("P").visible);
    store
        .handle_command("MakeVisible", &strings(&["P"]), &mut ctx)
        .expect("show");
    store
        .handle_command("FreezeC", &strings(&["P"]), &mut ctx)
        .expect("freeze");
    assert!(store.character(id).expect("P").ai.frozen);
    store
        .handle_command("UnFreezeC", &strings(&["P"]), &mut ctx)
        .expect("unfreeze");
    assert!(!store.character(id).expect("P").ai.frozen);
    store
        .handle_command("CannotBeHit", &strings(&["P"]), &mut ctx)
        .expect("cannot hit");
    assert!(!store.character(id).expect("P").ai.can_be_hit);
    store
        .handle_command("CanBeHit", &strings(&["P"]), &mut ctx)
        .expect("can hit");
    assert!(store.character(id).expect("P").ai.can_be_hit);
    store
        .handle_command("Lock", &strings(&["P"]), &mut ctx)
        .expect("lock");
    assert!(store.character(id).expect("P").ai.locked);
    store
        .handle_command("UnLock", &strings(&["P"]), &mut ctx)
        .expect("unlock");
    assert!(!store.character(id).expect("P").ai.locked);
    store
        .handle_command("SetWalkType", &strings(&["P", "run"]), &mut ctx)
        .expect("walk type");
    assert_eq!(store.character(id).expect("P").ai.walk_mode, WalkMode::Run);
    assert!(matches!(
        store
            .handle_command("SetWalkType", &strings(&["P", "jump"]), &mut ctx)
            .expect_err("bad mode"),
        EntityError::InvalidArgument { .. }
    ));
    store.character_mut(id).expect("P").ai.movement_target = Some(WorldPosition::new(1, 2, 3));
    store
        .handle_command("StopC", &strings(&["P"]), &mut ctx)
        .expect("stop");
    assert_eq!(store.character(id).expect("P").ai.movement_target, None);
}

#[test]
fn entity_despawn_object_clears_character_container_and_cell_references() {
    let mut store = EntityStore::new();
    let mut character = CharacterSpawn::new("P", "player");
    let item_id = store
        .spawn_object(
            ObjectSpawn::new("sword", "weapon")
                .with_map("demo")
                .with_position(512, 768, 100),
        )
        .expect("item");
    let container_id = store
        .spawn_object(
            ObjectSpawn::new("sack", "container")
                .with_map("demo")
                .with_position(512, 768, 100),
        )
        .expect("container");
    let child_id = store
        .spawn_object(
            ObjectSpawn::new("gem", "gem")
                .with_map("demo")
                .with_position(512, 768, 100),
        )
        .expect("child");
    let other_container = store
        .spawn_object(
            ObjectSpawn::new("chest", "container")
                .with_map("demo")
                .with_position(1280, 768, 100),
        )
        .expect("other container");
    store
        .attach_child(container_id, child_id)
        .expect("attach child");
    store
        .attach_child(other_container, item_id)
        .expect("attach item");
    character.backpack[0] = Some(item_id);
    character.backpack[1] = Some(container_id);
    character.held[0] = Some(item_id);
    character.extra_refs[2] = Some(item_id);
    let p = store.spawn_character(character).expect("spawn P");
    let other = spawn_simple_character(&mut store, "OTHER");
    store.character_mut(other).expect("other").ai.target = Some(p);

    // Cell chain for the three objects at the same cell: child -> container -> item.
    assert_eq!(
        store.cell_objects("demo", 2, 3),
        vec![child_id, container_id, item_id]
    );

    let removed = store.despawn_object(item_id).expect("despawn item");
    assert_eq!(removed.id, item_id);
    assert_eq!(
        store.object(item_id).expect_err("item gone"),
        EntityError::ObjectNotFound(item_id)
    );
    let p_after = store.character(p).expect("P");
    assert_eq!(p_after.backpack[0], None);
    assert_eq!(p_after.backpack[1], Some(container_id));
    assert_eq!(p_after.held[0], None);
    assert_eq!(p_after.extra_refs[2], None);
    assert!(!p_after.references_object(item_id));
    assert_eq!(
        store
            .object(other_container)
            .expect("other container")
            .child_ids(),
        Vec::<ObjectId>::new()
    );
    let chain = store.cell_objects("demo", 2, 3);
    assert_eq!(chain, vec![child_id, container_id]);

    // Despawning the container removes its child recursively and clears backpack refs.
    let removed_container = store
        .despawn_object(container_id)
        .expect("despawn container");
    assert_eq!(removed_container.id, container_id);
    assert!(store.object(container_id).is_err());
    assert_eq!(
        store.object(child_id).expect_err("child removed"),
        EntityError::ObjectNotFound(child_id)
    );
    assert_eq!(store.character(p).expect("P").backpack[1], None);
    assert!(store.cell_objects("demo", 2, 3).is_empty());

    // Despawning a character clears AI targets that point to it.
    store.despawn_character(p).expect("despawn P");
    assert_eq!(store.character(other).expect("other").ai.target, None);

    // Cell chain middle removal and door despawn.
    let a = store
        .spawn_object(
            ObjectSpawn::new("a", "t")
                .with_map("demo")
                .with_position(0, 0, 0),
        )
        .expect("a");
    let b = store
        .spawn_object(
            ObjectSpawn::new("b", "t")
                .with_map("demo")
                .with_position(0, 0, 0),
        )
        .expect("b");
    let c = store
        .spawn_object(
            ObjectSpawn::new("c", "t")
                .with_map("demo")
                .with_position(0, 0, 0),
        )
        .expect("c");
    assert_eq!(store.cell_objects("demo", 0, 0), vec![c, b, a]);
    store.despawn_object(b).expect("despawn middle");
    assert_eq!(store.cell_objects("demo", 0, 0), vec![c, a]);
    store.despawn_object(c).expect("despawn head");
    assert_eq!(store.cell_head("demo", 0, 0), Some(a));
    store.despawn_object(a).expect("despawn tail");
    assert_eq!(store.cell_head("demo", 0, 0), None);

    let door = store.add_door(DoorSpawn::new("d1", "demo")).expect("door");
    store.despawn_door(door).expect("despawn door");
    assert_eq!(
        store.door(door).expect_err("door gone"),
        EntityError::DoorNotFound(door)
    );
    assert_eq!(
        store
            .door_by_map_name("demo", "d1")
            .expect_err("door map lookup gone"),
        EntityError::DoorNameNotFound("d1".to_owned())
    );
}

#[test]
fn entity_door_duplicate_map_name_errors_and_ambiguous_lookup() {
    let mut store = EntityStore::new();
    let d1 = store.add_door(DoorSpawn::new("D1", "eriv")).expect("d1");
    assert_eq!(d1, DoorId(1));
    let err = store
        .add_door(DoorSpawn::new("d1", "ERIV"))
        .expect_err("duplicate map+name");
    assert_eq!(
        err,
        EntityError::DuplicateDoor {
            map: "ERIV".to_owned(),
            name: "d1".to_owned()
        }
    );
    let d2 = store
        .add_door(DoorSpawn::new("d1", "ash"))
        .expect("same name other map");
    assert_eq!(d2, DoorId(2));
    assert_eq!(
        store.door_by_name("D1").expect_err("ambiguous"),
        EntityError::AmbiguousDoorName("D1".to_owned())
    );
    assert_eq!(
        store.door_by_map_name("ERIV", "d1").expect("map lookup").id,
        d1
    );
    assert_eq!(
        store.door_by_map_name("ASH", "D1").expect("map lookup").id,
        d2
    );
    let mut ctx = TestContext::with_map("ash");
    let result = store
        .handle_command("IDoorOpen", &strings(&["d1"]), &mut ctx)
        .expect("current map selects");
    assert_eq!(
        result,
        CommandResult::DoorStateChanged {
            door_id: d2,
            name: "d1".to_owned(),
            state: DoorState::Open
        }
    );
    assert_eq!(store.door(d1).expect("d1").state, DoorState::Closed);
    assert_eq!(store.door(d2).expect("d2").state, DoorState::Open);

    // With two doors and no current map, IDoorOpen returns an explicit error.
    let mut no_map = TestContext::default();
    assert_eq!(
        store
            .handle_command("IDoorOpen", &strings(&["d1"]), &mut no_map)
            .expect_err("ambiguous"),
        EntityError::AmbiguousDoorName("d1".to_owned())
    );
    // Predicates use the current map and treat other-map doors as absent.
    assert!(
        !store
            .handle_predicate("DOOROPEN-d1", &TestContext::with_map("eriv"))
            .expect("eriv d1 closed")
    );
    assert!(
        store
            .handle_predicate("DOORCLOSED-d1", &TestContext::with_map("eriv"))
            .expect("eriv d1 closed")
    );
    assert!(
        store
            .handle_predicate("DOOROPEN-d1", &TestContext::with_map("ash"))
            .expect("ash d1 open")
    );
    assert!(
        !store
            .handle_predicate("DOORCLOSED-d1", &TestContext::with_map("ash"))
            .expect("ash d1 open")
    );
    assert!(
        store
            .handle_predicate("DOORSTILL-d1", &TestContext::with_map("missing"))
            .expect("absent door is still")
    );

    // IDs are not reused after despawn.
    let removed = store.despawn_door(d1).expect("remove d1");
    assert_eq!(removed.id, d1);
    let d3 = store
        .add_door(DoorSpawn::new("d1", "eriv"))
        .expect("re-add");
    assert_eq!(d3, DoorId(3));
    assert_eq!(store.doors_named("d1").len(), 2);
}

#[test]
fn entity_door_states_remote_transitions_and_tick_order() {
    let mut store = EntityStore::new();
    let component = DoorComponent {
        object_index: 9,
        closed_position: [17668, 1739, 27703],
        open_position: [17668, 2000, 27703],
        angle_1: 4.71189,
        angle_2: 3.14126,
    };
    let mut spawn = DoorSpawn::new("d1", "demo").with_component(component);
    spawn.speed = 0.5;
    let id = store.add_door(spawn).expect("door");
    store
        .add_door(DoorSpawn::new("d2", "demo").with_state(DoorState::Open))
        .expect("second door");
    let mut ctx = TestContext::with_map("demo");

    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Closed);
    assert!((door.closed_ratio - 1.0).abs() < 1e-6);
    assert_eq!(door.populated_component_count(), 1);
    assert_eq!(door.components[0].object_index, 9);
    assert!((door.components[0].closed_position_world()[0] - 17668.0 / 256.0).abs() < 1e-4);

    let closed = store
        .handle_predicate("DOORCLOSED-d1", &ctx)
        .expect("DOORCLOSED");
    let still = store
        .handle_predicate("DOORSTILL-d1", &ctx)
        .expect("DOORSTILL");
    let open = store
        .handle_predicate("DOOROPEN-d1", &ctx)
        .expect("DOOROPEN");
    assert!(closed && still && !open);

    // Direct open.
    let result = store
        .handle_command("IDoorOpen", &strings(&["d1"]), &mut ctx)
        .expect("IDoorOpen");
    assert_eq!(
        result,
        CommandResult::DoorStateChanged {
            door_id: id,
            name: "d1".to_owned(),
            state: DoorState::Open
        }
    );
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Open);
    assert_eq!(door.closed_ratio, 0.0);
    assert!(store.handle_predicate("DOOROPEN-d1", &ctx).expect("open"));
    assert!(
        !store
            .handle_predicate("DOORCLOSED-d1", &ctx)
            .expect("not closed")
    );
    assert!(store.handle_predicate("DOORSTILL-d1", &ctx).expect("still"));

    // Remote close enters Closing (state 4).
    store
        .handle_command("RDoorClosed", &strings(&["d1"]), &mut ctx)
        .expect("RDoorClosed");
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Closing);
    assert_eq!(door.state.raw(), 4);
    assert!(
        store
            .handle_predicate("DOORCLOSED-d1", &ctx)
            .expect("closing counts as closed predicate")
    );
    assert!(
        !store
            .handle_predicate("DOOROPEN-d1", &ctx)
            .expect("closing not open")
    );
    assert!(
        !store
            .handle_predicate("DOORSTILL-d1", &ctx)
            .expect("closing is transitional")
    );

    let report = store.tick();
    assert_eq!(report.tick, 1);
    assert_eq!(report.characters_visited, 0);
    assert_eq!(report.objects_visited, 0);
    assert!(report.door_transitions.is_empty());
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Closing);
    assert!((door.closed_ratio - 0.5).abs() < 1e-6);

    let report = store.tick();
    assert_eq!(report.tick, 2);
    assert_eq!(report.door_transitions.len(), 1);
    assert_eq!(report.door_transitions[0].door_id, id);
    assert_eq!(report.door_transitions[0].state, DoorState::Closed);
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Closed);
    assert_eq!(door.closed_ratio, 1.0);
    assert!(store.handle_predicate("DOORSTILL-d1", &ctx).expect("still"));

    // Remote open enters Opening (state 8) and counts as open for predicates.
    store
        .handle_command("RDoorOpen", &strings(&["d1"]), &mut ctx)
        .expect("RDoorOpen");
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Opening);
    assert_eq!(door.state.raw(), 8);
    assert!(
        store
            .handle_predicate("DOOROPEN-d1", &ctx)
            .expect("opening is open predicate")
    );
    assert!(
        !store
            .handle_predicate("DOORCLOSED-d1", &ctx)
            .expect("opening not closed")
    );
    assert!(
        !store
            .handle_predicate("DOORSTILL-d1", &ctx)
            .expect("opening transitional")
    );
    store.tick();
    assert_eq!(store.door(id).expect("door").state, DoorState::Opening);
    let report = store.tick();
    assert_eq!(report.door_transitions[0].state, DoorState::Open);
    assert_eq!(store.door(id).expect("door").closed_ratio, 0.0);

    // Remote lock enters Locking (0x10) and reaches Locked.
    store
        .handle_command("RDoorLocked", &strings(&["d1"]), &mut ctx)
        .expect("RDoorLocked");
    assert_eq!(store.door(id).expect("door").state, DoorState::Locking);
    assert_eq!(store.door(id).expect("door").state.raw(), 0x10);
    store.advance_ticks(2);
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Locked);
    assert_eq!(door.closed_ratio, 1.0);
    assert!(
        store
            .handle_predicate("DOORCLOSED-d1", &ctx)
            .expect("locked closed")
    );
    assert!(
        store
            .handle_predicate("DOORSTILL-d1", &ctx)
            .expect("locked still")
    );

    // Immediate lock and close set states and ratios.
    store
        .handle_command("IDoorOpen", &strings(&["d1"]), &mut ctx)
        .expect("open");
    store
        .handle_command("IDoorLocked", &strings(&["d1"]), &mut ctx)
        .expect("lock");
    let door = store.door(id).expect("door");
    assert_eq!(door.state, DoorState::Locked);
    assert_eq!(door.closed_ratio, 1.0);
    store
        .handle_command("IDoorClosed", &strings(&["d1"]), &mut ctx)
        .expect("close");
    assert_eq!(store.door(id).expect("door").state, DoorState::Closed);

    // Absent doors: DOOROPEN false, DOORCLOSED true, DOORSTILL true.
    assert!(
        !store
            .handle_predicate("DOOROPEN-missing", &ctx)
            .expect("open")
    );
    assert!(
        store
            .handle_predicate("DOORCLOSED-missing", &ctx)
            .expect("closed")
    );
    assert!(
        store
            .handle_predicate("DOORSTILL-missing", &ctx)
            .expect("still")
    );
    assert_eq!(
        store
            .handle_command("IDoorOpen", &strings(&["missing"]), &mut ctx)
            .expect_err("missing door"),
        EntityError::DoorNameNotFound("missing".to_owned())
    );

    // Speed, keys, and NotADoor.
    store
        .handle_command("SetDoorSpeed", &strings(&["d1", "300"]), &mut ctx)
        .expect("speed");
    assert!((store.door(id).expect("door").speed - 0.03).abs() < 1e-7);
    store
        .handle_command("SetDoorSpeedAll", &strings(&["2500"]), &mut ctx)
        .expect("speed all");
    assert!((store.door(id).expect("door").speed - 0.25).abs() < 1e-7);
    assert!((store.door(DoorId(2)).expect("d2").speed - 0.25).abs() < 1e-7);
    store
        .handle_command("AddDoorKey", &strings(&["d1", "allis_key"]), &mut ctx)
        .expect("key");
    assert_eq!(store.door(id).expect("door").keys, vec!["allis_key"]);
    store
        .handle_command("NotADoor", &strings(&["demo", "d1"]), &mut ctx)
        .expect("not a door");
    assert!(store.door(id).expect("door").is_not_a_door());
    assert!(store.door(id).expect("door").flags & DOOR_FLAG_NOT_A_DOOR != 0);

    // Default 0.03 speed needs 34 ticks to travel from closed ratio 1 to 0.
    let slow = store
        .add_door(DoorSpawn::new("slow", "demo").with_state(DoorState::Closed))
        .expect("slow");
    let mut slow_spawn = DoorSpawn::new("slow2", "demo").with_state(DoorState::Closed);
    slow_spawn.speed = 0.03;
    let slow2 = store.add_door(slow_spawn).expect("slow2");
    store
        .handle_command("RDoorOpen", &strings(&["slow2"]), &mut ctx)
        .expect("remote open slow");
    store.advance_ticks(33);
    assert_eq!(store.door(slow2).expect("slow2").state, DoorState::Opening);
    store.tick();
    assert_eq!(store.door(slow2).expect("slow2").state, DoorState::Open);
    assert_eq!(store.door(slow).expect("slow").state, DoorState::Closed);
}

#[test]
fn entity_reveal_spawns_visible_map_objects_and_delete_world_removes_them() {
    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("demo");
    ctx.default_height = Some(100);

    let mut hidden = ObjectPlacementDef::new("gem", "tiger1", "demo", 2, 512, 768, 50, false, 100);
    hidden.contents.push(ObjectContentDef {
        item_type: "ptn_booze".to_owned(),
        id: "tpal9".to_owned(),
        count: 3,
        chance: 90,
    });
    store.add_object_placement(hidden).expect("placement");
    let snap = ObjectPlacementDef::new("sack", "crate1", "demo", 1, 1280, 768, -1, true, 100);
    store.add_object_placement(snap).expect("placement");
    let other = ObjectPlacementDef::new("gem", "tiger1", "other", 1, 1, 2, 0, true, 100);
    store.add_object_placement(other).expect("other map");

    // Hidden placement does not spawn before Reveal. Terrain-only spawn does.
    let spawned = store
        .spawn_visible_map_objects("demo", &mut ctx)
        .expect("initial spawn");
    assert_eq!(spawned.len(), 1);
    let crate_id = spawned[0];
    let crate_object = store.object(crate_id).expect("crate");
    assert_eq!(crate_object.name, "crate1");
    assert_eq!(crate_object.map, "demo");
    assert_eq!(
        (crate_object.x, crate_object.y, crate_object.z),
        (1280, 768, 100)
    );
    assert_eq!(store.object_placements()[1].placed, true);

    assert_eq!(
        store
            .handle_command("Reveal", &strings(&["gem", "tiger1"]), &mut ctx)
            .expect("reveal")
            .clone(),
        CommandResult::ObjectsRevealed {
            spawned: vec![ObjectId(2), ObjectId(3)]
        }
    );
    assert_eq!(store.object_placements()[0].visible, true);
    assert_eq!(store.object_placements()[0].placed, true);
    let parent = store.object(ObjectId(2)).expect("parent");
    assert_eq!(parent.name, "tiger1");
    assert_eq!(parent.item_type, "gem");
    assert_eq!(parent.map, "demo");
    assert_eq!((parent.x, parent.y, parent.z), (512, 768, 150));
    assert_eq!(parent.stack_count, 2);
    assert_eq!(parent.placement, Some(PlacementKey::new(0, 0)));
    assert_eq!(parent.child_slot_count, 25);
    assert_eq!(parent.child_ids(), vec![ObjectId(3)]);
    let child = store.object(ObjectId(3)).expect("child");
    assert_eq!(child.name, "tpal9");
    assert_eq!(child.item_type, "ptn_booze");
    assert_eq!(child.map, "new");
    assert_eq!(child.stack_count, 3);
    assert_eq!(child.placement_value, 90);
    assert_eq!(
        store.object(ObjectId(3)).expect("child").placement,
        Some(PlacementKey::new(0, 2))
    );

    // Second Reveal does not duplicate already placed objects.
    assert_eq!(
        store
            .handle_command("Reveal", &strings(&["GEM", "TIGER1"]), &mut ctx)
            .expect("reveal again"),
        CommandResult::ObjectsRevealed { spawned: vec![] }
    );
    assert_eq!(
        store
            .handle_command("Reveal", &strings(&["none", "missing"]), &mut ctx)
            .expect_err("unknown target"),
        EntityError::UnknownRevealTarget {
            item_type: "none".to_owned(),
            id: "missing".to_owned()
        }
    );

    // World delete removes the placement object and its contained child.
    let deleted = store
        .handle_command(
            "DeleteObjectsInWorldWithID",
            &strings(&["tiger1"]),
            &mut ctx,
        )
        .expect("delete world");
    assert_eq!(
        deleted,
        CommandResult::ObjectsDeleted {
            scope: DeleteScope::World,
            object_ids: vec![ObjectId(2)]
        }
    );
    assert!(store.object(ObjectId(2)).is_err());
    assert!(store.object(ObjectId(3)).is_err());
    assert_eq!(
        store
            .handle_command(
                "DeleteObjectsInWorldWithID",
                &strings(&["tiger1"]),
                &mut ctx
            )
            .expect("delete again is a documented zero result"),
        CommandResult::ObjectsDeleted {
            scope: DeleteScope::World,
            object_ids: vec![]
        }
    );
    assert_eq!(
        store
            .handle_command(
                "DeleteObjectsInWorldWithID",
                &strings(&["unknown"]),
                &mut ctx
            )
            .expect_err("unknown placement"),
        EntityError::UnknownPlacement("unknown".to_owned())
    );

    // The other-map placement remains unplaced.
    assert_eq!(store.object_placements()[2].placed, false);
    assert!(ctx.messages.iter().any(|message| matches!(
        message,
        EntityMessage::ObjectsRevealed { item_type, id, spawned }
            if item_type == "gem" && id == "tiger1" && spawned.len() == 2
    )));
}

#[test]
fn entity_awardob_backpack_gold_and_delete_backpack() {
    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("demo");
    let p = spawn_simple_character(&mut store, "P");
    let mut sword_placement = PlacementDef::new("sword", "weapon");
    sword_placement.value = 250;
    sword_placement.orientation = 45;
    sword_placement.flags = PLACEMENT_FLAG_IDENTIFIED;
    let sword_key = store
        .register_placement(1, sword_placement)
        .expect("sword placement");
    let sack_key = store
        .register_placement(1, PlacementDef::new("sack", "container"))
        .expect("sack placement");
    store
        .register_placement(1, PlacementDef::new("gold", "gold"))
        .expect("gold placement");
    let child_key = store
        .register_placement(0, PlacementDef::new("gem", "gem"))
        .expect("child placement");

    let result = store
        .handle_command(
            "AwardOb",
            &strings(&["p", "sword", "Magic Sword", "3"]),
            &mut ctx,
        )
        .expect("award sword");
    let sword_id = match result {
        CommandResult::ObjectAwarded {
            character_id,
            object_id,
            item_id,
            count,
            gold,
        } => {
            assert_eq!(character_id, p);
            assert_eq!(item_id, "sword");
            assert_eq!(count, 3);
            assert!(!gold);
            object_id.expect("object")
        }
        other => panic!("unexpected result: {other:?}"),
    };
    let sword = store.object(sword_id).expect("sword");
    assert_eq!(sword.name, "Magic Sword");
    assert_eq!(sword.item_type, "weapon");
    assert_eq!(sword.map, "new");
    assert_eq!(sword.stack_count, 3);
    assert_eq!(sword.placement, Some(sword_key));
    assert_eq!(sword.orientation, 45);
    assert_eq!(sword.placement_value, 250);
    assert!(sword.is_identified());
    assert_eq!(store.character(p).expect("P").backpack[0], Some(sword_id));
    assert!(matches!(
        ctx.messages.last(),
        Some(EntityMessage::ItemAwarded {
            gold: false,
            count: 3,
            object_id: Some(id),
            ..
        }) if *id == sword_id
    ));

    // Default count is 1.
    let second = store
        .handle_command("AwardOb", &strings(&["P", "sword", "Other"]), &mut ctx)
        .expect("award second");
    let second_id = match second {
        CommandResult::ObjectAwarded {
            object_id: Some(id),
            count,
            ..
        } => {
            assert_eq!(count, 1);
            id
        }
        other => panic!("unexpected: {other:?}"),
    };
    assert_eq!(store.character(p).expect("P").backpack[1], Some(second_id));

    // Gold adds to the character field and does not create an object.
    let before_objects = store.object_count();
    let gold_result = store
        .handle_command("AwardOb", &strings(&["P", "gold", "dosh", "7"]), &mut ctx)
        .expect("award gold");
    assert_eq!(
        gold_result,
        CommandResult::ObjectAwarded {
            character_id: p,
            object_id: None,
            item_id: "gold".to_owned(),
            count: 7,
            gold: true
        }
    );
    assert_eq!(store.character(p).expect("P").gold, 7);
    assert_eq!(store.object_count(), before_objects);
    assert!(matches!(
        ctx.messages.last(),
        Some(EntityMessage::ItemAwarded { gold: true, .. })
    ));

    assert_eq!(
        store
            .handle_command("AwardOb", &strings(&["missing", "sword", "x"]), &mut ctx)
            .expect_err("missing char"),
        EntityError::CharacterNameNotFound("missing".to_owned())
    );
    assert_eq!(
        store
            .handle_command("AwardOb", &strings(&["P", "unknown", "x"]), &mut ctx)
            .expect_err("missing placement"),
        EntityError::UnknownPlacement("unknown".to_owned())
    );
    assert_eq!(
        store
            .handle_command("AwardOb", &strings(&["P", "sword", "x", "0"]), &mut ctx)
            .expect_err("zero count"),
        EntityError::InvalidArgument {
            command: "awardob".to_owned(),
            argument: "0".to_owned()
        }
    );
    assert!(matches!(
        store
            .handle_command("AwardOb", &strings(&["P", "sword"]), &mut ctx)
            .expect_err("arity"),
        EntityError::WrongArgumentCount { .. }
    ));

    // IdentifyObject sets flag bit 1 on matching objects.
    let identified = store
        .handle_command("IdentifyObject", &strings(&["SWORD"]), &mut ctx)
        .expect("identify");
    assert_eq!(
        identified,
        CommandResult::ObjectIdentified {
            object_ids: vec![sword_id, second_id]
        }
    );
    assert!(store.object(second_id).expect("second").is_identified());

    // Nested child in a bag can be deleted from the backpack.
    let bag_result = store
        .handle_command("AwardOb", &strings(&["P", "sack", "Bag"]), &mut ctx)
        .expect("bag");
    let bag_id = match bag_result {
        CommandResult::ObjectAwarded {
            object_id: Some(id),
            ..
        } => id,
        other => panic!("unexpected: {other:?}"),
    };
    let child_id = store
        .spawn_object(
            ObjectSpawn::new("gem", "gem")
                .with_map("new")
                .with_placement(child_key),
        )
        .expect("child");
    store.attach_child(bag_id, child_id).expect("attach");
    let deleted_child = store
        .handle_command(
            "DeleteObjectsInBackpackWithID",
            &strings(&["P", "gem"]),
            &mut ctx,
        )
        .expect("delete nested");
    assert_eq!(
        deleted_child,
        CommandResult::ObjectsDeleted {
            scope: DeleteScope::Backpack(p),
            object_ids: vec![child_id]
        }
    );
    assert!(store.object(child_id).is_err());
    assert!(store.object(bag_id).expect("bag").child_ids().is_empty());

    // Delete without count removes all matching stacks.
    let deleted = store
        .handle_command(
            "DeleteObjectsInBackpackWithID",
            &strings(&["P", "sword"]),
            &mut ctx,
        )
        .expect("delete swords");
    assert_eq!(
        deleted,
        CommandResult::ObjectsDeleted {
            scope: DeleteScope::Backpack(p),
            object_ids: vec![sword_id, second_id]
        }
    );
    assert!(store.object(sword_id).is_err());
    assert!(store.object(second_id).is_err());
    let character = store.character(p).expect("P");
    assert_eq!(character.backpack[0], None);
    assert_eq!(character.backpack[1], None);

    // Delete with count decrements stack size, then frees the object.
    let stack_result = store
        .handle_command("AwardOb", &strings(&["P", "sword", "Stack", "5"]), &mut ctx)
        .expect("stack");
    let stack_id = match stack_result {
        CommandResult::ObjectAwarded {
            object_id: Some(id),
            ..
        } => id,
        other => panic!("unexpected: {other:?}"),
    };
    let partial = store
        .handle_command(
            "DeleteObjectsInBackpackWithID",
            &strings(&["P", "sword", "2"]),
            &mut ctx,
        )
        .expect("partial delete");
    assert_eq!(
        partial,
        CommandResult::ObjectsDeleted {
            scope: DeleteScope::Backpack(p),
            object_ids: vec![]
        }
    );
    assert_eq!(store.object(stack_id).expect("stack").stack_count, 3);
    let rest = store
        .handle_command(
            "DeleteObjectsInBackpackWithID",
            &strings(&["P", "sword", "5"]),
            &mut ctx,
        )
        .expect("delete rest");
    assert_eq!(
        rest,
        CommandResult::ObjectsDeleted {
            scope: DeleteScope::Backpack(p),
            object_ids: vec![stack_id]
        }
    );
    assert!(store.object(stack_id).is_err());

    // Backpack full returns an error and leaves no orphan object.
    let mut full_character = store.character(p).expect("P").clone();
    full_character.backpack = [None; BACKPACK_SLOT_COUNT];
    for slot in 0..BACKPACK_SLOT_COUNT {
        let id = store
            .spawn_object(ObjectSpawn::new("filler", "filler").with_map("new"))
            .expect("filler");
        full_character.backpack[slot] = Some(id);
    }
    *store.character_mut(p).expect("P") = full_character;
    let count_before = store.object_count();
    assert_eq!(
        store
            .handle_command("AwardOb", &strings(&["P", "sword", "Full"]), &mut ctx)
            .expect_err("backpack full"),
        EntityError::BackpackFull {
            character: "P".to_owned()
        }
    );
    assert_eq!(store.object_count(), count_before);

    assert_eq!(
        store
            .handle_command(
                "DeleteObjectsInBackpackWithID",
                &strings(&["missing", "sword"]),
                &mut ctx,
            )
            .expect_err("missing character"),
        EntityError::CharacterNameNotFound("missing".to_owned())
    );
    assert_eq!(
        store
            .handle_command(
                "DeleteObjectsInBackpackWithID",
                &strings(&["P", "unknown"]),
                &mut ctx,
            )
            .expect_err("unknown placement"),
        EntityError::UnknownPlacement("unknown".to_owned())
    );
    assert_eq!(store.placements().key_for_name("sack"), Some(sack_key));
}

#[test]
fn entity_predicates_areas_carts_distances_levels_flags_and_pos() {
    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("Demo");
    ctx.add_area("trap", &[(100, 200, 300, 400)]);
    ctx.add_area("see-alice", &[(100, 200, 150, 250)]);
    ctx.carts.insert(6, (120, 220));
    ctx.flags.insert("hp_half".to_owned(), 50);

    let a = store
        .spawn_character(
            CharacterSpawn::new("A", "model").with_position(WorldPosition::new(120, 220, 0)),
        )
        .expect("A");
    let b = store
        .spawn_character(
            CharacterSpawn::new("B", "model").with_position(WorldPosition::new(1000, 1000, 0)),
        )
        .expect("B");
    let c = store
        .spawn_character(
            CharacterSpawn::new("C", "model").with_position(WorldPosition::new(1768, 1000, 0)),
        )
        .expect("C");
    let d = store
        .spawn_character(
            CharacterSpawn::new("D", "model").with_position(WorldPosition::new(1768, 1768, 0)),
        )
        .expect("D");
    assert_eq!(
        (a, b, c, d),
        (
            CharacterId(1),
            CharacterId(2),
            CharacterId(3),
            CharacterId(4)
        )
    );

    // INAREA-, including hyphenated area names and case-insensitivity.
    assert!(
        store
            .handle_predicate("INAREA-A-trap", &ctx)
            .expect("in area")
    );
    assert!(
        store
            .handle_predicate("INAREA-a-TRAP", &ctx)
            .expect("in area ci")
    );
    assert!(
        store
            .handle_predicate("INAREA-A-see-alice", &ctx)
            .expect("hyphenated area")
    );
    assert!(
        !store
            .handle_predicate("INAREA-B-trap", &ctx)
            .expect("out of area")
    );
    assert!(
        !store
            .handle_predicate("INAREA-MISSING-trap", &ctx)
            .expect("missing char")
    );

    // THISLEVEL- / ITHISLEVEL-.
    assert!(
        store
            .handle_predicate("THISLEVEL-demo", &ctx)
            .expect("this level")
    );
    assert!(
        store
            .handle_predicate("ITHISLEVEL-DEMO", &ctx)
            .expect("alias this level")
    );
    assert!(
        !store
            .handle_predicate("THISLEVEL-other", &ctx)
            .expect("other level")
    );
    let mut no_map = TestContext::default();
    assert!(
        !store
            .handle_predicate("THISLEVEL-demo", &no_map)
            .expect("no map")
    );
    no_map.map = Some("demo".to_owned());
    assert!(
        store
            .handle_predicate("THISLEVEL-demo", &no_map)
            .expect("map added")
    );

    // CARTINAREA-.
    assert!(
        store
            .handle_predicate("CARTINAREA-6-trap", &ctx)
            .expect("cart in area")
    );
    ctx.carts.insert(7, (10, 10));
    assert!(
        !store
            .handle_predicate("CARTINAREA-7-trap", &ctx)
            .expect("cart out of area")
    );
    assert!(
        !store
            .handle_predicate("CARTINAREA-9-trap", &ctx)
            .expect("missing cart")
    );
    assert_eq!(
        store
            .handle_predicate("CARTINAREA-abc-trap", &ctx)
            .expect_err("bad cart id"),
        EntityError::MalformedPredicate("CARTINAREA-abc-trap".to_owned())
    );

    // OBJINAREA- uses placement keys and map current or "new".
    let world_key = store
        .register_placement(0, PlacementDef::new("mace", "weapon"))
        .expect("mace");
    store
        .spawn_object(
            ObjectSpawn::new("mace", "weapon")
                .with_map("demo")
                .with_position(250, 300, 0)
                .with_placement(world_key),
        )
        .expect("world object");
    assert!(
        store
            .handle_predicate("OBJINAREA-mace-trap", &ctx)
            .expect("obj in area")
    );
    assert!(
        !store
            .handle_predicate("OBJINAREA-mace-see-alice", &ctx)
            .expect("obj out of area")
    );
    let new_key = store
        .register_placement(0, PlacementDef::new("casket", "container"))
        .expect("casket");
    store
        .spawn_object(
            ObjectSpawn::new("casket", "container")
                .with_map("new")
                .with_position(250, 300, 0)
                .with_placement(new_key),
        )
        .expect("new object");
    assert!(
        store
            .handle_predicate("OBJINAREA-casket-trap", &ctx)
            .expect("new object in area")
    );
    let other_key = store
        .register_placement(0, PlacementDef::new("skull", "misc"))
        .expect("skull");
    store
        .spawn_object(
            ObjectSpawn::new("skull", "misc")
                .with_map("other")
                .with_position(250, 300, 0)
                .with_placement(other_key),
        )
        .expect("other map object");
    assert!(
        !store
            .handle_predicate("OBJINAREA-skull-trap", &ctx)
            .expect("other map not matched")
    );
    assert!(
        !store
            .handle_predicate("OBJINAREA-unknown-trap", &ctx)
            .expect("unknown placement")
    );

    // DISTFROM-: quantized to 32-world-unit steps.
    // B=(1000,1000), C=(1768,1000): dx=(55-31)=24 steps -> 24*32=768 world units.
    assert!(
        store
            .handle_predicate("DISTFROM-B-C-3", &ctx)
            .expect("distance 3 tiles")
    );
    assert!(
        !store
            .handle_predicate("DISTFROM-B-C-2", &ctx)
            .expect("distance 2 tiles")
    );
    // B=(31,31) and D=(55,55) quantized: dx=24, dy=24 -> 1086.1 world units.
    assert!(
        !store
            .handle_predicate("DISTFROM-B-D-4", &ctx)
            .expect("diagonal outside 4")
    );
    assert!(
        store
            .handle_predicate("DISTFROM-B-D-5", &ctx)
            .expect("diagonal inside 5")
    );
    assert!(
        !store
            .handle_predicate("DISTFROM-B-C--1", &ctx)
            .expect("negative distance")
    );
    assert!(
        !store
            .handle_predicate("DISTFROM-B-MISSING-10", &ctx)
            .expect("missing char")
    );
    assert_eq!(
        store
            .handle_predicate("DISTFROM-B-C", &ctx)
            .expect_err("malformed distance"),
        EntityError::MalformedPredicate("DISTFROM-B-C".to_owned())
    );

    // ONMAP-, ISDEAD-, HPLESSTHAN-.
    assert!(store.handle_predicate("ONMAP-a", &ctx).expect("on map"));
    assert!(
        !store
            .handle_predicate("ONMAP-nobody", &ctx)
            .expect("not on map")
    );
    assert!(!store.handle_predicate("ISDEAD-A", &ctx).expect("alive"));
    assert!(
        store
            .handle_predicate("ISDEAD-nobody", &ctx)
            .expect("absent dead")
    );
    store.character_mut(a).expect("A").set_hp(40);
    assert!(
        store
            .handle_predicate("HPLESSTHAN-A-hp_half", &ctx)
            .expect("hp less")
    );
    store.character_mut(a).expect("A").set_hp(60);
    assert!(
        !store
            .handle_predicate("HPLESSTHAN-A-hp_half", &ctx)
            .expect("hp not less")
    );
    assert!(
        !store
            .handle_predicate("HPLESSTHAN-A-missing_flag", &ctx)
            .expect("missing flag is zero")
    );
    assert!(
        !store
            .handle_predicate("HPLESSTHAN-nobody-hp_half", &ctx)
            .expect("missing character")
    );
    store.character_mut(a).expect("A").set_hp(0);
    assert!(store.handle_predicate("ISDEAD-A", &ctx).expect("dead hp"));

    // POS- scans the backpack and child containers for placement identity.
    let sword_key = store
        .register_placement(1, PlacementDef::new("sword", "weapon"))
        .expect("sword");
    let sword = store
        .spawn_object(
            ObjectSpawn::new("sword", "weapon")
                .with_map("new")
                .with_placement(sword_key),
        )
        .expect("sword");
    store.character_mut(c).expect("C").backpack[0] = Some(sword);
    assert!(
        store
            .handle_predicate("POS-C-sword", &ctx)
            .expect("holds sword")
    );
    assert!(
        !store
            .handle_predicate("POS-B-sword", &ctx)
            .expect("B lacks sword")
    );
    assert!(
        !store
            .handle_predicate("POS-C-unknown", &ctx)
            .expect("unknown object")
    );
    assert!(
        !store
            .handle_predicate("POS-NOBODY-sword", &ctx)
            .expect("missing char")
    );
    let gem_key = store
        .register_placement(1, PlacementDef::new("gem", "gem"))
        .expect("gem");
    let bag = store
        .spawn_object(
            ObjectSpawn::new("bag", "container")
                .with_map("new")
                .with_placement(sword_key),
        )
        .expect("bag");
    let gem = store
        .spawn_object(
            ObjectSpawn::new("gem", "gem")
                .with_map("new")
                .with_placement(gem_key),
        )
        .expect("gem");
    store.attach_child(bag, gem).expect("attach");
    store.character_mut(c).expect("C").backpack[1] = Some(bag);
    assert!(
        store
            .handle_predicate("POS-C-gem", &ctx)
            .expect("nested gem")
    );

    // Unsupported and malformed predicates are explicit errors.
    assert_eq!(
        store
            .handle_predicate("FLYING-DOVE", &ctx)
            .expect_err("unsupported"),
        EntityError::UnsupportedPredicate("FLYING-DOVE".to_owned())
    );
    assert_eq!(
        store
            .handle_predicate("INAREA-P", &ctx)
            .expect_err("malformed"),
        EntityError::MalformedPredicate("INAREA-P".to_owned())
    );
    assert!(!handles_predicate("FLYING-DOVE"));
    assert!(handles_predicate("DISTFROM-B-C-1"));
    assert!(handles_predicate("thislevel-demo"));
}

#[test]
fn entity_command_registry_unknown_commands_and_value_adapter() {
    assert!(ENTITY_COMMANDS.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        ENTITY_COMMANDS
            .iter()
            .all(|name| *name == name.to_ascii_lowercase())
    );
    assert!(
        ENTITY_PREDICATE_PREFIXES
            .windows(2)
            .all(|pair| pair[0] < pair[1])
    );
    assert!(handles_command("PlaceC"));
    assert!(handles_command("deleteobjectsInBackpackWithID"));
    assert!(!handles_command("movec"));

    let mut store = EntityStore::new();
    let mut ctx = TestContext::with_map("demo");
    assert_eq!(
        store
            .handle_command("MoveC", &strings(&["P", "p"]), &mut ctx)
            .expect_err("unsupported command"),
        EntityError::UnsupportedCommand("MoveC".to_owned())
    );
    assert_eq!(
        store
            .handle_command("SetHP", &strings(&["P"]), &mut ctx)
            .expect_err("arity"),
        EntityError::WrongArgumentCount {
            command: "sethp".to_owned(),
            expected: "2".to_owned(),
            got: 1
        }
    );

    // Case-insensitive command names and quoted Text values.
    let mut placement = PlacementDef::new("sword", "weapon");
    placement.value = 10;
    store.register_placement(1, placement).expect("placement");
    store
        .handle_value_command(
            "AddCharacter",
            &[
                opensoulbringer::script::Value::Word("P".to_owned()),
                opensoulbringer::script::Value::Word("model".to_owned()),
            ],
            &mut ctx,
        )
        .expect("AddCharacter via values");
    store
        .spawn_character_from_definition("P", WorldPosition::default(), 0.0)
        .expect("activate P");
    let result = store
        .handle_value_command(
            "AwardOb",
            &[
                opensoulbringer::script::Value::Word("P".to_owned()),
                opensoulbringer::script::Value::Text("sword".to_owned()),
                opensoulbringer::script::Value::Text("Magic Sword".to_owned()),
                opensoulbringer::script::Value::Int(4),
            ],
            &mut ctx,
        )
        .expect("AwardOb via values");
    match result {
        CommandResult::ObjectAwarded {
            object_id: Some(id),
            count,
            ..
        } => {
            assert_eq!(count, 4);
            assert_eq!(store.object(id).expect("object").name, "Magic Sword");
        }
        other => panic!("unexpected: {other:?}"),
    }

    // Lowercase variants from the corpus.
    assert_eq!(
        store
            .handle_command("IdoorLocked", &strings(&["missing"]), &mut ctx)
            .expect_err("door missing"),
        EntityError::DoorNameNotFound("missing".to_owned())
    );
}

#[test]
fn entity_nwobj_placement_conversion_and_errors() {
    let object = opensoulbringer::data::nwobj::WorldObject {
        line: 2,
        item_type: "sack".to_owned(),
        id: "crate1".to_owned(),
        map: "tpalace".to_owned(),
        count: 1,
        x: 17_881,
        y: 21_524,
        field6: 200,
        field7: 0,
        contents_count: 1,
        chance: 100,
        contents: vec![opensoulbringer::data::nwobj::ContainerItem {
            line: 3,
            item_type: "ptn_booze".to_owned(),
            id: "tpal9".to_owned(),
            count: 2,
            chance: 90,
        }],
    };
    let def = ObjectPlacementDef::from_nwobj(&object).expect("convert");
    assert_eq!(def.item_type, "sack");
    assert_eq!(def.id, "crate1");
    assert_eq!(def.map, "tpalace");
    assert_eq!((def.x, def.y, def.z_offset), (17_881, 21_524, 200));
    assert_eq!(def.initially_visible, false);
    assert_eq!(def.visible, false);
    assert_eq!(def.placed, false);
    assert_eq!(def.contents.len(), 1);
    assert_eq!(def.contents[0].id, "tpal9");
    assert_eq!(def.contents[0].count, 2);
    assert_eq!(def.contents[0].chance, 90);

    let mut bad = object.clone();
    bad.x = 70_000;
    assert!(matches!(
        ObjectPlacementDef::from_nwobj(&bad).expect_err("range"),
        EntityError::InvalidRecordData { .. }
    ));
    let mut bad_z = object;
    bad_z.field6 = u32::MAX;
    assert!(matches!(
        ObjectPlacementDef::from_nwobj(&bad_z).expect_err("z range"),
        EntityError::InvalidRecordData { .. }
    ));
}

#[test]
fn entity_snapshot_is_stable_ordered_and_deterministic() {
    fn build() -> EntityStore {
        let mut store = EntityStore::new();
        let mut ctx = TestContext::with_map("demo");
        ctx.default_height = Some(50);
        ctx.add_position(NamedPosition {
            name: "p1".to_owned(),
            x: 300,
            y: 400,
            angle: 1.0,
            size_a: 20,
            size_b: 60,
            linked_id: None,
        });
        store
            .handle_command("AddCharacter", &strings(&["P", "model_p"]), &mut ctx)
            .expect("define");
        store
            .handle_command("AddCharacter", &strings(&["ALLIS", "model_a"]), &mut ctx)
            .expect("define");
        store
            .add_pending_character(PendingCharacter::new("PENDING", "model_pending"))
            .expect("pending");
        store
            .register_placement(0, PlacementDef::new("sword", "weapon"))
            .expect("placement");
        let mut placement =
            ObjectPlacementDef::new("gem", "tiger1", "demo", 2, 512, 768, 10, true, 100);
        placement.contents.push(ObjectContentDef {
            item_type: "coin".to_owned(),
            id: "c1".to_owned(),
            count: 1,
            chance: 100,
        });
        store
            .add_object_placement(placement)
            .expect("placement def");
        place_character(&mut store, &mut ctx, "P", "p1");
        place_character(&mut store, &mut ctx, "ALLIS", "p1");
        store
            .spawn_visible_map_objects("demo", &mut ctx)
            .expect("spawn map objects");
        store
            .handle_command("AwardOb", &strings(&["P", "sword", "Blade"]), &mut ctx)
            .expect("award");
        store.add_door(DoorSpawn::new("d1", "demo")).expect("door");
        store
            .add_door(DoorSpawn::new("d2", "demo").with_state(DoorState::Open))
            .expect("door");
        store
            .handle_command("RDoorClosed", &strings(&["d2"]), &mut ctx)
            .expect("remote close");
        store.tick();
        store.tick();
        store
    }

    let a = build();
    let b = build();
    let snap_a = a.snapshot();
    let snap_b = b.snapshot();
    assert_eq!(snap_a, snap_b);
    assert_eq!(a, b);
    assert_eq!(snap_a.tick, 2);
    assert_eq!(snap_a.definitions.len(), 2);
    assert_eq!(snap_a.pending_characters.len(), 1);
    assert_eq!(snap_a.object_placements.len(), 1);
    assert_eq!(snap_a.object_placements[0].placed, true);
    assert_eq!(snap_a.characters.len(), 2);
    assert!(
        snap_a
            .characters
            .windows(2)
            .all(|pair| pair[0].id < pair[1].id)
    );
    assert!(
        snap_a
            .objects
            .windows(2)
            .all(|pair| pair[0].id < pair[1].id)
    );
    assert!(snap_a.doors.windows(2).all(|pair| pair[0].id < pair[1].id));
    assert_eq!(
        snap_a.entities.len(),
        snap_a.characters.len() + snap_a.objects.len() + snap_a.doors.len()
    );
    assert_eq!(snap_a.entities[0].kind(), EntityKind::Character);
    assert_eq!(
        snap_a.entities[0].entity_ref(),
        EntityRef::Character(CharacterId(1))
    );
    assert!(matches!(snap_a.entities[0], EntitySnapshot::Character(_)));
    let object_index = snap_a.characters.len();
    assert_eq!(snap_a.entities[object_index].kind(), EntityKind::Object);
    assert_eq!(
        snap_a.entities[object_index].entity_ref(),
        EntityRef::Object(snap_a.objects[0].id)
    );
    let door_index = object_index + snap_a.objects.len();
    assert_eq!(snap_a.entities[door_index].kind(), EntityKind::Door);
    assert!(matches!(
        snap_a.entities[door_index],
        EntitySnapshot::Door(_)
    ));
    assert!(snap_a.cell_heads.windows(2).all(|pair| {
        (pair[0].map.as_str(), pair[0].cell_x, pair[0].cell_y)
            < (pair[1].map.as_str(), pair[1].cell_x, pair[1].cell_y)
    }));

    let p_snap = &snap_a.characters[0];
    assert_eq!(p_snap.script_id, "P");
    assert_eq!(p_snap.position, WorldPosition::new(310, 430, 50));
    assert!(p_snap.is_alive());
    assert_eq!(p_snap.raw_body.len(), CHARACTER_RECORD_SIZE);
    let door_snap = &snap_a.doors[1];
    assert_eq!(door_snap.state, DoorState::Closing);
    assert!(door_snap.is_closed_predicate());
    assert!(door_snap.is_transitional());
    assert!(!door_snap.is_not_a_door());
    assert_eq!(snap_a.objects[0].child_ids().len(), 1);
    assert!(!snap_a.objects[0].is_identified());

    // Snapshot changes after mutation.
    let mut changed = a.clone();
    changed.character_by_name_mut("P").expect("P").set_hp(1);
    assert_ne!(changed.snapshot(), snap_a);
}
