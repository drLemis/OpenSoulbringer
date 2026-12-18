//! Save/load integration between `GameSession` and `src/save`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::entity::{
    ActorModelState, CharacterSpawn, DoorComponent, DoorId, DoorSpawn,
    DoorState as EntityDoorState, ObjectId, ObjectPlacementDef, PlacementDef, WorldPosition,
};
use crate::inventory::{
    CharacterInventory, DefRef, Equipment, Inventory, ItemId, ItemInstance, ItemInstanceFlags,
    ItemPool, Shop,
};
use crate::save::{
    AiSave, CharacterRecord, DoorKeyEntry, DoorRecord, DoorState as SaveDoorState, ImidTable,
    ItemRecord, LIVE_STATE_FILE_NAME, LiveCharacterState, LiveState, MainSave, QUICKSAVE_SLOT,
    QuickSaveMetadata, SaveData, SaveError, SavePaths, ScriptFlag, ScriptSave, ShopRecord,
    WriteOptions, decode_door_keys_payload, encode_door_keys_payload, live_state_path,
    quicksave_paths, read_live_state_if_present, read_quicksave_bundle, read_save_files_from_paths,
    remove_live_state_if_present, validate_menu_slot_metadata, validate_slot_number,
    write_file_with_options, write_quicksave_with_options, write_save_files_to_dir,
};
use crate::world::{PlayerStart, WorldMap};

use super::GameSession;
use super::error::SessionError;
use super::host::world_named_position;

impl GameSession {
    /// Build a complete save bundle from live session state, preserving opaque
    /// and stale bytes from the last loaded/saved baseline where available.
    pub fn build_save_data(&self, slot: i32) -> Result<SaveData, SessionError> {
        let previous_main = self.baseline_save.as_ref().map(|save| &save.main);
        let mut main = previous_main.cloned().unwrap_or_else(MainSave::empty);

        if let Some(world) = self.world.as_ref() {
            main.header.area = world.entry().level.clone();
            main.header.world_map = world.entry().map_file.clone();
        }
        main.last_teleport = self.last_teleport.clone();
        main.release = self.release.clone();
        let previous_items = previous_main
            .map(|previous| previous.items.as_slice())
            .unwrap_or(&[]);
        main.items = self.build_item_records(previous_items);
        main.imid = self.build_imid(previous_main.map(|previous| &previous.imid));
        let previous_characters = previous_main
            .map(|previous| previous.characters.as_slice())
            .unwrap_or(&[]);
        main.characters = self.build_character_records(previous_characters)?;
        let previous_doors = previous_main
            .map(|previous| previous.doors.as_slice())
            .unwrap_or(&[]);
        main.doors = self.build_door_records(previous_doors);
        let previous_shops = previous_main
            .map(|previous| previous.shops.as_slice())
            .unwrap_or(&[]);
        main.shops = self.build_shop_records(previous_shops);

        let script = self.build_script_save()?;
        let ai = self
            .baseline_save
            .as_ref()
            .map(|save| save.ai.clone())
            .unwrap_or_else(AiSave::minimal);

        Ok(SaveData::new(slot, main, script, ai))
    }

    fn build_item_records(&self, previous: &[ItemRecord]) -> Vec<ItemRecord> {
        let mut records = Vec::with_capacity(self.items.len());
        for index in 0..self.items.len() {
            let id = ItemId(index as u32);
            let previous_record = previous.get(index);
            let instance = self.items.get(id);
            let mut record = match (previous_record, instance) {
                (Some(record), Some(_)) => record.clone(),
                (Some(record), None) => record.clone(),
                (None, Some(instance)) => ItemRecord::new(&instance.name, &instance.tag),
                (None, None) => ItemRecord::new("", ""),
            };
            if let Some(instance) = instance {
                record.x = instance.world_x;
                record.height = instance.world_z;
                record.y = instance.world_y;
                record.pad_06 = instance.padding_06;
                record.model_index = instance.model_index.map(|value| value as i32).unwrap_or(-1);
                record.charges = instance.charges;
                record.durability = instance.durability;
                record.layer = instance.type_byte;
                record.placement_index = instance.def_ref.index;
                record.next = instance
                    .cell_next
                    .map(|next| next.save_index())
                    .unwrap_or(-1);
                record.name = instance.name.clone();
                record.tag = instance.tag.clone();
                record.slot_index = instance.slot_index;
                record.flags = instance.flags.raw();
                record.stack_count = instance.stack_count;
                if instance.capacity > 0 {
                    let mut children = [-1i32; 25];
                    for (slot, value) in instance.children.slots().iter().enumerate().take(25) {
                        children[slot] = value.map(|child| child.save_index()).unwrap_or(-1);
                    }
                    record.children = children;
                }
                // Non-container records keep their baseline child array when it
                // exists because the original writer only converts populated
                // slots; a fresh record keeps `ItemRecord::new`'s -1 default.
                record.child_count = instance.capacity;
                record.tail = instance.raw_tail;
            } else if previous_record.is_none() {
                record.layer = 0xFF;
            }
            records.push(record);
        }
        records
    }

    fn build_imid(&self, previous: Option<&ImidTable>) -> ImidTable {
        let (width, height) = if let Some(world) = self.world.as_ref() {
            (world.width(), world.height())
        } else if let Some(previous) = previous {
            if previous.width > 0
                && previous.height > 0
                && previous.width as usize * previous.height as usize == previous.cells.len()
            {
                (previous.width, previous.height)
            } else {
                (128, 128)
            }
        } else {
            (128, 128)
        };
        if !self.world.is_some() {
            if let Some(previous) = previous {
                if previous.width == width && previous.height == height {
                    return previous.clone();
                }
            }
        }
        let Some(level) = self.active_level() else {
            if let Some(previous) = previous {
                if previous.width == width && previous.height == height {
                    return previous.clone();
                }
            }
            return ImidTable::new(width, height, vec![-1; width as usize * height as usize]);
        };
        let mut cells = vec![-1i32; width as usize * height as usize];
        for (id, instance) in self.items.iter_active() {
            if !instance.tag.eq_ignore_ascii_case(&level) {
                continue;
            }
            let cell_x = u32::from(instance.world_x >> 8);
            let cell_y = u32::from(instance.world_y >> 8);
            if cell_x >= width || cell_y >= height {
                continue;
            }
            let cell_index = cell_y as usize * width as usize + cell_x as usize;
            if let Some(cell) = cells.get_mut(cell_index) {
                *cell = id.save_index();
            }
        }
        ImidTable::new(width, height, cells)
    }

