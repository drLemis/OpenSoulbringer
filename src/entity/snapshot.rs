//! Read-only entity snapshots with stable ordering.

use super::character::{
    ActorModelState, Character, CharacterAiState, CharacterDefinition, PendingCharacter,
};
use super::door::{Door, DoorComponent, DoorState};
use super::ids::{
    CharacterId, DoorId, EntityKind, EntityRef, ObjectId, PlacementKey, WorldPosition,
};
use super::object::{Object, ObjectPlacementDef};
use super::save::{BACKPACK_SLOT_COUNT, CHILD_SLOT_COUNT, EXTRA_REF_COUNT, HELD_SLOT_COUNT};
use super::store::EntityStore;

/// Snapshot of one live character.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSnapshot {
    pub id: CharacterId,
    pub script_id: String,
    pub profile: String,
    pub model_index: Option<u32>,
    pub position: WorldPosition,
    pub facing: f32,
    pub actor_model: ActorModelState,
    pub actor_handle: Option<u32>,
    pub hp: i16,
    pub max_hp: i16,
    pub secondary: [i16; 2],
    pub ep: u32,
    /// Level byte at `+0x38` (low byte of `flags`).
    pub level: u8,
    pub gold: u32,
    pub flags: u32,
    pub stats: [u16; 10],
    pub profile_floats: [f32; 25],
    pub inventory_capacity: u8,
    pub backpack: [Option<ObjectId>; BACKPACK_SLOT_COUNT],
    pub held: [Option<ObjectId>; HELD_SLOT_COUNT],
    pub extra_refs: [Option<ObjectId>; EXTRA_REF_COUNT],
    pub serial_id: u32,
    pub alive: bool,
    pub visible: bool,
    pub mcap: bool,
    pub ai: CharacterAiState,
    /// Raw `0x1D0`-byte record template for save/inspection.
    pub raw_body: Vec<u8>,
}

impl CharacterSnapshot {
    /// True when the character is dead by the `ISDEAD-` rule.
    pub fn is_dead(&self) -> bool {
        !self.alive || self.hp < 1
    }

    /// True when the character is alive.
    pub fn is_alive(&self) -> bool {
        !self.is_dead()
    }
}

impl From<&Character> for CharacterSnapshot {
    fn from(character: &Character) -> Self {
        Self {
            id: character.id,
            script_id: character.script_id.clone(),
            profile: character.profile.clone(),
            model_index: character.model_index,
            position: character.position,
            facing: character.facing,
            actor_model: character.actor_model.clone(),
            actor_handle: character.actor_handle,
            hp: character.hp,
            max_hp: character.max_hp,
            secondary: character.secondary,
            ep: character.ep,
            level: character.level(),
            gold: character.gold,
            flags: character.flags,
            stats: character.stats,
            profile_floats: character.profile_floats,
            inventory_capacity: character.inventory_capacity,
            backpack: character.backpack,
            held: character.held,
            extra_refs: character.extra_refs,
            serial_id: character.serial_id,
            alive: character.alive,
            visible: character.visible,
            mcap: character.mcap,
            ai: character.ai.clone(),
            raw_body: character.raw_bytes().to_vec(),
        }
    }
}

/// Snapshot of one live object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSnapshot {
    pub id: ObjectId,
    pub name: String,
    pub item_type: String,
    pub map: String,
    pub x: u16,
    pub y: u16,
    pub z: u16,
    pub unknown_06: u16,
    pub definition_index: Option<u32>,
    pub orientation: u16,
    pub placement_value: u16,
    pub placement: Option<PlacementKey>,
    pub cell_next: Option<ObjectId>,
    pub sub_slot: u8,
    pub flags: u8,
    pub stack_count: u16,
    pub children: [Option<ObjectId>; CHILD_SLOT_COUNT],
    pub child_slot_count: u8,
    /// Raw `0xC0`-byte record template for save/inspection.
    pub raw_body: Vec<u8>,
}

impl ObjectSnapshot {
    /// True when flag bit 1 (identified) is set.
    pub fn is_identified(&self) -> bool {
        self.flags & super::object::OBJECT_FLAG_IDENTIFIED != 0
    }

    /// Child object IDs in slot order.
    pub fn child_ids(&self) -> Vec<ObjectId> {
        self.children.iter().flatten().copied().collect()
    }
}

impl From<&Object> for ObjectSnapshot {
    fn from(object: &Object) -> Self {
        Self {
            id: object.id,
            name: object.name.clone(),
            item_type: object.item_type.clone(),
            map: object.map.clone(),
            x: object.x,
            y: object.y,
            z: object.z,
            unknown_06: object.unknown_06,
            definition_index: object.definition_index,
            orientation: object.orientation,
            placement_value: object.placement_value,
            placement: object.placement,
            cell_next: object.cell_next,
            sub_slot: object.sub_slot,
            flags: object.flags,
            stack_count: object.stack_count,
            children: object.children,
            child_slot_count: object.child_slot_count,
            raw_body: object.raw_bytes().to_vec(),
        }
    }
}

