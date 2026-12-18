//! Entity module (Phase 4.2).
//!
//! This module owns live entity state for characters, world/inventory objects,
//! and doors. It provides stable session IDs, case-insensitive name lookup,
//! deterministic ticks, script command/predicate handlers, snapshots, and
//! save-facing raw record conversion.
//!
//! The entity module does not depend on `crate::world` or `crate::session`.
//! Script handlers use [`EntityContext`] for map, position, area, cart, terrain,
//! flag, and message queries.
//!
//! See `docs/notes/entity-implementation.md` for the API summary and the
//! verification status of each behavior.

mod bytes;

pub mod character;
pub mod context;
pub mod door;
pub mod error;
pub mod ids;
pub mod object;
pub mod save;
pub mod script;
pub mod snapshot;
pub mod store;

pub use character::{
    ActorModelState, AiBehaviorMode, Alignment, CHARACTER_PANEL_STAT_SLOTS, Character,
    CharacterAiState, CharacterDefinition, CharacterSpawn, DEFAULT_CHARACTER_MAX_HP,
    DEFAULT_INVENTORY_CAPACITY, EP_HIGH_LEVEL_THRESHOLD_STEP, EP_LEVEL_THRESHOLDS,
    EP_LEVEL_UP_POINTS, MAX_CHARACTER_LEVEL, PendingCharacter, WalkMode, ep_level_threshold,
};
pub use context::{DeleteScope, EntityContext, EntityMessage, NamedPosition};
pub use door::{
    DEFAULT_DOOR_SPEED, DOOR_FLAG_NOT_A_DOOR, Door, DoorComponent, DoorSpawn, DoorState,
};
pub use error::EntityError;
pub use ids::{
    CellKey, CharacterId, DoorId, EntityKind, EntityRef, ObjectId, PlacementKey, WorldPosition,
};
pub use object::{
    OBJECT_FLAG_ACTIVE, OBJECT_FLAG_IDENTIFIED, Object, ObjectContentDef, ObjectPlacementDef,
    ObjectSpawn, PLACEMENT_FLAG_IDENTIFIED, PLACEMENT_LAYERS, PlacementDef, PlacementTable,
};
pub use save::{
    ACTOR_MODEL_RECORD_SIZE, BACKPACK_SLOT_COUNT, CHARACTER_PROFILE_FLOATS_OFFSET,
    CHARACTER_RECORD_SIZE, CHARACTER_SERIAL_ID_OFFSET, CHARACTER_STATS_OFFSET, CHILD_SLOT_COUNT,
    CellHeadSaveRecord, CharacterSaveRecord, DOOR_COMPONENT_SLOT_COUNT, DOOR_RECORD_SIZE,
    DoorSaveRecord, EXTRA_REF_COUNT, EntitySaveData, HELD_SLOT_COUNT, OBJECT_RECORD_SIZE,
    ObjectSaveRecord, SaveIndex,
};
pub use script::{
    CommandResult, ENTITY_COMMANDS, ENTITY_PREDICATE_PREFIXES, handles_command, handles_predicate,
};
pub use snapshot::{
    CellHeadSnapshot, CharacterSnapshot, DoorSnapshot, EntitySnapshot, EntityStoreSnapshot,
    ObjectSnapshot,
};
pub use store::{DoorTransition, EntityStore, EntityTickReport};
