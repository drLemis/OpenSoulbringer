//! Entity store: owned characters, objects, doors, placements, and cells.

use std::collections::{BTreeMap, BTreeSet};

use super::character::{Character, CharacterDefinition, CharacterSpawn, PendingCharacter};
use super::context::EntityContext;
use super::door::{Door, DoorSpawn, DoorState};
use super::error::EntityError;
use super::ids::{
    CellKey, CharacterId, DoorId, EntityRef, ObjectId, PlacementKey, WorldPosition, clamp_z,
    name_key,
};
use super::object::{
    OBJECT_FLAG_ACTIVE, OBJECT_FLAG_IDENTIFIED, Object, ObjectPlacementDef, ObjectSpawn,
    PLACEMENT_FLAG_IDENTIFIED, PLACEMENT_LAYERS, PlacementTable,
};
use super::save::{CHILD_SLOT_COUNT, CellHeadSaveRecord, EntitySaveData, SaveIndex};

/// Report from one deterministic entity store tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoorTransition {
    /// Door that reached a final state.
    pub door_id: DoorId,
    /// Door script ID.
    pub name: String,
    /// Final state reached on this tick.
    pub state: DoorState,
}

/// Result details from [`EntityStore::tick`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityTickReport {
    /// Tick counter after the update.
    pub tick: u64,
    /// Number of characters visited by the update hook.
    pub characters_visited: usize,
    /// Number of objects visited by the update hook.
    pub objects_visited: usize,
    /// Character visit order (reverse insertion / newest-first).
    pub character_update_order: Vec<CharacterId>,
    /// Object visit order (reverse insertion / newest-first).
    pub object_update_order: Vec<ObjectId>,
    /// Door transitions that completed on this tick.
    pub door_transitions: Vec<DoorTransition>,
}

/// Owned entity store for one game session.
///
/// Entity IDs are monotonic and are never reused during a session. Iteration
/// and snapshot order is ascending ID within each entity kind.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityStore {
    pub(super) characters: BTreeMap<CharacterId, Character>,
    pub(super) char_names: BTreeMap<String, CharacterId>,
    pub(super) definitions: BTreeMap<String, CharacterDefinition>,
    pub(super) pending_characters: BTreeMap<String, PendingCharacter>,
    pub(super) objects: BTreeMap<ObjectId, Object>,
    pub(super) doors: BTreeMap<DoorId, Door>,
    pub(super) door_names: BTreeMap<String, Vec<DoorId>>,
    pub(super) door_map_names: BTreeMap<(String, String), DoorId>,
    pub(super) placements: PlacementTable,
    pub(super) object_placements: Vec<ObjectPlacementDef>,
    pub(super) cell_heads: BTreeMap<CellKey, ObjectId>,
    pub(super) next_character_id: u32,
    pub(super) next_object_id: u32,
    pub(super) next_door_id: u32,
    pub(super) next_character_serial: u32,
    pub(super) tick: u64,
}

impl Default for EntityStore {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityStore {
    /// Initial character serial ID used for automatic assignment.
    pub const FIRST_CHARACTER_SERIAL: u32 = 10_000;

    /// Create an empty entity store.
    pub fn new() -> Self {
        Self {
            characters: BTreeMap::new(),
            char_names: BTreeMap::new(),
            definitions: BTreeMap::new(),
            pending_characters: BTreeMap::new(),
            objects: BTreeMap::new(),
            doors: BTreeMap::new(),
            door_names: BTreeMap::new(),
            door_map_names: BTreeMap::new(),
            placements: PlacementTable::new(),
            object_placements: Vec::new(),
            cell_heads: BTreeMap::new(),
            next_character_id: 1,
            next_object_id: 1,
            next_door_id: 1,
            next_character_serial: Self::FIRST_CHARACTER_SERIAL,
            tick: 0,
        }
    }

    /// Completed deterministic ticks.
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    // ------------------------------------------------------------------
    // Characters
    // ------------------------------------------------------------------

    /// Spawn an active character with a new stable ID.
    pub fn spawn_character(&mut self, spawn: CharacterSpawn) -> Result<CharacterId, EntityError> {
        let key = name_key(&spawn.script_id);
        if self.char_names.contains_key(&key) {
            return Err(EntityError::DuplicateCharacter(spawn.script_id));
        }
        let raw_id = self.next_character_id;
        let next_id = raw_id
            .checked_add(1)
            .ok_or(EntityError::IdSpaceExhausted("character"))?;
        let serial_id = spawn.serial_id.unwrap_or(self.next_character_serial);
        let character = Character::from_spawn(CharacterId(raw_id), serial_id, spawn)?;
        self.next_character_id = next_id;
        self.next_character_serial = self.next_character_serial.max(serial_id.saturating_add(1));
        let id = character.id;
        self.characters.insert(id, character);
        self.char_names.insert(key, id);
        Ok(id)
    }