    fn build_character_records(
        &self,
        previous: &[CharacterRecord],
    ) -> Result<Vec<CharacterRecord>, SessionError> {
        let mut records = Vec::new();
        for (index, character) in self.entities.characters().enumerate() {
            let mut record = previous
                .get(index)
                .filter(|record| record.name.eq_ignore_ascii_case(&character.script_id))
                .cloned()
                .or_else(|| {
                    previous
                        .iter()
                        .find(|record| record.name.eq_ignore_ascii_case(&character.script_id))
                        .cloned()
                })
                .unwrap_or_else(|| CharacterRecord::new(&character.script_id));
            record.name = character.script_id.clone();
            record.stats = character.stats;
            record.hp = character.hp;
            record.max_hp = character.max_hp;
            record.secondary = character.secondary;
            record.ep = character.ep;
            record.flags = character.flags;
            record.field_3c = character.unknown_3c;
            record.profile_floats = character.profile_floats;
            record.field_a8 = character.unknown_a8;
            record.field_b0 = character.actor_handle.unwrap_or(record.field_b0);
            record.stale_b4 = character.raw_tail_b4;
            record.inventory_capacity = character.inventory_capacity;
            record.stale_165 = character.raw_unknown_165;
            record.sequence_id = character.serial_id;
            let profile_count = character.actor_model.profile_count as usize;
            record.actor_tail = (0..profile_count)
                .map(|slot| {
                    character
                        .actor_model
                        .template_ones
                        .get(slot)
                        .copied()
                        .unwrap_or(0)
                })
                .collect();
            record.actor_3c = character.actor_model.random_value;
            record.actor_40 = character.actor_model.word_40;

            if let Some(entry) = self.inventory.find(&character.script_id) {
                record.gold = entry.gold;
                let mut inventory_refs = [-1i32; 25];
                for (slot, value) in entry.backpack.slots().iter().enumerate().take(25) {
                    inventory_refs[slot] = value.map(|id| id.save_index()).unwrap_or(-1);
                }
                record.inventory_refs = inventory_refs;
                record.held_refs = [
                    entry.equipment.held.map(|id| id.save_index()).unwrap_or(-1),
                    entry
                        .equipment
                        .equipped_mirror
                        .map(|id| id.save_index())
                        .unwrap_or(-1),
                    entry
                        .equipment
                        .left_hand
                        .map(|id| id.save_index())
                        .unwrap_or(-1),
                ];
                let mut equipment_refs = [-1i32; 19];
                for (slot, value) in entry.equipment.slots.iter().enumerate().take(19) {
                    equipment_refs[slot] = value.map(|id| id.save_index()).unwrap_or(-1);
                }
                record.equipment_refs = equipment_refs;
            } else {
                record.gold = character.gold;
                record.inventory_refs = [-1; 25];
                record.held_refs = [-1; 3];
                record.equipment_refs = [-1; 19];
            }
            records.push(record);
        }
        Ok(records)
    }

    fn build_door_records(&self, previous: &[DoorRecord]) -> Vec<DoorRecord> {
        let mut records = Vec::new();
        for (index, door) in self.entities.doors().enumerate() {
            let mut record = previous
                .get(index)
                .filter(|record| {
                    record.name.eq_ignore_ascii_case(&door.name)
                        && record.map.eq_ignore_ascii_case(&door.map)
                })
                .cloned()
                .or_else(|| {
                    previous
                        .iter()
                        .find(|record| {
                            record.name.eq_ignore_ascii_case(&door.name)
                                && record.map.eq_ignore_ascii_case(&door.map)
                        })
                        .cloned()
                })
                .unwrap_or_else(|| DoorRecord::new(&door.name, &door.map));
            record.components = door.components.map(|component| crate::save::DoorComponent {
                id: component.object_index,
                pos_a: component.closed_position.map(|value| value as i32),
                pos_b: component.open_position.map(|value| value as i32),
                angle_a: component.angle_1,
                angle_b: component.angle_2,
            });
            record.component_slots = door.component_count;
            record.state = entity_to_save_door_state(door.state);
            record.door_flags = door.flags;
            record.name = door.name.clone();
            record.speed = door.speed;
            record.closed_ratio = door.closed_ratio;
            record.map = door.map.clone();
            records.push(record);
        }
        records
    }

    fn build_shop_records(&self, previous: &[ShopRecord]) -> Vec<ShopRecord> {
        let mut records = Vec::new();
        for (index, shop) in self.inventory.shops.iter().enumerate() {
            let mut record = previous
                .get(index)
                .filter(|record| record.name.eq_ignore_ascii_case(&shop.id))
                .cloned()
                .or_else(|| {
                    previous
                        .iter()
                        .find(|record| record.name.eq_ignore_ascii_case(&shop.id))
                        .cloned()
                })
                .unwrap_or_else(|| ShopRecord::new(&shop.id));
            record.name = shop.id.clone();
            record.field_20 = shop.field_20;
            record.field_22 = shop.field_22;
            record.scalar_24 = shop.buy_factor;
            record.scalar_28 = shop.sell_factor;
            if record.stock_refs.len() != crate::save::SHOP_STOCK_CAPACITY {
                record
                    .stock_refs
                    .resize(crate::save::SHOP_STOCK_CAPACITY, 0);
            }
            let stock_count = shop.stock_count().min(crate::save::SHOP_STOCK_CAPACITY);
            for index in 0..stock_count {
                record.stock_refs[index] = shop.stock()[index].save_index();
            }
            record.item_count = stock_count as u32;
            records.push(record);
        }
        records
    }

