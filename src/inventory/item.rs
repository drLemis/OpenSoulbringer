//! Live item instances and the global item pool.
//!
//! The retail engine uses one 192-byte (`0xC0`) item record for world objects,
//! inventory items, shop stock, and container children. Slots are addressed by
//! pool index; save `I` records serialize these indices directly. A type byte
//! of `0xFF` at `+0x10` marks a free/deleted slot.

use crate::inventory::error::InventoryError;
use crate::inventory::inventory::Inventory;
use crate::inventory::obj::{DefRef, ItemDatabase, ItemDef};

/// Index of an item slot in the global item pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId(pub u32);

impl ItemId {
    /// Save sentinel for a null item reference.
    pub const NONE: Self = Self(u32::MAX);

    pub const fn index(self) -> u32 {
        self.0
    }

    /// Save index (`-1` for none in the original format).
    pub const fn save_index(self) -> i32 {
        self.0 as i32
    }

    pub fn from_save_index(index: i32) -> Option<Self> {
        if index < 0 {
            None
        } else {
            Some(Self(index as u32))
        }
    }
}

/// Instance flag byte at `+0x49`.
///
/// Verified bits: `0x01` set at creation, `0x02` identified (set by
/// `IdentifyObject` / stock creation), `0x08` examined (tested by
/// `ISEXAMINED-`). Unknown bits are preserved in the raw byte.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ItemInstanceFlags(pub u8);

impl ItemInstanceFlags {
    pub const CREATED: u8 = 0x01;
    pub const IDENTIFIED: u8 = 0x02;
    pub const EXAMINED: u8 = 0x08;

    pub const fn created() -> Self {
        Self(Self::CREATED)
    }

    pub const fn from_raw(raw: u8) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u8 {
        self.0
    }

    pub const fn is_created(self) -> bool {
        self.0 & Self::CREATED != 0
    }

    pub const fn is_identified(self) -> bool {
        self.0 & Self::IDENTIFIED != 0
    }

    pub const fn is_examined(self) -> bool {
        self.0 & Self::EXAMINED != 0
    }

    pub fn set_created(&mut self, value: bool) {
        set_bit(&mut self.0, Self::CREATED, value);
    }

    pub fn set_identified(&mut self, value: bool) {
        set_bit(&mut self.0, Self::IDENTIFIED, value);
    }

    pub fn set_examined(&mut self, value: bool) {
        set_bit(&mut self.0, Self::EXAMINED, value);
    }
}

fn set_bit(byte: &mut u8, bit: u8, value: bool) {
    if value {
        *byte |= bit;
    } else {
        *byte &= !bit;
    }
}

/// Durability damage multiplier constant documented as likely `0.01` at
/// `0x3694148`. The exact double was not read byte-for-byte in this pass.
pub const DURABILITY_DAMAGE_SCALE: f64 = 0.01;

/// Scale a definition's base durability by `condition_percent` (0..100+).
///
/// Matches `int(percent * 0.01 * def+0x44)` with truncation toward zero.
pub fn scale_durability(base: i32, condition_percent: u8) -> u16 {
    if base <= 0 {
        return 0;
    }
    let scaled = (condition_percent as f64) * 0.01 * (base as f64);
    if !scaled.is_finite() || scaled <= 0.0 {
        0
    } else if scaled >= u16::MAX as f64 {
        u16::MAX
    } else {
        scaled.trunc() as u16
    }
}

/// One live item record (`0xC0` bytes in the save).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemInstance {
    /// Definition bucket/type and index (`+0x10` type byte and `+0x12` index).
    pub def_ref: DefRef,
    /// Current type byte at `+0x10`; `0xFF` marks a deleted/free pool slot.
    pub type_byte: u8,
    /// Model-table index (`+0x08`), or `None` for save `-1`/0.
    pub model_index: Option<u32>,
    /// Current charges/uses at `+0x0C`.
    pub charges: u16,
    /// Current condition/durability at `+0x0E`.
    pub durability: u16,
    /// Raw world X at `+0x00` (low half of saved `u32 +0x00`).
    pub world_x: u16,
    /// Raw world Z candidate at `+0x02` (high half of saved `u32 +0x00`).
    pub world_z: u16,
    /// Raw world Y at `+0x04`.
    pub world_y: u16,
    /// Padding at `+0x06`.
    pub padding_06: u16,
    /// Cell-chain next item pointer at `+0x14` (saved pool index or `-1`).
    pub cell_next: Option<ItemId>,
    /// Instance/display name at `+0x18` (`char[32]`).
    pub name: String,
    /// Source tag at `+0x38` (`char[32]`); `"new"` or current map name.
    pub tag: String,
    /// Slot index in the owning container/backpack at `+0x48`.
    pub slot_index: u8,
    /// Flags byte at `+0x49`.
    pub flags: ItemInstanceFlags,
    /// Stack count at `+0x4A` (`u16`, despite the old save note saying `u8`).
    pub stack_count: u16,
    /// Container capacity at `+0xB0`; 0 for non-containers, 25 for containers.
    pub capacity: u8,
    /// Child item references at `+0x4C` (`pointer[capacity]`).
    pub children: Inventory,
    /// Opaque zero tail at `+0xB1..+0xBF` preserved for save parity.
    pub raw_tail: [u8; 15],
}

