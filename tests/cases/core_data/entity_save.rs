use opensoulbringer::entity::*;

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn i16_at(bytes: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn i32_at(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn f32_at(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn cstr_at(bytes: &[u8], offset: usize, len: usize) -> String {
    let field = &bytes[offset..offset + len];
    let end = field.iter().position(|byte| *byte == 0).unwrap_or(len);
    String::from_utf8(field[..end].to_vec()).expect("ascii")
}

#[test]
fn entity_save_records_convert_pointers_and_preserve_raw_fields() {
    let mut store = EntityStore::new();

    let mut object1_raw = vec![0u8; OBJECT_RECORD_SIZE];
    object1_raw[0x06..0x08].copy_from_slice(&0x9999u16.to_le_bytes());
    object1_raw[0xB1..0xB3].copy_from_slice(&[0xAB, 0xCD]);
    let mut object1_spawn = ObjectSpawn::new("crate1", "sack");
    object1_spawn.map = "demo".to_owned();
    object1_spawn.x = 512;
    object1_spawn.y = 768;
    object1_spawn.z = 123;
    object1_spawn.definition_index = Some(4);
    object1_spawn.orientation = 90;
    object1_spawn.placement_value = 2800;
    object1_spawn.placement = Some(PlacementKey::new(2, 198));
    object1_spawn.sub_slot = 2;
    object1_spawn.flags = OBJECT_FLAG_ACTIVE | OBJECT_FLAG_IDENTIFIED;
    object1_spawn.stack_count = 5;
    object1_spawn.child_slot_count = 25;
    object1_spawn.raw_record = Some(object1_raw);
    let object1 = store.spawn_object(object1_spawn).expect("object1");
    assert_eq!(object1, ObjectId(1));

    let mut object2_spawn = ObjectSpawn::new("gem", "gem");
    object2_spawn.map = "demo".to_owned();
    object2_spawn.x = 512;
    object2_spawn.y = 768;
    object2_spawn.z = 0;
    let object2 = store.spawn_object(object2_spawn).expect("object2");
    assert_eq!(object2, ObjectId(2));
    store.attach_child(object1, object2).expect("attach child");

    let mut raw = vec![0u8; CHARACTER_RECORD_SIZE];
    raw[0xAC..0xB0].copy_from_slice(&0x1122_3344u32.to_le_bytes());
    raw[0xB0..0xB4].copy_from_slice(&0x5566_7788u32.to_le_bytes());
    raw[0xB4..0xB8].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    raw[0x165..0x168].copy_from_slice(&[1, 2, 3]);
    let mut spawn = CharacterSpawn::new("P", "player_model");
    spawn.hp = 45;
    spawn.max_hp = 90;
    spawn.secondary = [100, 77];
    spawn.ep = 12;
    spawn.gold = 7;
    spawn.flags = 0x201;
    spawn.stats = [9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
    spawn.unknown_3c = 55;
    spawn.profile_floats[0] = 0.25;
    spawn.profile_floats[24] = 1.0;
    spawn.unknown_a8 = 66;
    spawn.backpack[0] = Some(object1);
    spawn.backpack[3] = Some(object2);
    spawn.held[1] = Some(object1);
    spawn.extra_refs[0] = Some(object1);
    spawn.serial_id = Some(10_005);
    spawn.actor_model.profile_count = 3;
    spawn.actor_model.template_ones = vec![7, 8, 9];
    spawn.actor_model.random_value = 3430;
    spawn.actor_model.word_40 = 42;
    spawn.raw_record = Some(raw);
    let stats = spawn.stats;
    let character_id = store.spawn_character(spawn).expect("P");
    assert_eq!(character_id, CharacterId(1));

    let component = DoorComponent {
        object_index: 9,
        closed_position: [0x6000, 0x400, 0x6800],
        open_position: [0x6000, 0x800, 0x6800],
        angle_1: 1.5708,
        angle_2: 3.1416,
    };
    let mut door_raw = vec![0u8; DOOR_RECORD_SIZE];
    door_raw[0x93] = 0x77;
    door_raw[0xDD..0xE0].copy_from_slice(&[0x12, 0x34, 0x56]);
    let mut door_spawn = DoorSpawn::new("guild_door", "eriv");
    door_spawn.components = vec![component];
    door_spawn.component_count = Some(1);
    door_spawn.state = DoorState::Locked;
    door_spawn.flags = DOOR_FLAG_NOT_A_DOOR;
    door_spawn.speed = 0.003;
    door_spawn.closed_ratio = Some(1.0);
    door_spawn.raw_record = Some(door_raw);
    let door_id = store.add_door(door_spawn).expect("door");
    assert_eq!(door_id, DoorId(1));

    // Snapshot raw bodies match the live templates before conversion.
    let snapshot = store.snapshot();
    assert_eq!(
        snapshot.characters[0].raw_body,
        store.character(character_id).expect("P").raw_bytes()
    );
    assert_eq!(
        snapshot.objects[0].raw_body,
        store.object(object1).expect("obj1").raw_bytes()
    );
    assert_eq!(
        snapshot.doors[0].raw_body,
        store.door(door_id).expect("door").raw_bytes()
    );

    let index = store.save_index();
    assert_eq!(index.object_index(object1), Some(0));
    assert_eq!(index.object_index(object2), Some(1));
    assert_eq!(index.character_index(character_id), Some(0));
    assert_eq!(index.object_index_or_null(None), -1);
    assert_eq!(index.object_index_or_null(Some(object2)), 1);
    assert_eq!(index.character_index_or_null(Some(character_id)), 0);
    assert_eq!(index.character_index_or_null(None), -1);

    let data = store.save_data();
    assert_eq!(data.characters.len(), 1);
    assert_eq!(data.objects.len(), 2);
    assert_eq!(data.doors.len(), 1);

    let record = &data.characters[0];
    assert_eq!(record.script_id, "P");
    assert_eq!(record.serial_id, 10_005);
    assert_eq!(record.body.len(), CHARACTER_RECORD_SIZE);
    assert_eq!(record.profile_array_count, 3);
    assert_eq!(record.profile_array, vec![7, 8, 9]);
    assert_eq!(record.random_value, 3430);
    assert_eq!(record.word_40, 42);
    assert_eq!(record.extra.len(), 4 + 3 * 4 + 4 + 4);
    assert_eq!(u32_at(&record.extra, 0), 3);
    assert_eq!(u32_at(&record.extra, 4), 7);
    assert_eq!(u32_at(&record.extra, 8), 8);
    assert_eq!(u32_at(&record.extra, 12), 9);
    assert_eq!(u32_at(&record.extra, 16), 3430);
    assert_eq!(u32_at(&record.extra, 20), 42);

    let body = &record.body;
    assert_eq!(cstr_at(body, 0x00, 24), "P");
    for (slot, value) in stats.iter().enumerate() {
        assert_eq!(u16_at(body, 0x18 + slot * 2), *value);
    }
    // Stats slots 8 and 9 occupy +0x28 and +0x2A; the save has no separate
    // padding block there.
    assert_eq!(u16_at(body, 0x28), 17);
    assert_eq!(u16_at(body, 0x2A), 18);
    assert_eq!(i16_at(body, 0x2C), 45);
    assert_eq!(i16_at(body, 0x2E), 90);
    assert_eq!(i16_at(body, 0x30), 100);
    assert_eq!(i16_at(body, 0x32), 77);
    assert_eq!(u32_at(body, 0x34), 12);
    assert_eq!(u32_at(body, 0x38), 0x201);
    assert_eq!(u32_at(body, 0x3C), 55);
    assert_eq!(f32_at(body, 0x40), 0.25);
    assert_eq!(f32_at(body, 0x40 + 24 * 4), 1.0);
    assert_eq!(u32_at(body, 0xA4), 7);
    assert_eq!(u32_at(body, 0xA8), 66);
    assert_eq!(u32_at(body, 0xAC), 0x1122_3344);
    assert_eq!(u32_at(body, 0xB0), 0x5566_7788);
    assert_eq!(&body[0xB4..0xB8], &[0xDE, 0xAD, 0xBE, 0xEF]);
    assert_eq!(i32_at(body, 0x100), 0);
    assert_eq!(i32_at(body, 0x104), -1);
    assert_eq!(i32_at(body, 0x10C), 1);
    assert_eq!(body[0x164], 25);
    assert_eq!(&body[0x165..0x168], &[1, 2, 3]);
    assert_eq!(i32_at(body, 0x174), -1);
    assert_eq!(i32_at(body, 0x178), 0);
    assert_eq!(i32_at(body, 0x17C), -1);
    assert_eq!(i32_at(body, 0x180), 0);
    assert_eq!(i32_at(body, 0x184), -1);
    assert_eq!(u32_at(body, 0x1CC), 10_005);

    let object1_record = &data.objects[0];
    assert_eq!(object1_record.id, object1);
    assert_eq!(object1_record.name, "crate1");
    assert_eq!(object1_record.map, "demo");
    assert_eq!(object1_record.body.len(), OBJECT_RECORD_SIZE);
    let body = &object1_record.body;
    assert_eq!(u16_at(body, 0x00), 512);
    assert_eq!(u16_at(body, 0x02), 123);
    assert_eq!(u16_at(body, 0x04), 768);
    assert_eq!(u16_at(body, 0x06), 0x9999);
    assert_eq!(i32_at(body, 0x08), 4);
    assert_eq!(u16_at(body, 0x0C), 90);
    assert_eq!(u16_at(body, 0x0E), 2800);
    assert_eq!(body[0x10], 2);
    assert_eq!(body[0x11], 0);
    assert_eq!(u16_at(body, 0x12), 198);
    assert_eq!(i32_at(body, 0x14), -1);
    assert_eq!(cstr_at(body, 0x18, 32), "crate1");
    assert_eq!(cstr_at(body, 0x38, 32), "demo");
    assert_eq!(body[0x48], 2);
    assert_eq!(body[0x49], 3);
    assert_eq!(u16_at(body, 0x4A), 5);
    assert_eq!(i32_at(body, 0x4C), 1);
    assert_eq!(i32_at(body, 0x50), -1);
    assert_eq!(body[0xB0], 25);
    assert_eq!(&body[0xB1..0xB3], &[0xAB, 0xCD]);

    let object2_record = &data.objects[1];
    assert_eq!(object2_record.id, object2);
    let body = &object2_record.body;
    assert_eq!(i32_at(body, 0x08), -1);
    assert_eq!(body[0x10], 0xFF);
    assert_eq!(u16_at(body, 0x12), 0);
    assert_eq!(i32_at(body, 0x14), 0);
    assert_eq!(i32_at(body, 0x4C), -1);
    assert_eq!(body[0xB0], 0);

    let door_record = &data.doors[0];
    assert_eq!(door_record.id, door_id);
    assert_eq!(door_record.name, "guild_door");
    assert_eq!(door_record.map, "eriv");
    assert_eq!(door_record.body.len(), DOOR_RECORD_SIZE);
    let body = &door_record.body;
    assert_eq!(u32_at(body, 0x00), 9);
    assert_eq!(u32_at(body, 0x04), 0x6000);
    assert_eq!(u32_at(body, 0x08), 0x400);
    assert_eq!(u32_at(body, 0x0C), 0x6800);
    assert_eq!(u32_at(body, 0x10), 0x6000);
    assert_eq!(u32_at(body, 0x14), 0x800);
    assert_eq!(u32_at(body, 0x18), 0x6800);
    assert!((f32_at(body, 0x1C) - 1.5708).abs() < 1e-4);
    assert!((f32_at(body, 0x20) - 3.1416).abs() < 1e-4);
    assert_eq!(u32_at(body, 0x24), 0);
    assert_eq!(body[0x90], 1);
    assert_eq!(body[0x91], 2);
    assert_eq!(body[0x92], 1);
    assert_eq!(body[0x93], 0x77);
    assert_eq!(cstr_at(body, 0x94, 32), "guild_door");
    assert!((f32_at(body, 0xB4) - 0.003).abs() < 1e-7);
    assert_eq!(f32_at(body, 0xB8), 1.0);
    assert_eq!(body[0xBC], 0);
    assert_eq!(cstr_at(body, 0xBD, 32), "eriv");
    assert_eq!(&body[0xDD..0xE0], &[0x12, 0x34, 0x56]);

    // Cell-head entries reference the head object index.
    assert_eq!(
        data.cell_heads,
        vec![CellHeadSaveRecord {
            map: "demo".to_owned(),
            cell_x: 2,
            cell_y: 3,
            head: object2,
            head_index: 1,
        }]
    );

    // Save data is deterministic for equal stores.
    let clone = store.clone();
    assert_eq!(clone.save_data(), data);
    assert_eq!(clone.save_index(), index);
}

#[test]
fn entity_actor_handle_is_patched_into_body_and_unknown_pointer_is_kept() {
    let mut store = EntityStore::new();
    let mut raw = vec![0u8; CHARACTER_RECORD_SIZE];
    raw[0xAC..0xB0].copy_from_slice(&0xAABB_CCDDu32.to_le_bytes());
    raw[0xB0..0xB4].copy_from_slice(&0x1111_2222u32.to_le_bytes());
    let mut spawn = CharacterSpawn::new("P", "model");
    spawn.actor_handle = Some(0xCAFE_BABE);
    spawn.raw_record = Some(raw);
    let id = store.spawn_character(spawn).expect("spawn");
    let data = store.save_data();
    let body = &data.characters[0].body;
    assert_eq!(u32_at(body, 0xAC), 0xAABB_CCDD);
    assert_eq!(u32_at(body, 0xB0), 0xCAFE_BABE);
    assert_eq!(data.characters[0].serial_id, 10_000);
    assert_eq!(store.character(id).expect("P").serial_id, 10_000);
}

#[test]
fn entity_invalid_spawns_do_not_consume_ids_or_mutate_state() {
    let mut store = EntityStore::new();

    let mut bad_character = CharacterSpawn::new("P", "model");
    bad_character.raw_record = Some(vec![0; 4]);
    assert!(matches!(
        store
            .spawn_character(bad_character)
            .expect_err("bad character raw length"),
        EntityError::InvalidRecordData {
            kind: "character",
            ..
        }
    ));
    assert_eq!(store.character_count(), 0);
    assert_eq!(
        store
            .spawn_character(CharacterSpawn::new("P", "model"))
            .expect("valid after failure"),
        CharacterId(1)
    );

    let empty_character = CharacterSpawn::new("", "model");
    assert!(matches!(
        store
            .spawn_character(empty_character)
            .expect_err("empty name"),
        EntityError::InvalidRecordData {
            kind: "character",
            ..
        }
    ));

    let mut empty_definition = CharacterDefinition::new("", "model");
    empty_definition.profile = "model".to_owned();
    assert!(matches!(
        store
            .define_character(empty_definition)
            .expect_err("empty definition id"),
        EntityError::InvalidRecordData {
            kind: "character definition",
            ..
        }
    ));

    let mut bad_object = ObjectSpawn::new("item", "type");
    bad_object.raw_record = Some(vec![0; 3]);
    assert!(matches!(
        store
            .spawn_object(bad_object)
            .expect_err("bad object raw length"),
        EntityError::InvalidRecordData { kind: "object", .. }
    ));
    assert_eq!(store.object_count(), 0);
    let bad_layer = ObjectSpawn::new("item", "type").with_placement(PlacementKey::new(8, 0));
    assert_eq!(
        store.spawn_object(bad_layer).expect_err("bad layer"),
        EntityError::InvalidPlacementLayer(8)
    );
    let mut bad_children = ObjectSpawn::new("item", "type");
    bad_children.child_slot_count = 26;
    assert_eq!(
        store
            .spawn_object(bad_children)
            .expect_err("too many child slots"),
        EntityError::InvalidChildSlotCount(26)
    );
    assert_eq!(
        store
            .spawn_object(ObjectSpawn::new("item", "type"))
            .expect("valid after failure"),
        ObjectId(1)
    );

    let mut bad_door = DoorSpawn::new("d1", "demo");
    bad_door.raw_record = Some(vec![0; 3]);
    assert!(matches!(
        store.add_door(bad_door).expect_err("bad door raw length"),
        EntityError::InvalidRecordData { kind: "door", .. }
    ));
    assert_eq!(store.door_count(), 0);
    let mut bad_components = DoorSpawn::new("d1", "demo");
    bad_components.components = vec![DoorComponent::default(); 5];
    assert_eq!(
        store
            .add_door(bad_components)
            .expect_err("too many components"),
        EntityError::InvalidDoorComponentCount(5)
    );
    let mut bad_speed = DoorSpawn::new("d1", "demo");
    bad_speed.speed = f32::NAN;
    assert!(matches!(
        store.add_door(bad_speed).expect_err("nan speed"),
        EntityError::InvalidRecordData { kind: "door", .. }
    ));
    let mut bad_ratio = DoorSpawn::new("d1", "demo");
    bad_ratio.closed_ratio = Some(f32::INFINITY);
    assert!(matches!(
        store.add_door(bad_ratio).expect_err("infinite ratio"),
        EntityError::InvalidRecordData { kind: "door", .. }
    ));
    let mut bad_angle = DoorSpawn::new("d1", "demo");
    bad_angle.components = vec![DoorComponent {
        angle_1: f32::NAN,
        ..DoorComponent::default()
    }];
    assert!(matches!(
        store.add_door(bad_angle).expect_err("nan angle"),
        EntityError::InvalidRecordData { kind: "door", .. }
    ));
    assert_eq!(store.door_count(), 0);
    assert_eq!(
        store
            .add_door(DoorSpawn::new("d1", "demo"))
            .expect("valid door"),
        DoorId(1)
    );
    assert!(matches!(
        store
            .add_door(DoorSpawn::new("", "demo"))
            .expect_err("empty door name"),
        EntityError::InvalidRecordData { kind: "door", .. }
    ));
    let d2 = store
        .add_door(DoorSpawn::new("d2", "demo"))
        .expect("next door");
    assert_eq!(d2, DoorId(2));
}

#[test]
fn entity_door_component_count_defaults_to_populated_slots() {
    let mut store = EntityStore::new();
    let present = DoorComponent {
        object_index: 3,
        closed_position: [1, 2, 3],
        open_position: [4, 5, 6],
        angle_1: 0.5,
        angle_2: 1.0,
    };
    let mut spawn = DoorSpawn::new("d1", "demo");
    spawn.components = vec![present, DoorComponent::default(), present];
    let id = store.add_door(spawn).expect("door");
    let door = store.door(id).expect("door");
    assert_eq!(door.component_count, 2);
    assert_eq!(door.populated_component_count(), 2);
    assert_eq!(door.components[0], present);
    assert!(!door.components[1].is_present());
    assert_eq!(door.components[2], present);
}

#[test]
fn entity_object_and_door_raw_templates_preserve_magic_tail_and_pads() {
    let mut store = EntityStore::new();
    let mut object_raw = vec![0u8; OBJECT_RECORD_SIZE];
    object_raw[0x06..0x08].copy_from_slice(&0xBEEFu16.to_le_bytes());
    object_raw[0x11] = 0x42;
    object_raw[0xB1..0xC0].fill(0x5A);
    let mut spawn = ObjectSpawn::new("gizmo", "thing");
    spawn.unknown_06 = 0x1111;
    spawn.raw_record = Some(object_raw);
    let id = store.spawn_object(spawn).expect("object");
    assert_eq!(store.object(id).expect("object").unknown_06, 0xBEEF);
    let save = store.save_data();
    let body = &save.objects[0].body;
    assert_eq!(u16_at(body, 0x06), 0xBEEF);
    assert_eq!(body[0x11], 0x42);
    assert_eq!(&body[0xB1..0xC0], &[0x5A; 15]);

    let mut door_raw = vec![0u8; DOOR_RECORD_SIZE];
    door_raw[0x93] = 0x99;
    door_raw[0xBC] = 0x88;
    door_raw[0xDD..0xE0].copy_from_slice(&[9, 8, 7]);
    let mut door_spawn = DoorSpawn::new("d1", "demo");
    door_spawn.raw_record = Some(door_raw);
    let door_id = store.add_door(door_spawn).expect("door");
    store.door_mut(door_id).expect("door").open_direct();
    let save = store.save_data();
    let body = &save.doors[0].body;
    assert_eq!(body[0x91], 0);
    assert_eq!(body[0x93], 0x99);
    assert_eq!(body[0xBC], 0x88);
    assert_eq!(&body[0xDD..0xE0], &[9, 8, 7]);
    assert_eq!(f32_at(body, 0xB8), 0.0);
}