    fn build_script_save(&self) -> Result<ScriptSave, SessionError> {
        let mut script = self
            .baseline_save
            .as_ref()
            .map(|save| save.script.clone())
            .unwrap_or_else(ScriptSave::empty);
        if script.header.version == 0 {
            script.header.version = crate::save::SCRIPT_FORMAT_VERSION;
        }
        if let Some(level) = self.active_level() {
            if let Some(script_file) = self.find_script_by_stem(&level) {
                script
                    .header
                    .set_current_script(Some(script_file.file_name.as_str()));
            }
        }
        if self
            .baseline_save
            .as_ref()
            .is_some_and(|save| save.script.flags.is_empty() && self.vm.variables().is_empty())
        {
            // Keep originally empty flag lists empty.
        }
        script.flags = self.build_script_flags(&script.flags);
        if let Some(remembered) = self.remembered_ep {
            script.header.unknown = remembered;
        }
        if self.baseline_save.is_none() {
            script.script_files = self.loaded_script_files.iter().cloned().collect::<Vec<_>>();
            if script.script_files.is_empty() {
                script.script_files = self
                    .scripts
                    .iter()
                    .map(|script| script.file_name.clone())
                    .collect::<Vec<_>>();
            }
        }
        // Typed save sections: leave the baseline payload untouched when the
        // decoded baseline matches live state so untouched saves stay
        // byte-identical; otherwise serialize the typed state.
        let baseline_questlog = self.baseline_save.as_ref().and_then(|save| {
            super::script_state::decode_quest_log(&save.script.opaque.questlog).ok()
        });
        if baseline_questlog.as_ref() != Some(&self.quest_log) {
            script.opaque.questlog = super::script_state::encode_quest_log(&self.quest_log)
                .map_err(SessionError::InvalidState)?;
        }
        let baseline_macros = self.baseline_save.as_ref().and_then(|save| {
            super::script_state::decode_macros(&save.script.opaque.char_macros).ok()
        });
        if baseline_macros.as_ref() != Some(&self.script_meta.macros) {
            script.opaque.char_macros =
                super::script_state::encode_macros(&self.script_meta.macros)
                    .map_err(SessionError::InvalidState)?;
        }
        let baseline_hex_stones = self.baseline_save.as_ref().and_then(|save| {
            super::script_state::decode_hex_stones(&save.script.opaque.hex_stones).ok()
        });
        if baseline_hex_stones.as_ref() != Some(&self.script_meta.hex_stones) {
            script.opaque.hex_stones =
                super::script_state::encode_hex_stones(&self.script_meta.hex_stones)
                    .map_err(SessionError::InvalidState)?;
        }
        let baseline_hex_compass = self.baseline_save.as_ref().and_then(|save| {
            super::script_state::decode_hex_compass(&save.script.opaque.hex_comp_list).ok()
        });
        if baseline_hex_compass.as_ref() != Some(&self.script_meta.hex_compass) {
            script.opaque.hex_comp_list =
                super::script_state::encode_hex_compass(&self.script_meta.hex_compass)
                    .map_err(SessionError::InvalidState)?;
        }
        let baseline_charsets = self.baseline_save.as_ref().and_then(|save| {
            super::script_state::decode_charsets(&save.script.opaque.charset).ok()
        });
        if baseline_charsets.as_ref() != Some(&self.script_meta.charsets) {
            script.opaque.charset =
                super::script_state::encode_charsets(&self.script_meta.charsets)
                    .map_err(SessionError::InvalidState)?;
        }
        // Door keys use the real `DOORKEY` section. Leave the baseline payload
        // untouched when the live key pairs match so untouched original saves
        // stay byte-identical; encode deterministic `(door, key)` pairs
        // otherwise.
        let live_door_keys = self.canonical_door_keys();
        let baseline_door_keys = self
            .baseline_save
            .as_ref()
            .and_then(|save| decode_door_keys_payload(&save.script.opaque.door_keys).ok());
        let preserve_door_keys = baseline_door_keys
            .as_ref()
            .is_some_and(|previous| door_key_sets_equal(previous, &live_door_keys));
        if !preserve_door_keys && !(self.baseline_save.is_none() && live_door_keys.is_empty()) {
            script.opaque.door_keys =
                encode_door_keys_payload(&live_door_keys).map_err(SessionError::Save)?;
        }
        Ok(script)
    }

    /// Deduplicated `(door name, key)` pairs in deterministic door and key
    /// insertion order.
    fn canonical_door_keys(&self) -> Vec<DoorKeyEntry> {
        let mut seen = BTreeSet::new();
        let mut entries = Vec::new();
        for door in self.entities.doors() {
            for key in &door.keys {
                let identity = (door.name.to_ascii_lowercase(), key.to_ascii_lowercase());
                if seen.insert(identity) {
                    entries.push(DoorKeyEntry::new(&door.name, key));
                }
            }
        }
        entries
    }

    fn current_live_state(&self) -> LiveState {
        let characters = self
            .entities
            .characters()
            .map(|character| LiveCharacterState {
                name: character.script_id.clone(),
                profile: character.profile.clone(),
                x: character.position.x,
                y: character.position.y,
                z: character.position.z,
                facing: character.facing,
            })
            .collect();
        let mut state = LiveState::new(self.player_model.clone(), characters);
        state.world = crate::save::LiveWorldState {
            removed_objects: self.world_removed_objects.clone(),
        };
        state
    }

    fn reconstructed_baseline_live_state(&self, baseline: &SaveData) -> LiveState {
        let world = self.world.as_ref();
        let characters = baseline
            .main
            .characters
            .iter()
            .map(|record| {
                let (position, facing) = character_position_and_facing(world, &record.name);
                LiveCharacterState {
                    name: record.name.clone(),
                    profile: record.name.clone(),
                    x: position.x,
                    y: position.y,
                    z: position.z,
                    facing,
                }
            })
            .collect();
        LiveState::new(None, characters)
    }