impl ItemInstance {
    /// Create a fresh live item from a definition, matching `0x53B5DC`
    /// (`objId`, instance name, condition percent 100 for awards).
    pub fn from_def(def: &ItemDef, name: impl Into<String>, condition_percent: u8) -> Self {
        Self::from_def_with_tag(def, name, "new", condition_percent)
    }

    /// Create a fresh item with an explicit tag (for world placement or tests).
    pub fn from_def_with_tag(
        def: &ItemDef,
        name: impl Into<String>,
        tag: impl Into<String>,
        condition_percent: u8,
    ) -> Self {
        let capacity = if def.is_container() { def.capacity } else { 0 };
        Self {
            def_ref: def.def_ref(),
            type_byte: def.bucket,
            model_index: def.model_index,
            charges: def.charges,
            durability: scale_durability(def.durability, condition_percent),
            world_x: 0,
            world_z: 0,
            world_y: 0,
            padding_06: 0,
            cell_next: None,
            name: name.into(),
            tag: tag.into(),
            slot_index: 0,
            flags: ItemInstanceFlags::created(),
            stack_count: 1,
            capacity,
            children: Inventory::new(capacity as usize),
            raw_tail: [0; 15],
        }
    }

    pub const fn is_active(&self) -> bool {
        self.type_byte != 0xFF
    }

    pub const fn is_deleted(&self) -> bool {
        self.type_byte == 0xFF
    }

    /// Mark the slot deleted (`+0x10 = 0xFF`).
    pub fn mark_deleted(&mut self) {
        self.type_byte = 0xFF;
    }

    /// Clear the cell-chain link (`+0x14`).
    pub fn clear_cell_link(&mut self) {
        self.cell_next = None;
    }

    /// Packed `u32` at `+0x00` (world X low half, Z high half).
    pub const fn raw_u32_00(&self) -> u32 {
        (self.world_x as u32) | ((self.world_z as u32) << 16)
    }

    pub fn set_raw_u32_00(&mut self, value: u32) {
        self.world_x = (value & 0xFFFF) as u16;
        self.world_z = (value >> 16) as u16;
    }

    /// `u16` at `+0x04` (world Y).
    pub const fn raw_u16_04(&self) -> u16 {
        self.world_y
    }

    pub const fn def_index(&self) -> u16 {
        self.def_ref.index
    }