    /// Spawn a character with a specific saved ID (for save/state restore).
    pub fn restore_character(
        &mut self,
        id: CharacterId,
        spawn: CharacterSpawn,
    ) -> Result<CharacterId, EntityError> {
        if id.0 == 0 {
            return Err(EntityError::InvalidRecordData {
                kind: "character",
                message: "character ID must be nonzero".to_owned(),
            });
        }
        let key = name_key(&spawn.script_id);
        if self.char_names.contains_key(&key) {
            return Err(EntityError::DuplicateCharacter(spawn.script_id));
        }
        if self.characters.contains_key(&id) {
            return Err(EntityError::InvalidRecordData {
                kind: "character",
                message: format!("character ID {} is already in use", id.0),
            });
        }
        let serial_id = spawn.serial_id.unwrap_or(self.next_character_serial);
        let character = Character::from_spawn(id, serial_id, spawn)?;
        self.next_character_id = self.next_character_id.max(id.0.saturating_add(1)).max(1);
        self.next_character_serial = self.next_character_serial.max(serial_id.saturating_add(1));
        self.characters.insert(id, character);
        self.char_names.insert(key, id);
        Ok(id)
    }

    /// Next character ID that will be assigned by [`EntityStore::spawn_character`].
    pub fn next_character_id(&self) -> u32 {
        self.next_character_id
    }

    /// Restore the monotonic next-character ID allocator.
    pub fn set_next_character_id(&mut self, next: u32) -> Result<(), EntityError> {
        if next == 0 || self.characters.keys().any(|id| id.0 >= next) {
            return Err(EntityError::InvalidRecordData {
                kind: "character",
                message: format!("next character ID {next} collides with an active character"),
            });
        }
        self.next_character_id = next;
        Ok(())
    }

    /// Spawn a character from a registered definition.
    pub fn spawn_character_from_definition(
        &mut self,
        name: &str,
        position: WorldPosition,
        facing: f32,
    ) -> Result<CharacterId, EntityError> {
        let definition = self
            .definitions
            .get(&name_key(name))
            .cloned()
            .ok_or_else(|| EntityError::UnknownCharacterDefinition(name.to_owned()))?;
        let mut spawn = CharacterSpawn::new(definition.script_id, definition.profile);
        spawn.model_index = definition.model_index;
        spawn.position = position;
        spawn.facing = facing;
        spawn.hp = definition.default_hp;
        spawn.max_hp = definition.default_max_hp;
        spawn.ep = definition.default_ep;
        spawn.flags = definition.default_flags;
        self.spawn_character(spawn)
    }

    /// Register or replace a character definition.
    ///
    /// The original `AddCharacter` inserts a definition node. Duplicate script
    /// IDs return [`EntityError::DuplicateCharacterDefinition`].
    pub fn define_character(&mut self, definition: CharacterDefinition) -> Result<(), EntityError> {
        if definition.script_id.is_empty() {
            return Err(EntityError::InvalidRecordData {
                kind: "character definition",
                message: "script_id is empty".to_owned(),
            });
        }
        let key = name_key(&definition.script_id);
        if self.definitions.contains_key(&key) {
            return Err(EntityError::DuplicateCharacterDefinition(
                definition.script_id,
            ));
        }
        self.definitions.insert(key, definition);
        Ok(())
    }

    /// Remove all character definitions (`ClearCharList`).
    pub fn clear_char_list(&mut self) -> usize {
        let count = self.definitions.len();
        self.definitions.clear();
        count
    }

    /// Character definition by script ID (case-insensitive).
    pub fn definition(&self, name: &str) -> Option<&CharacterDefinition> {
        self.definitions.get(&name_key(name))
    }

    /// Update a character definition and any live character profile mapping.
    ///
    /// `ChangeProfile` updates the definition list; active characters are
    /// updated in place as well so the script-visible profile follows the
    /// definition immediately. Returns true when either target existed.
    pub fn set_character_profile(&mut self, name: &str, profile: &str) -> bool {
        let key = name_key(name);
        let mut changed = false;
        if let Some(definition) = self.definitions.get_mut(&key) {
            definition.profile = profile.to_owned();
            changed = true;
        }
        if let Some(id) = self.char_names.get(&key).copied() {
            if let Some(character) = self.characters.get_mut(&id) {
                character.profile = profile.to_owned();
                changed = true;
            }
        }
        changed
    }