    /// Decide whether this save needs `s_live.json` and serialize it before
    /// any slot file is replaced. Untouched original saves reconstruct exactly
    /// from start points and write no sidecar.
    fn prepare_live_sidecar(&self) -> Result<Option<(LiveState, Vec<u8>)>, SessionError> {
        let live = self.current_live_state();
        let write_sidecar = match self.baseline_save.as_ref() {
            None => true,
            Some(baseline) => {
                if self.baseline_live_state.is_some() {
                    true
                } else {
                    let reconstructed = self.reconstructed_baseline_live_state(baseline);
                    !live_state_equivalent(&live, &reconstructed)
                }
            }
        };
        if !write_sidecar {
            return Ok(None);
        }
        let bytes = live.to_json().map_err(SessionError::Save)?;
        Ok(Some((live, bytes)))
    }

    fn write_live_sidecar(
        &mut self,
        slot_dir: &Path,
        prepared: Option<(LiveState, Vec<u8>)>,
        options: &WriteOptions,
    ) -> Result<Option<LiveState>, SessionError> {
        match prepared {
            Some((state, bytes)) => {
                write_file_with_options(&live_state_path(slot_dir), &bytes, options)
                    .map_err(SessionError::Save)?;
                Ok(Some(state))
            }
            None => {
                remove_live_state_if_present(slot_dir).map_err(SessionError::Save)?;
                Ok(None)
            }
        }
    }

    fn apply_door_keys(&mut self, entries: &[DoorKeyEntry]) {
        for entry in entries {
            let ids: Vec<DoorId> = self
                .entities
                .doors()
                .filter(|door| door.name.eq_ignore_ascii_case(&entry.door))
                .map(|door| door.id)
                .collect();
            for id in ids {
                if let Ok(door) = self.entities.door_mut(id) {
                    door.keys.push(entry.key.clone());
                }
            }
        }
    }

    fn build_script_flags(&self, previous: &[ScriptFlag]) -> Vec<ScriptFlag> {
        let variables = self.vm.variables();
        let mut result = Vec::new();
        let mut seen = BTreeSet::new();
        for flag in previous {
            let key = flag.name.to_ascii_lowercase();
            if seen.contains(&key) {
                continue;
            }
            if let Some(value) = variables.get(&key) {
                result.push(ScriptFlag::new(&flag.name, *value as i16));
                seen.insert(key);
            }
        }
        let mut remaining: Vec<(&String, &i64)> = variables
            .iter()
            .filter(|(key, _)| !seen.contains(*key))
            .collect();
        remaining.sort_by(|left, right| left.0.cmp(right.0));
        for (key, value) in remaining {
            result.push(ScriptFlag::new(key, *value as i16));
        }
        result
    }

    /// Write the three save files to an arbitrary slot directory with the
    /// default hardened policy (atomic replace, rolling backups, validation
    /// before overwrite).
    pub fn save_to_path(&mut self, dir: impl AsRef<Path>) -> Result<(), SessionError> {
        self.save_to_path_with_options(dir, &WriteOptions::default())
    }

    /// Write the three save files to an arbitrary slot directory with explicit
    /// hardening options.
    pub fn save_to_path_with_options(
        &mut self,
        dir: impl AsRef<Path>,
        options: &WriteOptions,
    ) -> Result<(), SessionError> {
        let dir = dir.as_ref();
        let slot = self
            .loaded_slot
            .or(self.last_saved_slot)
            .unwrap_or_else(|| detect_slot_from_dir(dir).unwrap_or(-1));
        let save = self.build_save_data(slot)?;
        let prepared_live = self.prepare_live_sidecar()?;
        let paths = write_save_files_to_dir(dir, &save, options)?;
        let baseline_live = self.write_live_sidecar(&paths.slot_dir, prepared_live, options)?;
        self.baseline_save = Some(save);
        self.baseline_live_state = baseline_live;
        self.last_saved_slot = Some(slot);
        self.last_save_dir = Some(paths.slot_dir);
        Ok(())
    }

    /// Read and apply a save directory into this session.
    ///
    /// All three files are parsed and validated before any live session state
    /// is changed.
    pub fn load_from_path(&mut self, dir: impl AsRef<Path>) -> Result<(), SessionError> {
        let dir = dir.as_ref();
        let slot = detect_slot_from_dir(dir).unwrap_or(-1);
        self.load_from_dir_with_slot(dir, Some(slot))
    }

    pub(crate) fn load_from_dir_with_slot(
        &mut self,
        dir: &Path,
        slot: Option<i32>,
    ) -> Result<(), SessionError> {
        let save_slot = slot.unwrap_or(-1);
        let data_dir = dir.parent().unwrap_or(dir);
        let paths = SavePaths::in_dir(save_slot, data_dir, dir);
        let save = read_save_files_from_paths(&paths)?;
        let live = read_live_state_if_present(&paths.slot_dir).map_err(SessionError::Save)?;
        self.apply_save_data(save, live.as_ref())
    }