    pub fn object_id<'a>(&self, db: &'a ItemDatabase) -> Result<&'a str, InventoryError> {
        Ok(&db.require(self.def_ref)?.id)
    }

    /// Raw identified bit (`+0x49 & 0x02`).
    pub const fn is_identified_flag(&self) -> bool {
        self.flags.is_identified()
    }

    /// Effective identified state per `0x66738E`: instance flag, a global
    /// auto-identify flag, or definition bit `0x100000`.
    pub const fn is_identified_effective(&self, def: &ItemDef, global_auto_identify: bool) -> bool {
        self.flags.is_identified() || global_auto_identify || def.auto_identified()
    }

    /// Definition examine-path auto flag (`0x102000` test at `0x66741C`).
    pub const fn examine_auto_flag(def: &ItemDef) -> bool {
        def.flags.has(0x0010_0000) || def.flags.has(0x0000_2000)
    }

    pub fn set_identified(&mut self, value: bool) {
        self.flags.set_identified(value);
    }

    pub const fn is_examined(&self) -> bool {
        self.flags.is_examined()
    }

    pub fn set_examined(&mut self, value: bool) {
        self.flags.set_examined(value);
    }

    /// Apply `DamageItemInBackpackWithID` scaling: multiply durability by
    /// `n * DURABILITY_DAMAGE_SCALE`, truncate, and store the result.
    pub fn damage_durability_percent(&mut self, n: i32) -> u16 {
        let factor = (n as f64) * DURABILITY_DAMAGE_SCALE;
        if !factor.is_finite() || factor <= 0.0 {
            self.durability = 0;
            return 0;
        }
        let scaled = (self.durability as f64) * factor;
        self.durability = if scaled >= u16::MAX as f64 {
            u16::MAX
        } else {
            scaled.trunc() as u16
        };
        self.durability
    }

    /// Consume one charge if present. This is the only item-use effect
    /// verified from the binary; consumable gameplay effects remain open.
    pub fn consume_charge(&mut self) -> bool {
        if self.charges > 0 {
            self.charges -= 1;
            true
        } else {
            false
        }
    }

    /// Build a save-facing, deterministic snapshot of this instance.
    ///
    /// Deleted/free slots (`+0x10 = 0xFF`) lose their bucket in the original
    /// save format, so a deleted record with an unresolved definition snapshots
    /// with an empty object ID instead of failing the whole pool snapshot.
    pub fn snapshot(
        &self,
        pool_index: Option<u32>,
        db: &ItemDatabase,
    ) -> Result<ItemSnapshot, InventoryError> {
        let object_id = match db.require(self.def_ref) {
            Ok(def) => def.id.clone(),
            Err(_) if self.is_deleted() => String::new(),
            Err(error) => return Err(error),
        };
        Ok(ItemSnapshot {
            pool_index,
            def_ref: self.def_ref,
            object_id,
            type_byte: self.type_byte,
            model_index: self.model_index,
            charges: self.charges,
            durability: self.durability,
            world_x: self.world_x,
            world_y: self.world_y,
            world_z: self.world_z,
            padding_06: self.padding_06,
            cell_next: self.cell_next,
            name: self.name.clone(),
            tag: self.tag.clone(),
            slot_index: self.slot_index,
            flags_raw: self.flags.raw(),
            identified: self.flags.is_identified(),
            examined: self.flags.is_examined(),
            stack_count: self.stack_count,
            capacity: self.capacity,
            children: self.children.slots().to_vec(),
            raw_tail: self.raw_tail,
        })
    }
}

/// Deterministic snapshot of one item instance. All raw save-facing values are
/// retained; no floating-point fields are present so snapshots compare exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSnapshot {
    pub pool_index: Option<u32>,
    pub def_ref: DefRef,
    pub object_id: String,
    pub type_byte: u8,
    pub model_index: Option<u32>,
    pub charges: u16,
    pub durability: u16,
    pub world_x: u16,
    pub world_y: u16,
    pub world_z: u16,
    pub padding_06: u16,
    pub cell_next: Option<ItemId>,
    pub name: String,
    pub tag: String,
    pub slot_index: u8,
    pub flags_raw: u8,
    pub identified: bool,
    pub examined: bool,
    pub stack_count: u16,
    pub capacity: u8,
    pub children: Vec<Option<ItemId>>,
    pub raw_tail: [u8; 15],
}

/// Global item pool. Slots are never removed from the vector; deleted slots
/// keep their index with `type_byte = 0xFF` and are reused first by allocation,
/// matching the original free-slot rule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemPool {
    slots: Vec<Option<ItemInstance>>,
}