    /// Reset a character's script stats (`ResetStats`).
    ///
    /// The original clears `definition_node+0x14` before a later `PlaceC`.
    /// This model resets the definition defaults (full HP, zero EP, default
    /// flags, empty profile data) and, when the character is still live,
    /// restores full HP and clears the damaged word. Returns true when a
    /// definition or live character existed.
    pub fn reset_character_stats(&mut self, name: &str) -> bool {
        let key = name_key(name);
        let mut changed = false;
        if let Some(definition) = self.definitions.get_mut(&key) {
            definition.default_hp = definition.default_max_hp.max(1);
            definition.default_ep = 0;
            definition.default_flags = 0x101;
            definition.profile_data.clear();
            changed = true;
        }
        if let Some(id) = self.char_names.get(&key).copied() {
            if let Some(character) = self.characters.get_mut(&id) {
                character.set_hp(character.max_hp);
                character.unknown_a8 = 0;
                character.ep = 0;
                changed = true;
            }
        }
        changed
    }

    /// Set script good/bad alignment on a live character. Returns false when
    /// the character is not currently present.
    pub fn set_character_alignment(&mut self, name: &str, alignment: super::Alignment) -> bool {
        let key = name_key(name);
        let Some(id) = self.char_names.get(&key).copied() else {
            return false;
        };
        let Some(character) = self.characters.get_mut(&id) else {
            return false;
        };
        character.ai.alignment = Some(alignment);
        true
    }

    /// Write the `SetGoodBad` template field (`entry+0x18`) for a registered
    /// character definition: `1` for good, `0` for bad. Returns false when no
    /// definition with that name exists.
    pub fn set_character_good_bad(&mut self, name: &str, value: i32) -> bool {
        let key = name_key(name);
        let Some(definition) = self.definitions.get_mut(&key) else {
            return false;
        };
        definition.good_bad = value;
        true
    }

    /// Read the template good/bad field for a registered definition.
    pub fn character_good_bad(&self, name: &str) -> Option<i32> {
        self.definitions
            .get(&name_key(name))
            .map(|definition| definition.good_bad)
    }

    /// All character definitions in case-folded ID order.
    pub fn definitions(&self) -> impl Iterator<Item = &CharacterDefinition> {
        self.definitions.values()
    }

    /// Add a pending character template for `PlaceC`.
    pub fn add_pending_character(&mut self, pending: PendingCharacter) -> Result<(), EntityError> {
        if pending.script_id.is_empty() {
            return Err(EntityError::InvalidRecordData {
                kind: "pending character",
                message: "script_id is empty".to_owned(),
            });
        }
        let key = name_key(&pending.script_id);
        if self.pending_characters.contains_key(&key) {
            return Err(EntityError::DuplicatePendingCharacter(pending.script_id));
        }
        self.pending_characters.insert(key, pending);
        Ok(())
    }

    /// Pending character template by script ID (case-insensitive).
    pub fn pending_character(&self, name: &str) -> Option<&PendingCharacter> {
        self.pending_characters.get(&name_key(name))
    }

    /// Number of pending character templates.
    pub fn pending_character_count(&self) -> usize {
        self.pending_characters.len()
    }

    /// Remove and return a pending character template.
    pub fn remove_pending_character(&mut self, name: &str) -> Option<PendingCharacter> {
        self.pending_characters.remove(&name_key(name))
    }

    /// Character by stable ID.
    pub fn character(&self, id: CharacterId) -> Result<&Character, EntityError> {
        self.characters
            .get(&id)
            .ok_or(EntityError::CharacterNotFound(id))
    }

    /// Mutable character by stable ID.
    pub fn character_mut(&mut self, id: CharacterId) -> Result<&mut Character, EntityError> {
        self.characters
            .get_mut(&id)
            .ok_or(EntityError::CharacterNotFound(id))
    }