    fn apply_save_data(
        &mut self,
        save: SaveData,
        live: Option<&LiveState>,
    ) -> Result<(), SessionError> {
        let save_slot = save.slot;
        let previous_map = self.active_map.clone().unwrap_or_default();
        if let Some(live) = live {
            live.validate().map_err(SessionError::Save)?;
            for entry in &live.characters {
                if !save
                    .main
                    .characters
                    .iter()
                    .any(|record| record.name.eq_ignore_ascii_case(&entry.name))
                {
                    return Err(SessionError::Save(SaveError::Corrupt {
                        file: LIVE_STATE_FILE_NAME,
                        offset: 0,
                        message: format!("character {:?} is not present in s_main.sav", entry.name),
                    }));
                }
            }
        }
        let door_keys =
            decode_door_keys_payload(&save.script.opaque.door_keys).map_err(SessionError::Save)?;
        // Apply area/map first so positions and script lookups work.
        if !save.main.header.area.is_empty() {
            let world = WorldMap::load(
                &self.config.data_root,
                &self.maps,
                &save.main.header.area,
                Some(&self.nwobj),
            )
            .map_err(SessionError::Map)?;
            self.world = Some(world);
            self.active_map = Some(save.main.header.area.clone());
        }

        // Reset per-level live state but keep script definitions and data.
        self.reset_ai_combat_state()?;
        self.reset_entity_store_preserving_definitions()?;
        self.inventory.clear_characters();
        self.inventory.shops.clear();
        self.pending_job = None;
        self.pending_wait = None;
        self.pending_events.clear();
        self.event_log.clear();
        self.script_errors.clear();
        self.levels_setups_run.clear();
        self.timers = Default::default();
        self.tick = 0;
        self.rng = super::DeterministicRng::new(self.config.seed);
        self.last_random = 0;
        self.script_abort = false;
        self.script_paused = false;
        self.script_logon = true;
        self.player_model = None;
        self.skill_points = 0;
        self.item_use_log.clear();
        self.item_effects.clear();
        self.script_meta = Default::default();
        self.remembered_ep =
            (save.script.header.unknown != 0).then_some(save.script.header.unknown);
        self.script_hooks = Default::default();
        self.quest_log =
            super::script_state::decode_quest_log(&save.script.opaque.questlog).unwrap_or_default();
        if let Ok(macros) = super::script_state::decode_macros(&save.script.opaque.char_macros) {
            self.script_meta.macros = macros;
        }
        if let Ok(hex_stones) =
            super::script_state::decode_hex_stones(&save.script.opaque.hex_stones)
        {
            self.script_meta.hex_stones = hex_stones;
        }
        if let Ok(hex_compass) =
            super::script_state::decode_hex_compass(&save.script.opaque.hex_comp_list)
        {
            self.script_meta.hex_compass = hex_compass;
        }
        if let Ok(charsets) = super::script_state::decode_charsets(&save.script.opaque.charset) {
            self.script_meta.charsets = charsets;
        }
        self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
        self.script_meta.refresh_counts(&mut self.script_hooks);
        self.presentation.reset_for_map();
        self.presentation.player_model = live.and_then(|state| state.player_model.clone());
        self.player_model = live.and_then(|state| state.player_model.clone());
        self.world_target = None;
        self.open_container = None;
        self.riding_cart = None;
        self.tele_tracker_initialized = false;
        self.last_tele_rect = None;
        self.world_removed_objects = live
            .map(|state| state.world.removed_objects.clone())
            .unwrap_or_default();
        self.reset_dialogue_transient();

        // Items.
        let mut pool = ItemPool::new();
        for (index, record) in save.main.items.iter().enumerate() {
            pool.put_slot(
                ItemId(index as u32),
                Some(item_instance_from_record(record)),
            );
        }
        self.items = pool;

        // Characters and their inventory/equipment references.
        for record in &save.main.characters {
            let live_character = live.and_then(|state| state.character(&record.name));
            let spawn = character_spawn_from_record(record, self.world.as_ref(), live_character)?;
            let id = self.entities.spawn_character(spawn)?;
            let (character_name, character_profile) = self
                .entities
                .character(id)
                .map(|character| (character.script_id.clone(), character.profile.clone()))
                .unwrap_or_else(|_| (record.name.clone(), record.name.clone()));
            if self.entities.definition(&character_name).is_none() {
                let _ = self
                    .entities
                    .define_character(crate::entity::CharacterDefinition::new(
                        &character_name,
                        &character_profile,
                    ));
            }
            let _ = self
                .dialogue
                .profiles_mut()
                .register_character(&character_name, &character_profile);
            let inventory = inventory_from_record(record);
            self.inventory.insert(&character_name, inventory);
        }

        // Doors.
        for record in &save.main.doors {
            let spawn = door_spawn_from_record(record)?;
            self.entities.add_door(spawn)?;
        }
        self.apply_door_keys(&door_keys);

        // Shops.
        for record in &save.main.shops {
            let count = (record.item_count as usize).min(record.stock_refs.len());
            let mut shop = Shop::with_fields(
                record.name.clone(),
                record.field_20,
                record.field_22,
                record.scalar_24,
                record.scalar_28,
            );
            shop.restore_stock(record.stock_refs[..count].iter().copied());
            self.inventory.shops.push(shop);
        }

        // Flags replace the VM variable table.
        self.vm.clear_variables();
        for flag in &save.script.flags {
            self.vm.set_variable(&flag.name, i64::from(flag.value));
        }
        self.current_script = save.script.header.current_script.clone();
        self.loaded_script_files = save.script.script_files.iter().cloned().collect();
        self.last_teleport = save.main.last_teleport.clone();
        self.release = save.main.release.clone();
        self.loaded_slot = Some(save_slot);
        self.last_saved_slot = Some(save_slot);
        self.baseline_save = Some(save);
        self.baseline_live_state = live.cloned();

        if let Some(level) = self.active_level() {
            if self.find_script_by_stem(&level).is_some() {
                self.levels_setups_run.insert(level.to_ascii_lowercase());
            }
        }
        self.init_cart_positions_for_map();
        // World placements for the active map (entity-side script objects).
        self.spawn_visible_objects_for_active_map()?;
        self.sync_inventory_gold_to_entities();
        self.sync_ai_from_entities();
        if let Some(body) = self
            .baseline_save
            .as_ref()
            .map(|save| save.ai.body().to_vec())
        {
            self.ai.set_save_passthrough(body);
        }
        let to_map = self.active_level().unwrap_or_default();
        let entry = self.last_teleport.name.clone();
        let position = self
            .entities
            .find_character_by_name("P")
            .map(|player| player.position)
            .unwrap_or_default();
        self.record_map_arrival(previous_map, to_map, entry, position, false);
        Ok(())
    }