impl ItemPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// High-water slot count (the save `ISTART` count).
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    pub fn active_count(&self) -> usize {
        self.slots
            .iter()
            .flatten()
            .filter(|instance| instance.is_active())
            .count()
    }

    /// All slots including deleted records, in pool index order.
    pub fn slots(&self) -> &[Option<ItemInstance>] {
        &self.slots
    }

    /// Return a slot even when it is marked deleted (for save inspection).
    pub fn get(&self, id: ItemId) -> Option<&ItemInstance> {
        self.slots.get(id.0 as usize)?.as_ref()
    }

    /// Return an active slot; deleted or unknown IDs yield typed errors.
    pub fn get_active(&self, id: ItemId) -> Result<&ItemInstance, InventoryError> {
        match self.get(id) {
            Some(instance) if instance.is_active() => Ok(instance),
            Some(_) => Err(InventoryError::DeletedItem { item: id }),
            None => Err(InventoryError::UnknownItem { item: id }),
        }
    }

    /// Mutable access to an active slot.
    pub fn get_mut(&mut self, id: ItemId) -> Result<&mut ItemInstance, InventoryError> {
        let slot = self
            .slots
            .get_mut(id.0 as usize)
            .ok_or(InventoryError::UnknownItem { item: id })?;
        match slot {
            Some(instance) if instance.is_active() => Ok(instance),
            Some(_) => Err(InventoryError::DeletedItem { item: id }),
            None => Err(InventoryError::UnknownItem { item: id }),
        }
    }

    /// Raw mutable access for save restoration, including deleted slots.
    pub fn get_slot_mut(&mut self, id: ItemId) -> Result<&mut ItemInstance, InventoryError> {
        self.slots
            .get_mut(id.0 as usize)
            .and_then(Option::as_mut)
            .ok_or(InventoryError::UnknownItem { item: id })
    }

    pub fn is_active(&self, id: ItemId) -> bool {
        self.get(id).is_some_and(ItemInstance::is_active)
    }

    pub fn save_index(&self, id: ItemId) -> i32 {
        id.save_index()
    }

    pub fn from_save_index(index: i32) -> Option<ItemId> {
        ItemId::from_save_index(index)
    }

    /// Allocate a raw instance into the first deleted slot or a new slot.
    pub fn insert_instance(&mut self, instance: ItemInstance) -> ItemId {
        if let Some((index, _)) = self
            .slots
            .iter()
            .enumerate()
            .find(|(_, slot)| matches!(slot, Some(existing) if existing.is_deleted()))
        {
            self.slots[index] = Some(instance);
            ItemId(index as u32)
        } else {
            let index = self.slots.len();
            self.slots.push(Some(instance));
            ItemId(index as u32)
        }
    }

    /// Create a fresh 1-count item from a definition reference.
    pub fn create_from_def(
        &mut self,
        db: &ItemDatabase,
        def_ref: DefRef,
        name: impl Into<String>,
        condition_percent: u8,
    ) -> Result<ItemId, InventoryError> {
        let def = db.require(def_ref)?;
        Ok(self.insert_instance(ItemInstance::from_def(def, name, condition_percent)))
    }

    /// Create a fresh 1-count item from a definition reference and explicit tag.
    pub fn create_from_def_with_tag(
        &mut self,
        db: &ItemDatabase,
        def_ref: DefRef,
        name: impl Into<String>,
        tag: impl Into<String>,
        condition_percent: u8,
    ) -> Result<ItemId, InventoryError> {
        let def = db.require(def_ref)?;
        Ok(self.insert_instance(ItemInstance::from_def_with_tag(
            def,
            name,
            tag,
            condition_percent,
        )))
    }

    /// Create a fresh 1-count item by case-insensitive object ID.
    pub fn create_by_id(
        &mut self,
        db: &ItemDatabase,
        object_id: &str,
        name: impl Into<String>,
        condition_percent: u8,
    ) -> Result<ItemId, InventoryError> {
        let def = db.resolve(object_id)?;
        Ok(self.insert_instance(ItemInstance::from_def(def, name, condition_percent)))
    }

    /// Create an item from a definition reference with an explicit stack count.
    pub fn create_from_def_with_count(
        &mut self,
        db: &ItemDatabase,
        def_ref: DefRef,
        name: impl Into<String>,
        condition_percent: u8,
        count: u16,
    ) -> Result<ItemId, InventoryError> {
        let id = self.create_from_def(db, def_ref, name, condition_percent)?;
        self.get_mut(id)?.stack_count = count;
        Ok(id)
    }

    /// Create an item by object ID with an explicit stack count.
    pub fn create_by_id_with_count(
        &mut self,
        db: &ItemDatabase,
        object_id: &str,
        name: impl Into<String>,
        condition_percent: u8,
        count: u16,
    ) -> Result<ItemId, InventoryError> {
        let def = db.resolve(object_id)?;
        Ok(self.insert_instance({
            let mut instance = ItemInstance::from_def(def, name, condition_percent);
            instance.stack_count = count;
            instance
        }))
    }

    /// Allocate a new independent instance copying metadata from `source`.
    /// Container contents are not copied; the clone starts empty.
    pub fn allocate_clone_like(
        &mut self,
        source: ItemId,
        stack_count: u16,
    ) -> Result<ItemId, InventoryError> {
        let src = self.get_active(source)?.clone();
        let capacity = src.capacity;
        let clone = ItemInstance {
            def_ref: src.def_ref,
            type_byte: src.type_byte,
            model_index: src.model_index,
            charges: src.charges,
            durability: src.durability,
            world_x: 0,
            world_z: 0,
            world_y: 0,
            padding_06: 0,
            cell_next: None,
            name: src.name,
            tag: src.tag,
            slot_index: 0,
            flags: src.flags,
            stack_count,
            capacity,
            children: Inventory::new(capacity as usize),
            raw_tail: [0; 15],
        };
        Ok(self.insert_instance(clone))
    }

    /// Duplicate an instance completely for save restoration/tests.
    pub fn duplicate_instance(&mut self, source: ItemId) -> Result<ItemId, InventoryError> {
        let src = self.get_active(source)?.clone();
        Ok(self.insert_instance(src))
    }

    /// Mark a slot deleted (`+0x10 = 0xFF`) and clear its cell-chain link.
    pub fn mark_deleted(&mut self, id: ItemId) -> Result<(), InventoryError> {
        let slot = self
            .slots
            .get_mut(id.0 as usize)
            .ok_or(InventoryError::UnknownItem { item: id })?
            .as_mut()
            .ok_or(InventoryError::UnknownItem { item: id })?;
        slot.mark_deleted();
        slot.clear_cell_link();
        Ok(())
    }

    /// Iterate active slots in pool index order.
    pub fn iter_active(&self) -> impl Iterator<Item = (ItemId, &ItemInstance)> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| match slot {
                Some(instance) if instance.is_active() => Some((ItemId(index as u32), instance)),
                _ => None,
            })
    }

    /// Restore a slot directly (save loader helper). Extends the vector with
    /// `None` gaps if needed.
    pub fn put_slot(&mut self, id: ItemId, instance: Option<ItemInstance>) {
        let index = id.0 as usize;
        if self.slots.len() <= index {
            self.slots.resize(index + 1, None);
        }
        self.slots[index] = instance;
    }

    /// Deterministic snapshot of the entire pool, preserving slots and deleted
    /// records.
    pub fn snapshot(&self, db: &ItemDatabase) -> Result<ItemPoolSnapshot, InventoryError> {
        let mut slots = Vec::with_capacity(self.slots.len());
        for (index, slot) in self.slots.iter().enumerate() {
            match slot {
                Some(instance) => slots.push(Some(instance.snapshot(Some(index as u32), db)?)),
                None => slots.push(None),
            }
        }
        Ok(ItemPoolSnapshot { slots })
    }
}