    /// Character by script ID (case-insensitive).
    pub fn character_by_name(&self, name: &str) -> Result<&Character, EntityError> {
        self.find_character_by_name(name)
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))
    }

    /// Mutable character by script ID (case-insensitive).
    pub fn character_by_name_mut(&mut self, name: &str) -> Result<&mut Character, EntityError> {
        let id = self
            .char_names
            .get(&name_key(name))
            .copied()
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        self.characters
            .get_mut(&id)
            .ok_or(EntityError::CharacterNotFound(id))
    }

    /// Character by script ID, or `None` when absent.
    pub fn find_character_by_name(&self, name: &str) -> Option<&Character> {
        let id = self.char_names.get(&name_key(name))?;
        self.characters.get(id)
    }

    /// Character by stable ID, or `None` when absent.
    pub fn find_character(&self, id: CharacterId) -> Option<&Character> {
        self.characters.get(&id)
    }

    /// All active characters in stable ID order.
    pub fn characters(&self) -> impl Iterator<Item = &Character> {
        self.characters.values()
    }

    /// Number of active characters.
    pub fn character_count(&self) -> usize {
        self.characters.len()
    }

    /// Remove an active character and clear references to it.
    pub fn despawn_character(&mut self, id: CharacterId) -> Result<Character, EntityError> {
        let character = self
            .characters
            .remove(&id)
            .ok_or(EntityError::CharacterNotFound(id))?;
        let key = name_key(&character.script_id);
        if self.char_names.get(&key) == Some(&id) {
            self.char_names.remove(&key);
        }
        for other in self.characters.values_mut() {
            other.clear_ai_target(id);
        }
        Ok(character)
    }

    /// Remove an active character by script ID.
    pub fn despawn_character_by_name(&mut self, name: &str) -> Result<Character, EntityError> {
        let id = self
            .char_names
            .get(&name_key(name))
            .copied()
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        self.despawn_character(id)
    }

    // ------------------------------------------------------------------
    // Objects and placements
    // ------------------------------------------------------------------

    /// Spawn a live object with a new stable ID and link it into its cell chain.
    pub fn spawn_object(&mut self, spawn: ObjectSpawn) -> Result<ObjectId, EntityError> {
        let raw_id = self.next_object_id;
        let next_id = raw_id
            .checked_add(1)
            .ok_or(EntityError::IdSpaceExhausted("object"))?;
        let mut object = Object::from_spawn(ObjectId(raw_id), spawn)?;
        let key = object.cell_key();
        let old_head = self.cell_heads.get(&key).copied();
        object.cell_next = old_head;
        let id = object.id;
        self.next_object_id = next_id;
        self.objects.insert(id, object);
        self.cell_heads.insert(key, id);
        Ok(id)
    }

    /// Attach `child` to the first free child slot of `parent`.
    pub fn attach_child(
        &mut self,
        parent: ObjectId,
        child: ObjectId,
    ) -> Result<usize, EntityError> {
        if parent == child {
            return Err(EntityError::InvalidRecordData {
                kind: "container",
                message: "an object cannot contain itself".to_owned(),
            });
        }
        if !self.objects.contains_key(&child) {
            return Err(EntityError::ObjectNotFound(child));
        }
        let slot = self
            .objects
            .get(&parent)
            .ok_or(EntityError::ObjectNotFound(parent))?
            .find_free_child_slot()
            .ok_or(EntityError::ContainerFull(parent))?;
        let container = self
            .objects
            .get_mut(&parent)
            .ok_or(EntityError::ObjectNotFound(parent))?;
        container.children[slot] = Some(child);
        container.child_slot_count = CHILD_SLOT_COUNT as u8;
        Ok(slot)
    }

    /// Add an object reference to the first free backpack slot of a character.
    pub fn add_to_backpack(
        &mut self,
        character_id: CharacterId,
        object_id: ObjectId,
    ) -> Result<usize, EntityError> {
        if !self.objects.contains_key(&object_id) {
            return Err(EntityError::ObjectNotFound(object_id));
        }
        let slot = self
            .characters
            .get(&character_id)
            .ok_or(EntityError::CharacterNotFound(character_id))?
            .find_free_backpack_slot()
            .ok_or_else(|| {
                let name = self
                    .characters
                    .get(&character_id)
                    .map(|character| character.script_id.clone())
                    .unwrap_or_default();
                EntityError::BackpackFull { character: name }
            })?;
        let character = self
            .characters
            .get_mut(&character_id)
            .ok_or(EntityError::CharacterNotFound(character_id))?;
        character.backpack[slot] = Some(object_id);
        Ok(slot)
    }

    /// Object by stable ID.
    pub fn object(&self, id: ObjectId) -> Result<&Object, EntityError> {
        self.objects.get(&id).ok_or(EntityError::ObjectNotFound(id))
    }

    /// Mutable object by stable ID.
    pub fn object_mut(&mut self, id: ObjectId) -> Result<&mut Object, EntityError> {
        self.objects
            .get_mut(&id)
            .ok_or(EntityError::ObjectNotFound(id))
    }

    /// All objects whose name matches case-insensitively, in ID order.
    pub fn objects_named(&self, name: &str) -> Vec<&Object> {
        self.objects
            .values()
            .filter(|object| object.name.eq_ignore_ascii_case(name))
            .collect()
    }

    /// All objects with a given placement key, in ID order.
    pub fn objects_with_placement(&self, key: PlacementKey) -> Vec<&Object> {
        self.objects
            .values()
            .filter(|object| object.placement == Some(key))
            .collect()
    }

    /// All active objects in stable ID order.
    pub fn objects(&self) -> impl Iterator<Item = &Object> {
        self.objects.values()
    }

    /// Number of active objects.
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Head object of a cell chain.
    pub fn cell_head(&self, map: &str, cell_x: u16, cell_y: u16) -> Option<ObjectId> {
        let key = CellKey {
            map: map.to_ascii_lowercase(),
            cell_x,
            cell_y,
        };
        self.cell_heads.get(&key).copied()
    }

    /// Object IDs in a cell chain from head to tail.
    pub fn cell_objects(&self, map: &str, cell_x: u16, cell_y: u16) -> Vec<ObjectId> {
        let mut result = Vec::new();
        let mut current = self.cell_head(map, cell_x, cell_y);
        let mut seen = BTreeSet::new();
        while let Some(id) = current {
            if !seen.insert(id) {
                break;
            }
            let Some(object) = self.objects.get(&id) else {
                break;
            };
            result.push(id);
            current = object.cell_next;
        }
        result
    }

    /// Placement table.
    pub fn placements(&self) -> &PlacementTable {
        &self.placements
    }

    /// Add a placement definition to a layer.
    pub fn register_placement(
        &mut self,
        layer: u8,
        def: super::object::PlacementDef,
    ) -> Result<PlacementKey, EntityError> {
        self.placements.register(layer, def)
    }

    /// Add an `NWOBJ`-style top-level object placement definition.
    ///
    /// When the definition has no placement key, the store looks up the key by
    /// `id`, or registers a layer-0 placement with the same name and type.
    pub fn add_object_placement(
        &mut self,
        mut def: ObjectPlacementDef,
    ) -> Result<usize, EntityError> {
        if let Some(key) = def.placement {
            if usize::from(key.layer) >= PLACEMENT_LAYERS {
                return Err(EntityError::InvalidPlacementLayer(key.layer));
            }
        } else {
            let key = self.placements.ensure_by_name(&def.id, &def.item_type)?;
            def.placement = Some(key);
        }
        let index = self.object_placements.len();
        self.object_placements.push(def);
        Ok(index)
    }

    /// Registered top-level object placements.
    pub fn object_placements(&self) -> &[ObjectPlacementDef] {
        &self.object_placements
    }

    /// Spawn all visible, not-yet-placed object placements for a map.
    ///
    /// Order follows placement registration order. Each spawned definition is
    /// marked `placed = true` after all of its objects spawn.
    pub fn spawn_visible_map_objects(
        &mut self,
        map: &str,
        ctx: &mut dyn EntityContext,
    ) -> Result<Vec<ObjectId>, EntityError> {
        let indices: Vec<usize> = self
            .object_placements
            .iter()
            .enumerate()
            .filter(|(_, def)| def.map.eq_ignore_ascii_case(map) && def.visible && !def.placed)
            .map(|(index, _)| index)
            .collect();
        let mut spawned = Vec::new();
        for index in indices {
            let def = self.object_placements[index].clone();
            let ids = self.spawn_from_object_placement(&def, map, ctx)?;
            self.object_placements[index].placed = true;
            spawned.extend(ids);
        }
        Ok(spawned)
    }

    /// Spawn every top-level object placement for a map, including placements
    /// whose `visible`/reveal flag is still false. Used by the session world
    /// interaction layer so NWOBJ containers and loose items are available
    /// without requiring an unavailable script `Reveal`.
    pub fn spawn_all_map_objects(
        &mut self,
        map: &str,
        ctx: &mut dyn EntityContext,
    ) -> Result<Vec<ObjectId>, EntityError> {
        let indices: Vec<usize> = self
            .object_placements
            .iter()
            .enumerate()
            .filter(|(_, def)| def.map.eq_ignore_ascii_case(map) && !def.placed)
            .map(|(index, _)| index)
            .collect();
        let mut spawned = Vec::new();
        for index in indices {
            let def = self.object_placements[index].clone();
            let ids = self.spawn_from_object_placement(&def, map, ctx)?;
            self.object_placements[index].placed = true;
            spawned.extend(ids);
        }
        Ok(spawned)
    }

    fn spawn_from_object_placement(
        &mut self,
        def: &ObjectPlacementDef,
        map: &str,
        ctx: &mut dyn EntityContext,
    ) -> Result<Vec<ObjectId>, EntityError> {
        let placement_key = match def.placement {
            Some(key) => {
                if usize::from(key.layer) >= PLACEMENT_LAYERS {
                    return Err(EntityError::InvalidPlacementLayer(key.layer));
                }
                key
            }
            None => self.placements.ensure_by_name(&def.id, &def.item_type)?,
        };
        let (value, orientation, placement_flags) = self
            .placements
            .get(placement_key)
            .map(|placement| (placement.value, placement.orientation, placement.flags))
            .unwrap_or((0, 0, 0));
        let scaled_value =
            ((value as f64) * (def.chance as f64) * 0.01).clamp(0.0, f64::from(u16::MAX)) as u16;
        let terrain = ctx.terrain_height(def.x, def.y).unwrap_or(0);
        let z_value = if def.z_offset == -1 {
            terrain
        } else {
            terrain.saturating_add(def.z_offset)
        };
        let z = clamp_z(z_value);
        let stack_count = u16::try_from(def.count).map_err(|_| EntityError::InvalidRecordData {
            kind: "object placement",
            message: format!("stack count {} is out of u16 range", def.count),
        })?;
        if def.contents.len() > CHILD_SLOT_COUNT {
            return Err(EntityError::InvalidRecordData {
                kind: "object placement",
                message: format!(
                    "{} contained items exceed the {CHILD_SLOT_COUNT} child slots",
                    def.contents.len()
                ),
            });
        }
        let mut flags = OBJECT_FLAG_ACTIVE;
        if placement_flags & PLACEMENT_FLAG_IDENTIFIED != 0 {
            flags |= OBJECT_FLAG_IDENTIFIED;
        }
        let mut spawn = ObjectSpawn::new(def.id.clone(), def.item_type.clone());
        spawn.map = map.to_owned();
        spawn.x = def.x;
        spawn.y = def.y;
        spawn.z = z;
        spawn.orientation = orientation;
        spawn.placement_value = scaled_value;
        spawn.placement = Some(placement_key);
        spawn.flags = flags;
        spawn.stack_count = stack_count;
        spawn.child_slot_count = if def.contents.is_empty() {
            0
        } else {
            CHILD_SLOT_COUNT as u8
        };
        let parent_id = self.spawn_object(spawn)?;
        let mut spawned = vec![parent_id];
        for content in &def.contents {
            let content_result = (|| -> Result<ObjectId, EntityError> {
                let content_count =
                    u16::try_from(content.count).map_err(|_| EntityError::InvalidRecordData {
                        kind: "contained item",
                        message: format!("stack count {} is out of u16 range", content.count),
                    })?;
                let chance = u16::try_from(content.chance).unwrap_or(u16::MAX);
                let child_key = self
                    .placements
                    .ensure_by_name(&content.id, &content.item_type)?;
                let mut child_spawn =
                    ObjectSpawn::new(content.id.clone(), content.item_type.clone());
                child_spawn.map = "new".to_owned();
                child_spawn.placement = Some(child_key);
                child_spawn.placement_value = chance;
                child_spawn.stack_count = content_count;
                child_spawn.flags = OBJECT_FLAG_ACTIVE;
                self.spawn_object(child_spawn)
            })();
            let child_id = match content_result {
                Ok(id) => id,
                Err(err) => {
                    let _ = self.despawn_object(parent_id);
                    return Err(err);
                }
            };
            if let Err(err) = self.attach_child(parent_id, child_id) {
                let _ = self.despawn_object(parent_id);
                return Err(err);
            }
            spawned.push(child_id);
        }
        Ok(spawned)
    }

    /// Remove an object. Child objects are removed recursively. All references
    /// from characters, containers, and cell chains are cleared.
    pub fn despawn_object(&mut self, id: ObjectId) -> Result<Object, EntityError> {
        let mut removed = Vec::new();
        self.despawn_object_internal(id, &mut removed)?;
        removed.pop().ok_or(EntityError::ObjectNotFound(id))
    }

    fn despawn_object_internal(
        &mut self,
        id: ObjectId,
        removed: &mut Vec<Object>,
    ) -> Result<(), EntityError> {
        let object = self
            .objects
            .remove(&id)
            .ok_or(EntityError::ObjectNotFound(id))?;
        self.unlink_object_cell(id, &object);
        let child_ids = object.child_ids();
        for character in self.characters.values_mut() {
            character.clear_object_refs(id);
        }
        for other in self.objects.values_mut() {
            other.clear_child_refs(id);
        }
        for child_id in child_ids {
            if self.objects.contains_key(&child_id) {
                self.despawn_object_internal(child_id, removed)?;
            }
        }
        removed.push(object);
        Ok(())
    }

    fn unlink_object_cell(&mut self, id: ObjectId, object: &Object) {
        let key = object.cell_key();
        let Some(&head) = self.cell_heads.get(&key) else {
            return;
        };
        if head == id {
            if let Some(next) = object.cell_next {
                self.cell_heads.insert(key, next);
            } else {
                self.cell_heads.remove(&key);
            }
            return;
        }
        let mut current = head;
        let mut seen = BTreeSet::new();
        loop {
            if !seen.insert(current) {
                break;
            }
            let Some(current_object) = self.objects.get(&current) else {
                break;
            };
            let next = current_object.cell_next;
            if next == Some(id) {
                if let Some(previous) = self.objects.get_mut(&current) {
                    previous.cell_next = object.cell_next;
                }
                break;
            }
            match next {
                Some(next_id) if next_id != id => current = next_id,
                _ => break,
            }
        }
    }

    // ------------------------------------------------------------------
    // Doors
    // ------------------------------------------------------------------

    /// Add a door with a new stable ID.
    pub fn add_door(&mut self, spawn: DoorSpawn) -> Result<DoorId, EntityError> {
        let combined = (name_key(&spawn.map), name_key(&spawn.name));
        if self.door_map_names.contains_key(&combined) {
            return Err(EntityError::DuplicateDoor {
                map: spawn.map,
                name: spawn.name,
            });
        }
        let raw_id = self.next_door_id;
        let next_id = raw_id
            .checked_add(1)
            .ok_or(EntityError::IdSpaceExhausted("door"))?;
        let door = Door::from_spawn(DoorId(raw_id), spawn)?;
        let id = door.id;
        self.next_door_id = next_id;
        let name_key_value = name_key(&door.name);
        let map_key_value = name_key(&door.map);
        self.door_names.entry(name_key_value).or_default().push(id);
        self.door_map_names
            .insert((map_key_value, name_key(&door.name)), id);
        self.doors.insert(id, door);
        Ok(id)
    }

    /// Door by stable ID.
    pub fn door(&self, id: DoorId) -> Result<&Door, EntityError> {
        self.doors.get(&id).ok_or(EntityError::DoorNotFound(id))
    }

    /// Mutable door by stable ID.
    pub fn door_mut(&mut self, id: DoorId) -> Result<&mut Door, EntityError> {
        self.doors.get_mut(&id).ok_or(EntityError::DoorNotFound(id))
    }

    /// Doors whose script ID matches case-insensitively, in ID order.
    pub fn doors_named(&self, name: &str) -> Vec<&Door> {
        self.door_names
            .get(&name_key(name))
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| self.doors.get(id))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    }

    /// Door by map and script ID (both case-insensitive).
    pub fn door_by_map_name(&self, map: &str, name: &str) -> Result<&Door, EntityError> {
        let key = (name_key(map), name_key(name));
        let id = self
            .door_map_names
            .get(&key)
            .copied()
            .ok_or_else(|| EntityError::DoorNameNotFound(name.to_owned()))?;
        self.door(id)
    }

    /// Mutable door by map and script ID (both case-insensitive).
    pub fn door_by_map_name_mut(
        &mut self,
        map: &str,
        name: &str,
    ) -> Result<&mut Door, EntityError> {
        let key = (name_key(map), name_key(name));
        let id = self
            .door_map_names
            .get(&key)
            .copied()
            .ok_or_else(|| EntityError::DoorNameNotFound(name.to_owned()))?;
        self.door_mut(id)
    }

    /// Unique door by script ID across all maps.
    pub fn door_by_name(&self, name: &str) -> Result<&Door, EntityError> {
        let ids = self
            .door_names
            .get(&name_key(name))
            .cloned()
            .unwrap_or_default();
        match ids.as_slice() {
            [] => Err(EntityError::DoorNameNotFound(name.to_owned())),
            [id] => self.door(*id),
            _ => Err(EntityError::AmbiguousDoorName(name.to_owned())),
        }
    }

    /// All doors in stable ID order.
    pub fn doors(&self) -> impl Iterator<Item = &Door> {
        self.doors.values()
    }

    /// Number of active doors.
    pub fn door_count(&self) -> usize {
        self.doors.len()
    }

    /// Find a door for a script command.
    ///
    /// Commands prefer the current map when names repeat across maps. If no
    /// map is supplied and multiple doors share the name, the store returns an
    /// ambiguity error.
    pub(crate) fn find_door_id_for_command(
        &self,
        name: &str,
        current_map: Option<&str>,
    ) -> Result<Option<DoorId>, EntityError> {
        let key = name_key(name);
        let Some(ids) = self.door_names.get(&key) else {
            return Ok(None);
        };
        if ids.is_empty() {
            return Ok(None);
        }
        if let Some(map) = current_map {
            let map_ids: Vec<DoorId> = ids
                .iter()
                .copied()
                .filter(|id| {
                    self.doors
                        .get(id)
                        .map(|door| door.map.eq_ignore_ascii_case(map))
                        .unwrap_or(false)
                })
                .collect();
            if map_ids.len() == 1 {
                return Ok(Some(map_ids[0]));
            }
            if map_ids.len() > 1 {
                return Err(EntityError::AmbiguousDoorName(name.to_owned()));
            }
        }
        if ids.len() == 1 {
            Ok(Some(ids[0]))
        } else {
            Err(EntityError::AmbiguousDoorName(name.to_owned()))
        }
    }

    /// Find a door for a predicate, scoped to the current map when provided.
    pub(crate) fn find_door_id_for_predicate(
        &self,
        name: &str,
        current_map: Option<&str>,
    ) -> Option<DoorId> {
        let ids = self.door_names.get(&name_key(name))?;
        if let Some(map) = current_map {
            let mut matching = ids.iter().copied().filter(|id| {
                self.doors
                    .get(id)
                    .map(|door| door.map.eq_ignore_ascii_case(map))
                    .unwrap_or(false)
            });
            let first = matching.next()?;
            return Some(first);
        }
        if ids.len() == 1 { Some(ids[0]) } else { None }
    }

    /// Remove a door and clear its name indexes.
    pub fn despawn_door(&mut self, id: DoorId) -> Result<Door, EntityError> {
        let door = self
            .doors
            .remove(&id)
            .ok_or(EntityError::DoorNotFound(id))?;
        let name_key_value = name_key(&door.name);
        if let Some(ids) = self.door_names.get_mut(&name_key_value) {
            ids.retain(|existing| *existing != id);
            if ids.is_empty() {
                self.door_names.remove(&name_key_value);
            }
        }
        self.door_map_names
            .remove(&(name_key(&door.map), name_key(&door.name)));
        Ok(door)
    }

    /// Remove any entity by reference.
    pub fn despawn(&mut self, entity: EntityRef) -> Result<(), EntityError> {
        match entity {
            EntityRef::Character(id) => self.despawn_character(id).map(|_| ()),
            EntityRef::Object(id) => self.despawn_object(id).map(|_| ()),
            EntityRef::Door(id) => self.despawn_door(id).map(|_| ()),
        }
    }

    // ------------------------------------------------------------------
    // Deterministic tick
    // ------------------------------------------------------------------

    /// Advance the entity store by one deterministic tick.
    ///
    /// Characters and objects are visited newest-first (reverse insertion /
    /// descending stable ID order), matching the original AI/moving-object
    /// list that prepends new nodes (`0x10038830`) and walks from the head.
    /// Snapshots and save records keep ascending ID order for stable output.
    /// Doors advance transitional state in ascending ID order.
    pub fn tick(&mut self) -> EntityTickReport {
        self.tick = self.tick.wrapping_add(1);
        let character_ids: Vec<CharacterId> = self.characters.keys().rev().copied().collect();
        for _id in &character_ids {
            // Characters are visited newest-first. Later phases add AI updates here.
        }
        let object_ids: Vec<ObjectId> = self.objects.keys().rev().copied().collect();
        for _id in &object_ids {
            // Objects are visited newest-first. Later phases add timers here.
        }
        let door_ids: Vec<DoorId> = self.doors.keys().copied().collect();
        let mut door_transitions = Vec::new();
        for id in door_ids {
            if let Some(door) = self.doors.get_mut(&id) {
                if let Some(state) = door.tick_transition() {
                    door_transitions.push(DoorTransition {
                        door_id: id,
                        name: door.name.clone(),
                        state,
                    });
                }
            }
        }
        EntityTickReport {
            tick: self.tick,
            characters_visited: character_ids.len(),
            objects_visited: object_ids.len(),
            character_update_order: character_ids,
            object_update_order: object_ids,
            door_transitions,
        }
    }

    /// Advance by `count` ticks and return the final tick counter.
    pub fn advance_ticks(&mut self, count: u64) -> u64 {
        for _ in 0..count {
            self.tick();
        }
        self.tick
    }

    // ------------------------------------------------------------------
    // Save support
    // ------------------------------------------------------------------

    /// Build the ID-to-index map for save conversion.
    pub fn save_index(&self) -> SaveIndex {
        let objects: Vec<ObjectId> = self.objects.keys().copied().collect();
        let characters: Vec<CharacterId> = self.characters.keys().copied().collect();
        SaveIndex::from_ids(&objects, &characters)
    }

    /// Build all save-facing entity records without writing a file.
    pub fn save_data(&self) -> EntitySaveData {
        let index = self.save_index();
        let characters = self
            .characters
            .values()
            .map(|character| character.save_record(&index))
            .collect();
        let objects = self
            .objects
            .values()
            .map(|object| object.save_record(&index))
            .collect();
        let doors = self.doors.values().map(Door::save_record).collect();
        let cell_heads = self
            .cell_heads
            .iter()
            .filter_map(|(key, head)| {
                index
                    .object_index(*head)
                    .map(|head_index| CellHeadSaveRecord {
                        map: key.map.clone(),
                        cell_x: key.cell_x,
                        cell_y: key.cell_y,
                        head: *head,
                        head_index,
                    })
            })
            .collect();
        EntitySaveData {
            characters,
            objects,
            doors,
            cell_heads,
        }
    }
}