    /// Save to a `SavePaths` slot under the configured data root with default
    /// hardened writes.
    pub fn save_slot(&mut self, slot: i32) -> Result<SavePaths, SessionError> {
        self.save_slot_with_options(slot, &WriteOptions::default())
    }

    /// Save to a `SavePaths` slot with explicit hardening options.
    pub fn save_slot_with_options(
        &mut self,
        slot: i32,
        options: &WriteOptions,
    ) -> Result<SavePaths, SessionError> {
        validate_slot_number(slot)?;
        let save = self.build_save_data(slot)?;
        let prepared_live = self.prepare_live_sidecar()?;
        let paths =
            crate::save::write_save_files_with_options(&self.config.data_root, &save, options)?;
        let baseline_live = self.write_live_sidecar(&paths.slot_dir, prepared_live, options)?;
        self.baseline_save = Some(save);
        self.baseline_live_state = baseline_live;
        self.last_saved_slot = Some(slot);
        self.last_save_dir = Some(paths.slot_dir.clone());
        Ok(paths)
    }

    /// Save to a menu slot and update `data/save.dat` metadata.
    pub fn save_slot_with_metadata(
        &mut self,
        slot: i32,
        name: &str,
        level: i16,
        timestamp: u32,
    ) -> Result<SavePaths, SessionError> {
        self.save_slot_with_metadata_with_options(
            slot,
            name,
            level,
            timestamp,
            &WriteOptions::default(),
        )
    }

    /// Save to a menu slot, update `data/save.dat` metadata, and apply explicit
    /// hardening options.
    pub fn save_slot_with_metadata_with_options(
        &mut self,
        slot: i32,
        name: &str,
        level: i16,
        timestamp: u32,
        options: &WriteOptions,
    ) -> Result<SavePaths, SessionError> {
        validate_slot_number(slot)?;
        let save = self.build_save_data(slot)?;
        let prepared_live = self.prepare_live_sidecar()?;
        let paths = crate::save::write_save_with_slot_metadata_with_options(
            &self.config.data_root,
            &save,
            name,
            level,
            timestamp,
            options,
        )?;
        let baseline_live = self.write_live_sidecar(&paths.slot_dir, prepared_live, options)?;
        self.baseline_save = Some(save);
        self.baseline_live_state = baseline_live;
        self.last_saved_slot = Some(slot);
        self.last_save_dir = Some(paths.slot_dir.clone());
        if (0..crate::save::SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
            let dat_path = crate::save::save_dat_path(&self.config.data_root);
            if let Ok(table) = crate::save::SaveDat::read_or_default(&dat_path) {
                self.save_dat = table;
            }
        }
        Ok(paths)
    }

    /// Load from a numbered slot under the configured data root.
    ///
    /// Validates the slot number, menu `save.dat` metadata, and all three save
    /// components before changing live session state. Any error leaves the
    /// current session unchanged.
    pub fn load_slot(&mut self, slot: i32) -> Result<(), SessionError> {
        validate_slot_number(slot)?;
        validate_menu_slot_metadata(&self.config.data_root, slot)?;
        let paths = SavePaths::new(&self.config.data_root, slot);
        let save = read_save_files_from_paths(&paths)?;
        let live = read_live_state_if_present(&paths.slot_dir).map_err(SessionError::Save)?;
        self.apply_save_data(save, live.as_ref())?;
        self.loaded_slot = Some(slot);
        self.last_saved_slot = Some(slot);
        self.last_save_dir = Some(paths.slot_dir);
        Ok(())
    }

    /// Save to the dedicated QoL quicksave slot (`save/save-quick`) with a
    /// sidecar metadata file. Does not touch `save.dat` or original slots.
    pub fn save_quick(&mut self) -> Result<SavePaths, SessionError> {
        self.save_quick_with_options(&WriteOptions::default())
    }

    /// Save to the dedicated quicksave slot with explicit hardening options.
    pub fn save_quick_with_options(
        &mut self,
        options: &WriteOptions,
    ) -> Result<SavePaths, SessionError> {
        let save = self.build_save_data(QUICKSAVE_SLOT)?;
        let prepared_live = self.prepare_live_sidecar()?;
        let (area, map) = match self.world.as_ref() {
            Some(world) => (world.entry().level.clone(), world.entry().map_file.clone()),
            None => (self.active_map.clone().unwrap_or_default(), String::new()),
        };
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let metadata = QuickSaveMetadata::new(
            timestamp,
            area,
            map,
            self.tick,
            self.config.seed,
            env!("CARGO_PKG_VERSION"),
        );
        let paths =
            write_quicksave_with_options(&self.config.data_root, &save, &metadata, options)?;
        let baseline_live = self.write_live_sidecar(&paths.slot_dir, prepared_live, options)?;
        self.baseline_save = Some(save);
        self.baseline_live_state = baseline_live;
        self.last_saved_slot = Some(QUICKSAVE_SLOT);
        self.last_save_dir = Some(paths.slot_dir.clone());
        Ok(paths)
    }

    /// Load from the dedicated QoL quicksave slot.
    ///
    /// The bundle is validated before any live session state changes. Present
    /// sidecar metadata is validated too; a missing sidecar is tolerated so a
    /// copied native bundle still loads.
    pub fn load_quick(&mut self) -> Result<(), SessionError> {
        let bundle = read_quicksave_bundle(&self.config.data_root)?;
        let paths = quicksave_paths(&self.config.data_root);
        let live = read_live_state_if_present(&paths.slot_dir).map_err(SessionError::Save)?;
        self.apply_save_data(bundle.save, live.as_ref())?;
        self.loaded_slot = Some(QUICKSAVE_SLOT);
        self.last_saved_slot = Some(QUICKSAVE_SLOT);
        self.last_save_dir = Some(paths.slot_dir.clone());
        Ok(())
    }