/// Deterministic snapshot of an item pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPoolSnapshot {
    pub slots: Vec<Option<ItemSnapshot>>,
}

/// `ISEXAMINED-<objectId>` helper: true when an active pool item matches the
/// definition, has flag bit `0x08`, and is tagged to the current map.
///
/// The binary compares a name field against the current map tag; both the
/// `+0x18` name and `+0x38` tag are accepted here because the note wording and
/// the object layout use the two names in opposite roles in different paths.
pub fn is_item_examined(
    pool: &ItemPool,
    db: &ItemDatabase,
    object_id: &str,
    current_map_tag: &str,
) -> Result<bool, InventoryError> {
    let def_ref = db.resolve_ref(object_id)?;
    Ok(pool.iter_active().any(|(_, instance)| {
        instance.def_ref == def_ref
            && instance.is_examined()
            && (instance.name.eq_ignore_ascii_case(current_map_tag)
                || instance.tag.eq_ignore_ascii_case(current_map_tag))
    }))
}

/// Mark all active pool instances of a definition examined/unexamined. Used by
/// the examine flag setter at `0x539AE0`.
pub fn mark_definition_examined(
    pool: &mut ItemPool,
    db: &ItemDatabase,
    object_id: &str,
    examined: bool,
) -> Result<usize, InventoryError> {
    let def_ref = db.resolve_ref(object_id)?;
    let ids: Vec<ItemId> = pool
        .iter_active()
        .filter(|(_, instance)| instance.def_ref == def_ref)
        .map(|(id, _)| id)
        .collect();
    let mut count = 0;
    for id in ids {
        if let Ok(instance) = pool.get_mut(id) {
            instance.set_examined(examined);
            count += 1;
        }
    }
    Ok(count)
}
