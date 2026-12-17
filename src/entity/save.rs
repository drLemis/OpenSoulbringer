//! Save-facing entity data for `s_main.sav` (Phase 4.7 support).
//!
//! This module does not read or write save files. It converts live entities
//! into raw record bytes and exposes the pointer-to-index conversion rules
//! verified in `ghidra/notes/entities.md`.

use std::collections::BTreeMap;

use super::ids::{CharacterId, ObjectId};

/// Size of one saved character `P` body record (`0x1D0` bytes).
pub const CHARACTER_RECORD_SIZE: usize = 0x1D0;
/// Size of the runtime actor-model record (`0x44` bytes).
pub const ACTOR_MODEL_RECORD_SIZE: usize = 0x44;
/// Size of one saved object `I` record (`0xC0` bytes).
pub const OBJECT_RECORD_SIZE: usize = 0xC0;
/// Size of one saved door `D` record (`0xE0` bytes).
pub const DOOR_RECORD_SIZE: usize = 0xE0;
/// Number of backpack slots in a character record.
pub const BACKPACK_SLOT_COUNT: usize = 25;
/// Number of child slots in a container object record.
pub const CHILD_SLOT_COUNT: usize = 25;
/// Number of held/equipment object references in a character record.
pub const HELD_SLOT_COUNT: usize = 3;
/// Number of extra object references in a character record.
pub const EXTRA_REF_COUNT: usize = 19;
/// Number of component slots in a door record.
pub const DOOR_COMPONENT_SLOT_COUNT: usize = 4;
/// Character offset of the stat block.
pub const CHARACTER_STATS_OFFSET: usize = 0x18;
/// Character offset of the profile float block.
pub const CHARACTER_PROFILE_FLOATS_OFFSET: usize = 0x40;
/// Character offset of the serial ID.
pub const CHARACTER_SERIAL_ID_OFFSET: usize = 0x1CC;

/// Map from live entity IDs to indices in the save record arrays.
///
/// The save format converts character and object pointer fields to zero-based
/// record indices. A null reference becomes `-1`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveIndex {
    object_by_id: BTreeMap<ObjectId, i32>,
    character_by_id: BTreeMap<CharacterId, i32>,
}

impl SaveIndex {
    /// Build a save index from ordered ID lists.
    pub fn from_ids(objects: &[ObjectId], characters: &[CharacterId]) -> Self {
        let object_by_id = objects
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index as i32))
            .collect();
        let character_by_id = characters
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index as i32))
            .collect();
        Self {
            object_by_id,
            character_by_id,
        }
    }

    /// Object record index, or `None` when the ID is not present.
    pub fn object_index(&self, id: ObjectId) -> Option<i32> {
        self.object_by_id.get(&id).copied()
    }

    /// Character record index, or `None` when the ID is not present.
    pub fn character_index(&self, id: CharacterId) -> Option<i32> {
        self.character_by_id.get(&id).copied()
    }

    /// Object index or the save null marker `-1`.
    pub fn object_index_or_null(&self, id: Option<ObjectId>) -> i32 {
        id.and_then(|id| self.object_index(id)).unwrap_or(-1)
    }

    /// Character index or the save null marker `-1`.
    pub fn character_index_or_null(&self, id: Option<CharacterId>) -> i32 {
        id.and_then(|id| self.character_index(id)).unwrap_or(-1)
    }
}

/// Saved character record with its variable-length actor-model trailer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterSaveRecord {
    /// Character script ID.
    pub script_id: String,
    /// Sequential character serial ID (`+0x1CC`).
    pub serial_id: u32,
    /// Raw `0x1D0`-byte P body with pointer fields converted to indices.
    pub body: Vec<u8>,
    /// Profile array length `N` from the actor-model definition.
    pub profile_array_count: u32,
    /// Copied actor-model profile array (`+0x38`).
    pub profile_array: Vec<u32>,
    /// Actor-model random value (`+0x3C`).
    pub random_value: u32,
    /// Actor-model word at `+0x40`.
    pub word_40: u32,
    /// Full variable-length trailer: `N`, `N` dwords, random word, word `+0x40`.
    pub extra: Vec<u8>,
}

/// Saved object record (`I` section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSaveRecord {
    /// Entity ID in the live store.
    pub id: ObjectId,
    /// Object name (`+0x18`).
    pub name: String,
    /// Map tag (`+0x38`).
    pub map: String,
    /// Raw `0xC0`-byte record with definition, cell-next, and child pointers
    /// converted to indices or `-1`.
    pub body: Vec<u8>,
}

/// Saved door record (`D` section).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoorSaveRecord {
    /// Entity ID in the live store.
    pub id: super::ids::DoorId,
    /// Door script ID (`+0x94`).
    pub name: String,
    /// Door map name (`+0xBD`).
    pub map: String,
    /// Raw `0xE0`-byte door record.
    pub body: Vec<u8>,
}

/// One cell-chain head for the `IMID` grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CellHeadSaveRecord {
    /// Case-folded map tag.
    pub map: String,
    /// Cell X (`world_x >> 8`).
    pub cell_x: u16,
    /// Cell Y (`world_y >> 8`).
    pub cell_y: u16,
    /// Head object ID.
    pub head: ObjectId,
    /// Save index of the head object.
    pub head_index: i32,
}

/// Complete entity portion of a save snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySaveData {
    /// Character records in stable ID order.
    pub characters: Vec<CharacterSaveRecord>,
    /// Object records in stable ID order.
    pub objects: Vec<ObjectSaveRecord>,
    /// Door records in stable ID order.
    pub doors: Vec<DoorSaveRecord>,
    /// Cell-chain heads in stable `(map, cell_x, cell_y)` order.
    pub cell_heads: Vec<CellHeadSaveRecord>,
}