    /// Resolve paths for a save slot under the configured data root.
    pub fn slot_paths(&self, slot: i32) -> SavePaths {
        SavePaths::new(&self.config.data_root, slot)
    }

    /// Resolve paths for the dedicated quicksave slot.
    pub fn quicksave_paths(&self) -> SavePaths {
        quicksave_paths(&self.config.data_root)
    }

    /// Persisted slot metadata table (`data/save.dat`).
    pub fn save_dat(&self) -> &crate::save::SaveDat {
        &self.save_dat
    }
}

fn door_key_sets_equal(left: &[DoorKeyEntry], right: &[DoorKeyEntry]) -> bool {
    fn normalized(entries: &[DoorKeyEntry]) -> Vec<(String, String)> {
        let mut pairs: Vec<(String, String)> = entries
            .iter()
            .map(|entry| {
                (
                    entry.door.to_ascii_lowercase(),
                    entry.key.to_ascii_lowercase(),
                )
            })
            .collect();
        pairs.sort();
        pairs.dedup();
        pairs
    }
    normalized(left) == normalized(right)
}

fn live_state_equivalent(left: &LiveState, right: &LiveState) -> bool {
    if left.player_model != right.player_model || left.characters.len() != right.characters.len() {
        return false;
    }
    let world_key = |state: &LiveState| {
        let mut entries: Vec<(String, String, String, u16, u16, String)> = state
            .world
            .removed_objects
            .iter()
            .map(|entry| {
                (
                    entry.map.to_ascii_lowercase(),
                    entry.name.to_ascii_lowercase(),
                    entry.item_type.to_ascii_lowercase(),
                    entry.x,
                    entry.y,
                    entry.parent.to_ascii_lowercase(),
                )
            })
            .collect();
        entries.sort();
        entries.dedup();
        entries
    };
    if world_key(left) != world_key(right) {
        return false;
    }
    let mut left_chars: Vec<&LiveCharacterState> = left.characters.iter().collect();
    let mut right_chars: Vec<&LiveCharacterState> = right.characters.iter().collect();
    let key = |entry: &LiveCharacterState| entry.name.to_ascii_lowercase();
    left_chars.sort_by_key(|entry| key(entry));
    right_chars.sort_by_key(|entry| key(entry));
    left_chars.iter().zip(right_chars.iter()).all(|(a, b)| {
        a.name.eq_ignore_ascii_case(&b.name)
            && a.profile == b.profile
            && a.x == b.x
            && a.y == b.y
            && a.z == b.z
            && a.facing.to_bits() == b.facing.to_bits()
    })
}

fn detect_slot_from_dir(dir: &Path) -> Option<i32> {
    let name = dir.file_name()?.to_str()?.to_ascii_lowercase();
    if name == crate::save::QUICKSAVE_DIR_NAME {
        return Some(crate::save::QUICKSAVE_SLOT);
    }
    let rest = name.strip_prefix("save")?;
    rest.parse::<i32>().ok()
}

fn item_instance_from_record(record: &ItemRecord) -> ItemInstance {
    let bucket = if record.layer == 0xFF {
        0
    } else {
        record.layer
    };
    let capacity = record.child_count.min(25);
    let children = if capacity > 0 {
        Inventory::from_slots(
            record
                .children
                .iter()
                .take(usize::from(record.child_count.min(25)))
                .map(|value| ItemId::from_save_index(*value))
                .collect(),
        )
    } else {
        Inventory::new(0)
    };
    ItemInstance {
        def_ref: DefRef::new(bucket, record.placement_index),
        type_byte: record.layer,
        model_index: if record.model_index >= 0 {
            Some(record.model_index as u32)
        } else {
            None
        },
        charges: record.charges,
        durability: record.durability,
        world_x: record.x,
        world_z: record.height,
        world_y: record.y,
        padding_06: record.pad_06,
        cell_next: ItemId::from_save_index(record.next),
        name: record.name.clone(),
        tag: record.tag.clone(),
        slot_index: record.slot_index,
        flags: ItemInstanceFlags::from_raw(record.flags),
        stack_count: record.stack_count,
        capacity: record.child_count,
        children,
        raw_tail: record.tail,
    }
}

fn character_position_and_facing(world: Option<&WorldMap>, name: &str) -> (WorldPosition, f32) {
    let Some(world) = world else {
        return (WorldPosition::default(), 0.0);
    };
    if name.eq_ignore_ascii_case("P") {
        if let Some(start) = world.player_start() {
            return position_from_start(world, start);
        }
    }
    let candidates = [
        format!("p{}_START", name),
        format!("p{}", name),
        name.to_owned(),
    ];
    for candidate in &candidates {
        if let Some(point) = world_named_position(world, candidate) {
            let (x, y) = point.center();
            let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
            return (WorldPosition::new(x, y, z), point.angle);
        }
    }
    (WorldPosition::default(), 0.0)
}

fn position_from_start(world: &WorldMap, start: &PlayerStart) -> (WorldPosition, f32) {
    let x = start
        .x
        .saturating_add(i32::from(start.size_a) / 2)
        .clamp(0, i32::from(u16::MAX)) as u16;
    let y = start
        .y
        .saturating_add(i32::from(start.size_b) / 2)
        .clamp(0, i32::from(u16::MAX)) as u16;
    let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
    (WorldPosition::new(x, y, z), start.angle)
}