/// Snapshot of one live door.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorSnapshot {
    pub id: DoorId,
    pub name: String,
    pub map: String,
    pub component_count: u8,
    pub components: [DoorComponent; super::save::DOOR_COMPONENT_SLOT_COUNT],
    pub state: DoorState,
    pub flags: u8,
    pub speed: f32,
    pub closed_ratio: f32,
    pub keys: Vec<String>,
    /// Raw `0xE0`-byte record template for save/inspection.
    pub raw_body: Vec<u8>,
}

impl DoorSnapshot {
    /// True for `DOOROPEN-`.
    pub fn is_open_predicate(&self) -> bool {
        self.state.is_open_predicate()
    }

    /// True for `DOORCLOSED-` when the door exists.
    pub fn is_closed_predicate(&self) -> bool {
        !self.state.is_open_predicate()
    }

    /// True when the door is in a transitional state.
    pub fn is_transitional(&self) -> bool {
        self.state.is_transitional()
    }

    /// True for `NotADoor`.
    pub fn is_not_a_door(&self) -> bool {
        self.flags & super::door::DOOR_FLAG_NOT_A_DOOR != 0
    }
}

impl From<&Door> for DoorSnapshot {
    fn from(door: &Door) -> Self {
        Self {
            id: door.id,
            name: door.name.clone(),
            map: door.map.clone(),
            component_count: door.component_count,
            components: door.components,
            state: door.state,
            flags: door.flags,
            speed: door.speed,
            closed_ratio: door.closed_ratio,
            keys: door.keys.clone(),
            raw_body: door.raw_bytes().to_vec(),
        }
    }
}

/// Tagged snapshot of one entity.
#[derive(Debug, Clone, PartialEq)]
pub enum EntitySnapshot {
    Character(CharacterSnapshot),
    Object(ObjectSnapshot),
    Door(DoorSnapshot),
}

impl EntitySnapshot {
    /// Entity kind tag.
    pub fn kind(&self) -> EntityKind {
        match self {
            Self::Character(_) => EntityKind::Character,
            Self::Object(_) => EntityKind::Object,
            Self::Door(_) => EntityKind::Door,
        }
    }

    /// Entity reference.
    pub fn entity_ref(&self) -> EntityRef {
        match self {
            Self::Character(character) => EntityRef::Character(character.id),
            Self::Object(object) => EntityRef::Object(object.id),
            Self::Door(door) => EntityRef::Door(door.id),
        }
    }
}

/// One cell-chain head for renderer or save inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellHeadSnapshot {
    /// Case-folded map tag.
    pub map: String,
    /// Cell X.
    pub cell_x: u16,
    /// Cell Y.
    pub cell_y: u16,
    /// Head object.
    pub head: ObjectId,
}

/// Stable read-only snapshot of the entire entity store.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityStoreSnapshot {
    /// Completed deterministic ticks.
    pub tick: u64,
    /// Character definitions in case-folded ID order.
    pub definitions: Vec<CharacterDefinition>,
    /// Pending character templates in case-folded ID order.
    pub pending_characters: Vec<PendingCharacter>,
    /// Top-level object placement definitions in registration order.
    pub object_placements: Vec<ObjectPlacementDef>,
    /// Cell-chain heads in `(map, cell_x, cell_y)` order.
    pub cell_heads: Vec<CellHeadSnapshot>,
    /// Active characters in ascending ID order.
    pub characters: Vec<CharacterSnapshot>,
    /// Active objects in ascending ID order.
    pub objects: Vec<ObjectSnapshot>,
    /// Active doors in ascending ID order.
    pub doors: Vec<DoorSnapshot>,
    /// All entities in stable order: characters, then objects, then doors.
    pub entities: Vec<EntitySnapshot>,
}

impl EntityStore {
    /// Build a read-only snapshot with stable ordering.
    pub fn snapshot(&self) -> EntityStoreSnapshot {
        let definitions = self.definitions.values().cloned().collect();
        let pending_characters = self.pending_characters.values().cloned().collect();
        let object_placements = self.object_placements.clone();
        let cell_heads = self
            .cell_heads
            .iter()
            .map(|(key, head)| CellHeadSnapshot {
                map: key.map.clone(),
                cell_x: key.cell_x,
                cell_y: key.cell_y,
                head: *head,
            })
            .collect();
        let characters: Vec<CharacterSnapshot> = self
            .characters
            .values()
            .map(CharacterSnapshot::from)
            .collect();
        let objects: Vec<ObjectSnapshot> =
            self.objects.values().map(ObjectSnapshot::from).collect();
        let doors: Vec<DoorSnapshot> = self.doors.values().map(DoorSnapshot::from).collect();
        let mut entities = Vec::with_capacity(characters.len() + objects.len() + doors.len());
        entities.extend(characters.iter().cloned().map(EntitySnapshot::Character));
        entities.extend(objects.iter().cloned().map(EntitySnapshot::Object));
        entities.extend(doors.iter().cloned().map(EntitySnapshot::Door));
        EntityStoreSnapshot {
            tick: self.tick,
            definitions,
            pending_characters,
            object_placements,
            cell_heads,
            characters,
            objects,
            doors,
            entities,
        }
    }
}