fn character_spawn_from_record(
    record: &CharacterRecord,
    world: Option<&WorldMap>,
    live: Option<&LiveCharacterState>,
) -> Result<CharacterSpawn, SessionError> {
    let (fallback_position, fallback_facing) = character_position_and_facing(world, &record.name);
    let (position, facing, profile) = match live {
        Some(state) => (
            WorldPosition::new(state.x, state.y, state.z),
            state.facing,
            state.profile.clone(),
        ),
        None => (fallback_position, fallback_facing, record.name.clone()),
    };
    let mut spawn = CharacterSpawn::new(record.name.clone(), profile);
    spawn.position = position;
    spawn.facing = facing;
    spawn.hp = record.hp;
    spawn.max_hp = record.max_hp;
    spawn.secondary = record.secondary;
    spawn.ep = record.ep;
    spawn.gold = record.gold;
    spawn.flags = record.flags;
    spawn.stats = record.stats;
    spawn.unknown_3c = record.field_3c;
    spawn.profile_floats = record.profile_floats;
    spawn.unknown_a8 = record.field_a8;
    spawn.raw_tail_b4 = record.stale_b4;
    spawn.inventory_capacity = record.inventory_capacity;
    spawn.raw_unknown_165 = record.stale_165;
    spawn.serial_id = Some(record.sequence_id);
    spawn.visible = true;
    spawn.mcap = false;
    spawn.actor_handle = if record.field_b0 != 0 {
        Some(record.field_b0)
    } else {
        None
    };
    let mut actor_model = ActorModelState::default();
    actor_model.profile_count = record.actor_tail.len() as u32;
    actor_model.template_zeros = vec![0; record.actor_tail.len()];
    actor_model.template_ones = record.actor_tail.clone();
    actor_model.random_value = record.actor_3c;
    actor_model.word_40 = record.actor_40;
    spawn.actor_model = actor_model;
    spawn.raw_record = None;
    Ok(spawn)
}

fn inventory_from_record(record: &CharacterRecord) -> CharacterInventory {
    let backpack = Inventory::from_slots(
        record
            .inventory_refs
            .iter()
            .map(|value| ItemId::from_save_index(*value))
            .collect(),
    );
    let mut slots = [None; 19];
    for (slot, value) in record.equipment_refs.iter().enumerate().take(19) {
        slots[slot] = ItemId::from_save_index(*value);
    }
    let equipment = Equipment {
        held: ItemId::from_save_index(record.held_refs[0]),
        equipped_mirror: ItemId::from_save_index(record.held_refs[1]),
        left_hand: ItemId::from_save_index(record.held_refs[2]),
        slots,
    };
    CharacterInventory {
        gold: record.gold,
        backpack,
        equipment,
    }
}

fn entity_to_save_door_state(state: EntityDoorState) -> SaveDoorState {
    match state {
        EntityDoorState::Open => SaveDoorState::Open,
        EntityDoorState::Closed => SaveDoorState::Closed,
        EntityDoorState::Locked => SaveDoorState::Locked,
        EntityDoorState::Closing => SaveDoorState::Closing,
        EntityDoorState::Opening => SaveDoorState::Opening,
        EntityDoorState::Locking => SaveDoorState::Locking,
    }
}

fn save_to_entity_door_state(state: SaveDoorState) -> EntityDoorState {
    match state {
        SaveDoorState::Open => EntityDoorState::Open,
        SaveDoorState::Closed => EntityDoorState::Closed,
        SaveDoorState::Locked => EntityDoorState::Locked,
        SaveDoorState::Closing => EntityDoorState::Closing,
        SaveDoorState::Opening => EntityDoorState::Opening,
        SaveDoorState::Locking => EntityDoorState::Locking,
    }
}

fn door_spawn_from_record(record: &DoorRecord) -> Result<DoorSpawn, SessionError> {
    let mut spawn = DoorSpawn::new(record.name.clone(), record.map.clone());
    spawn.components = record
        .components
        .iter()
        .map(|component| DoorComponent {
            object_index: component.id,
            closed_position: component.pos_a.map(|value| value as u32),
            open_position: component.pos_b.map(|value| value as u32),
            angle_1: component.angle_a,
            angle_2: component.angle_b,
        })
        .collect();
    spawn.component_count = Some(record.component_slots);
    spawn.state = save_to_entity_door_state(record.state);
    spawn.flags = record.door_flags;
    spawn.speed = record.speed;
    spawn.closed_ratio = Some(record.closed_ratio);
    spawn.keys = Vec::new();
    spawn.raw_record = None;
    Ok(spawn)
}

impl GameSession {
    /// Build entity object placements from NWOBJ.DAT and register them in the
    /// entity store. Deterministic registration order matches the file order.
    pub(crate) fn register_nwobj_placements(&mut self) -> Result<(), SessionError> {
        let objects = self.nwobj.objects.clone();
        for object in &objects {
            let mut def = ObjectPlacementDef::from_nwobj(object)?;
            if def.placement.is_none() {
                let key = if let Some(key) = self.entities.placements().key_for_name(&def.id) {
                    key
                } else {
                    self.entities.register_placement(
                        0,
                        PlacementDef {
                            name: def.id.clone(),
                            item_type: def.item_type.clone(),
                            value: 100,
                            orientation: 0,
                            flags: 0,
                        },
                    )?
                };
                def.placement = Some(key);
            }
            self.entities.add_object_placement(def)?;
        }
        Ok(())
    }

    /// Replace the entity store with a fresh one that keeps character
    /// definitions and re-registers NWOBJ placements.
    pub(crate) fn reset_entity_store_preserving_definitions(&mut self) -> Result<(), SessionError> {
        let definitions: Vec<_> = self.entities.definitions().cloned().collect();
        let mut store = crate::entity::EntityStore::new();
        for definition in definitions {
            let _ = store.define_character(definition);
        }
        self.entities = store;
        self.register_nwobj_placements()?;
        Ok(())
    }

    /// Spawn visible NWOBJ objects for the active map into the entity store.
    pub(crate) fn spawn_visible_objects_for_active_map(
        &mut self,
    ) -> Result<Vec<ObjectId>, SessionError> {
        let Some(level) = self.active_level() else {
            return Ok(Vec::new());
        };
        let (result, events) = {
            let world = self.world.as_ref();
            let mut ctx = super::host::SessionEntityContext::new(world, None);
            let result = self.entities.spawn_all_map_objects(&level, &mut ctx);
            (result, ctx.events)
        };
        self.pending_events.extend(events);
        let spawned = result?;
        self.apply_world_removals_for_active_map();
        Ok(spawned)
    }
}
