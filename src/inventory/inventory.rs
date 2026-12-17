//! Slot container operations: backpack and item containers.
//!
//! The character backpack is an embedded container (`+0xB4`) with 25 slots
//! (`+0x100`, capacity byte `+0x164`). Container items store the same slot
//! array in their child pointers (`+0x4C`, capacity `+0xB0`). Operations here
//! follow the verified rules:
//!
//! - Slot arrays are scanned in ascending index order.
//! - Stack merging happens only when the definition max stack is greater than
//!   one. Merging copies the identified bit (`0x02`) into the existing stack.
//! - Insertion uses the first free slot and writes the slot index to item
//!   `+0x48`.
//! - New items that do not fit top-level slots fall back to nested containers.
//! - Removing an item clears its slot index.
//! - Deletion marks the item type byte `0xFF` and clears its cell-chain link.

use crate::inventory::error::InventoryError;
use crate::inventory::gold;
use crate::inventory::item::{ItemId, ItemPool, ItemSnapshot};
use crate::inventory::obj::{DefRef, ItemDatabase};

/// Default backpack capacity (`+0x164` and container definition capacity).
pub const BACKPACK_SLOTS: usize = 25;

/// Character inventory state: gold, embedded 25-slot backpack, and hand/equipment pointers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventory {
    slots: Vec<Option<ItemId>>,
}

impl Inventory {
    /// Create an empty container with a configurable slot count.
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: vec![None; capacity],
        }
    }

    /// Create the standard 25-slot backpack container.
    pub fn backpack() -> Self {
        Self::new(BACKPACK_SLOTS)
    }

    /// Restore a container directly from saved slot references. Used by the
    /// save loader so slot order and capacity survive byte-for-byte.
    pub fn from_slots(slots: Vec<Option<ItemId>>) -> Self {
        Self { slots }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(Option::is_none)
    }

    pub fn is_full(&self) -> bool {
        self.free_slot_indices().is_empty()
    }

    pub fn slots(&self) -> &[Option<ItemId>] {
        &self.slots
    }

    pub fn slot(&self, index: usize) -> Result<Option<ItemId>, InventoryError> {
        self.slots
            .get(index)
            .copied()
            .ok_or(InventoryError::BadSlot {
                slot: index,
                capacity: self.slots.len(),
            })
    }

    pub fn free_slot_indices(&self) -> Vec<usize> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| slot.is_none().then_some(index))
            .collect()
    }

    pub fn first_free_slot(&self) -> Option<usize> {
        self.slots.iter().position(Option::is_none)
    }

    pub fn contains(&self, item_id: ItemId) -> bool {
        self.slots.iter().flatten().any(|&id| id == item_id)
    }

    pub fn slot_of(&self, item_id: ItemId) -> Option<usize> {
        self.slots.iter().position(|slot| *slot == Some(item_id))
    }

    /// Add an item to the container, merging stacks up to the definition max
    /// stack and splitting overflow into additional stacks when needed.
    ///
    /// If there is not enough room in this container for the required new
    /// stacks, one remainder stack may be placed in a nested container item
    /// (the recursive search in `0x5425C8`). Otherwise the operation returns
    /// `InventoryFull` without mutating this container or the pool.
    pub fn add_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        item_id: ItemId,
    ) -> Result<AddOutcome, InventoryError> {
        let incoming = pool.get_active(item_id)?.clone();
        let def = db.require(incoming.def_ref)?;
        if incoming.stack_count == 0 {
            pool.mark_deleted(item_id)?;
            return Ok(AddOutcome {
                placed: Vec::new(),
                merged: Vec::new(),
                incoming_deleted: true,
            });
        }

        let max_stack = def.max_stack as u32;
        let cap = if def.max_stack > 1 { max_stack } else { 1 };
        let mut remaining = incoming.stack_count as u32;

        // Plan merges into existing stacks without mutating anything.
        let mut merge_plan: Vec<(ItemId, u16)> = Vec::new();
        if def.max_stack > 1 {
            for slot in &self.slots {
                if remaining == 0 {
                    break;
                }
                let Some(existing_id) = *slot else {
                    continue;
                };
                if existing_id == item_id {
                    continue;
                }
                let Ok(existing) = pool.get_active(existing_id) else {
                    continue;
                };
                if existing.def_ref != incoming.def_ref
                    || existing.stack_count >= def.max_stack as u16
                {
                    continue;
                }
                let room = max_stack - existing.stack_count as u32;
                let take = room.min(remaining);
                merge_plan.push((existing_id, take as u16));
                remaining -= take;
            }
        }

        // Split the remaining amount into max-stack chunks.
        let mut chunks: Vec<u16> = Vec::new();
        if remaining > 0 {
            let mut left = remaining;
            while left > 0 {
                let chunk = left.min(cap.max(1));
                chunks.push(chunk as u16);
                left -= chunk;
            }
        }

        let free_slots = self.free_slot_indices();
        let top_level_fits = free_slots.len() >= chunks.len();
        let mut nested_target: Option<usize> = None;
        if !top_level_fits {
            if chunks.len() == 1 {
                nested_target = self.find_container_with_space(pool);
            }
            if nested_target.is_none() {
                return Err(InventoryError::InventoryFull {
                    capacity: self.capacity(),
                });
            }
        }

        // Apply planned merges.
        let mut merged = Vec::with_capacity(merge_plan.len());
        for (existing_id, amount) in merge_plan {
            let existing = pool.get_mut(existing_id)?;
            existing.stack_count = existing.stack_count.saturating_add(amount);
            if incoming.flags.is_identified() {
                existing.set_identified(true);
            }
            merged.push((existing_id, amount));
        }

        if chunks.is_empty() {
            pool.mark_deleted(item_id)?;
            return Ok(AddOutcome {
                placed: Vec::new(),
                merged,
                incoming_deleted: true,
            });
        }

        if let Some(container_slot) = nested_target {
            let container_id = self.slots[container_slot].ok_or(InventoryError::BadSlot {
                slot: container_slot,
                capacity: self.capacity(),
            })?;
            {
                let instance = pool.get_mut(item_id)?;
                instance.stack_count = chunks[0];
            }
            let mut children = take_children(pool, container_id)?;
            let nested_outcome = children.add_item(pool, db, item_id);
            put_children(pool, container_id, children)?;
            let mut outcome = nested_outcome?;
            let mut merged_all = merged;
            merged_all.append(&mut outcome.merged);
            outcome.merged = merged_all;
            return Ok(outcome);
        }

        // Place chunks into the lowest free slots.
        let mut placed = Vec::with_capacity(chunks.len());
        let mut free_iter = free_slots.into_iter();
        for (chunk_index, chunk) in chunks.into_iter().enumerate() {
            let id = if chunk_index == 0 {
                let instance = pool.get_mut(item_id)?;
                instance.stack_count = chunk;
                item_id
            } else {
                pool.allocate_clone_like(item_id, chunk)?
            };
            let slot = free_iter.next().ok_or(InventoryError::InventoryFull {
                capacity: self.capacity(),
            })?;
            {
                let instance = pool.get_mut(id)?;
                instance.stack_count = chunk;
                instance.slot_index = slot as u8;
                instance.cell_next = None;
            }
            self.slots[slot] = Some(id);
            placed.push((id, slot));
        }

        Ok(AddOutcome {
            placed,
            merged,
            incoming_deleted: false,
        })
    }

    /// Remove and return the item at `slot`; validates the slot index.
    pub fn remove_at(
        &mut self,
        pool: &mut ItemPool,
        slot: usize,
    ) -> Result<Option<ItemId>, InventoryError> {
        if slot >= self.slots.len() {
            return Err(InventoryError::BadSlot {
                slot,
                capacity: self.slots.len(),
            });
        }
        let item = self.slots[slot].take();
        if let Some(id) = item {
            if let Ok(instance) = pool.get_mut(id) {
                instance.slot_index = 0;
            }
        }
        Ok(item)
    }

    /// Remove an item from this container's top-level slots.
    pub fn remove_item(
        &mut self,
        pool: &mut ItemPool,
        item_id: ItemId,
    ) -> Result<ItemId, InventoryError> {
        let slot = self
            .slot_of(item_id)
            .ok_or(InventoryError::ItemNotInInventory { item: item_id })?;
        self.remove_at(pool, slot)?
            .ok_or(InventoryError::EmptySlot { slot })
    }

    /// Remove an item from this container or any nested child container.
    pub fn remove_item_recursive(
        &mut self,
        pool: &mut ItemPool,
        item_id: ItemId,
    ) -> Result<ItemId, InventoryError> {
        if let Some(slot) = self.slot_of(item_id) {
            return self
                .remove_at(pool, slot)?
                .ok_or(InventoryError::EmptySlot { slot });
        }
        for slot in 0..self.slots.len() {
            let Some(container_id) = self.slots[slot] else {
                continue;
            };
            let Ok(instance) = pool.get_active(container_id) else {
                continue;
            };
            if instance.capacity == 0 && instance.children.capacity() == 0 {
                continue;
            }
            let mut children = take_children(pool, container_id)?;
            let result = children.remove_item_recursive(pool, item_id);
            put_children(pool, container_id, children)?;
            if let Ok(id) = result {
                return Ok(id);
            }
        }
        Err(InventoryError::ItemNotInInventory { item: item_id })
    }

    /// Find the first top-level item matching a case-insensitive object ID.
    pub fn find_by_id(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<Option<ItemId>, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        Ok(self.find_by_def_ref(pool, def_ref))
    }

    /// Find the first matching item in this container or nested containers.
    pub fn find_by_id_recursive(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<Option<ItemId>, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        Ok(find_by_def_ref_recursive(pool, self.slots(), def_ref))
    }

    /// Find the first top-level item with the given definition reference.
    pub fn find_by_def_ref(&self, pool: &ItemPool, def_ref: DefRef) -> Option<ItemId> {
        for slot in &self.slots {
            let Some(id) = *slot else {
                continue;
            };
            if let Ok(instance) = pool.get_active(id) {
                if instance.def_ref == def_ref {
                    return Some(id);
                }
            }
        }
        None
    }

    /// Find the first item with a definition ID and matching instance name
    /// (used by `AwardObjToContainerInBackpack` for named containers).
    pub fn find_container(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        container_id: &str,
        container_name: &str,
    ) -> Result<Option<ItemId>, InventoryError> {
        find_container_in_slots(pool, db, self.slots(), container_id, container_name)
    }

    /// Sum the stack counts of matching top-level items.
    pub fn count_item(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<u32, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        Ok(count_def_in_slots(pool, self.slots(), def_ref, false))
    }

    /// Sum the stack counts of matching items, including nested containers.
    pub fn count_item_recursive(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<u32, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        Ok(count_def_in_slots(pool, self.slots(), def_ref, true))
    }

    /// Delete all items matching an object ID, recursively through child
    /// containers. When `count` is `Some(n)`, remove up to `n` units from
    /// matching stacks and delete stacks that reach zero.
    pub fn delete_with_id(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        count: Option<u32>,
    ) -> Result<DeleteOutcome, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        if count == Some(0) {
            return Ok(DeleteOutcome {
                removed_items: 0,
                units: 0,
                remaining: 0,
            });
        }
        let mut limit = count;
        let mut outcome = DeleteOutcome::default();
        delete_matching_in_slots(&mut self.slots, pool, def_ref, &mut limit, &mut outcome)?;
        outcome.remaining = limit.unwrap_or(0);
        Ok(outcome)
    }

    /// Split `count` units from a top-level stack into a new pool item stored in
    /// the lowest free slot of this container.
    pub fn split_stack(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        item_id: ItemId,
        count: u16,
    ) -> Result<ItemId, InventoryError> {
        let instance = pool.get_active(item_id)?;
        let stack_count = instance.stack_count;
        if count == 0 || count >= stack_count {
            return Err(InventoryError::InvalidSplit {
                requested: count,
                stack_count,
            });
        }
        self.slot_of(item_id)
            .ok_or(InventoryError::ItemNotInInventory { item: item_id })?;
        let slot = self
            .first_free_slot()
            .ok_or(InventoryError::InventoryFull {
                capacity: self.capacity(),
            })?;
        let _def = db.require(instance.def_ref)?;
        let new_id = pool.allocate_clone_like(item_id, count)?;
        {
            let original = pool.get_mut(item_id)?;
            original.stack_count = stack_count - count;
        }
        {
            let new_instance = pool.get_mut(new_id)?;
            new_instance.slot_index = slot as u8;
        }
        self.slots[slot] = Some(new_id);
        Ok(new_id)
    }

    /// Total weight of top-level items (`definition weight * stack count`).
    pub fn total_weight(&self, pool: &ItemPool, db: &ItemDatabase) -> Result<i64, InventoryError> {
        let mut total = 0i64;
        for slot in &self.slots {
            let Some(id) = *slot else {
                continue;
            };
            if let Ok(instance) = pool.get_active(id) {
                let def = db.require(instance.def_ref)?;
                total += (def.weight as i64) * (instance.stack_count as i64);
            }
        }
        Ok(total)
    }

    /// Check a candidate weight limit. Original container-weight enforcement
    /// was not traced; callers can apply this explicit limit when desired.
    pub fn fits_weight(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        limit: i64,
    ) -> Result<bool, InventoryError> {
        Ok(self.total_weight(pool, db)? <= limit)
    }

    /// Set the identified flag (`0x02`) on all matching items recursively.
    pub fn identify_with_id(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<usize, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let mut count = 0usize;
        identify_in_slots(pool, self.slots(), def_ref, &mut count)?;
        Ok(count)
    }

    /// Set the examined flag (`0x08`) on all matching top-level items.
    pub fn mark_examined_by_id(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        examined: bool,
    ) -> Result<usize, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let mut count = 0usize;
        for slot in &self.slots {
            let Some(id) = *slot else {
                continue;
            };
            let matches = pool
                .get_active(id)
                .map(|instance| instance.def_ref == def_ref)
                .unwrap_or(false);
            if matches {
                pool.get_mut(id)?.set_examined(examined);
                count += 1;
            }
        }
        Ok(count)
    }

    /// Deterministic snapshot of this container's slots.
    pub fn snapshot(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
    ) -> Result<InventorySnapshot, InventoryError> {
        let mut slots = Vec::with_capacity(self.slots.len());
        for slot in &self.slots {
            match slot {
                Some(id) => {
                    let instance = pool.get_active(*id)?;
                    slots.push(Some(instance.snapshot(Some(id.0), db)?));
                }
                None => slots.push(None),
            }
        }
        Ok(InventorySnapshot {
            capacity: self.capacity(),
            slots,
        })
    }

    fn find_container_with_space(&self, pool: &ItemPool) -> Option<usize> {
        for (index, slot) in self.slots.iter().enumerate() {
            let Some(container_id) = *slot else {
                continue;
            };
            let Ok(instance) = pool.get_active(container_id) else {
                continue;
            };
            if instance.capacity > 0
                && instance.children.capacity() > 0
                && inventory_has_free_slot(&instance.children, pool, 0)
            {
                return Some(index);
            }
        }
        None
    }
}

/// Result of adding an item instance to a container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddOutcome {
    /// Newly placed stacks as `(item_id, slot_index)` in placement order.
    pub placed: Vec<(ItemId, usize)>,
    /// Existing stacks that received units as `(item_id, added_units)`.
    pub merged: Vec<(ItemId, u16)>,
    /// True when the incoming instance itself was merged completely and marked
    /// deleted (`+0x10 = 0xFF`).
    pub incoming_deleted: bool,
}

/// Result of a backpack/container deletion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeleteOutcome {
    pub removed_items: usize,
    pub units: u32,
    pub remaining: u32,
}

/// Deterministic snapshot of a container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventorySnapshot {
    pub capacity: usize,
    pub slots: Vec<Option<ItemSnapshot>>,
}

/// Result of awarding an item to a character (matching `0x542898`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwardOutcome {
    /// Incoming item ID after the operation (may now be deleted if merged/gold).
    pub item: ItemId,
    /// Gold added from a gold item or a gold child converted for the player.
    pub gold_gained: u32,
    /// Container insertion result when the item entered the backpack.
    pub added: Option<AddOutcome>,
}

/// Character-held inventory state: gold `+0xA4`, backpack `+0xB4`, and hand /
/// equipment references (`+0x174`, `+0x178`, `+0x17C`, `+0x180..+0x1C8`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterInventory {
    pub gold: u32,
    pub backpack: Inventory,
    pub equipment: crate::inventory::equipment::Equipment,
}

impl CharacterInventory {
    pub fn new() -> Self {
        Self {
            gold: 0,
            backpack: Inventory::backpack(),
            equipment: crate::inventory::equipment::Equipment::new(),
        }
    }

    pub fn gold_add(&mut self, amount: u32) -> u32 {
        gold::gold_add(&mut self.gold, amount)
    }

    pub fn gold_sub(&mut self, amount: u32) -> u32 {
        gold::gold_sub(&mut self.gold, amount)
    }

    pub fn can_afford(&self, cost: u32) -> bool {
        gold::can_afford(self.gold, cost)
    }

    /// Award an instance to this character using the `0x542898` rules:
    ///
    /// - An item matching the `gold` definition is converted to character gold
    ///   and marked deleted.
    /// - For the player, direct gold children inside a container are also
    ///   converted to gold, marked deleted, and removed from the child slots.
    /// - All remaining items are added to the character backpack.
    pub fn award_to_backpack(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        item_id: ItemId,
        is_player: bool,
    ) -> Result<AwardOutcome, InventoryError> {
        let def_ref = pool.get_active(item_id)?.def_ref;
        if db.is_gold_ref(def_ref) {
            let amount = pool.get_active(item_id)?.stack_count as u32;
            self.gold = self.gold.wrapping_add(amount);
            pool.mark_deleted(item_id)?;
            return Ok(AwardOutcome {
                item: item_id,
                gold_gained: amount,
                added: None,
            });
        }

        let mut gold_gained = 0u32;
        if is_player {
            let capacity = pool.get_active(item_id)?.capacity;
            if capacity > 0 {
                let mut children = take_children(pool, item_id)?;
                let child_slots = children.slots().to_vec();
                for (slot_index, child_id) in child_slots.into_iter().enumerate() {
                    let Some(child_id) = child_id else {
                        continue;
                    };
                    let Ok(child) = pool.get_active(child_id) else {
                        continue;
                    };
                    if db.is_gold_ref(child.def_ref) {
                        let amount = child.stack_count as u32;
                        gold_gained += amount;
                        pool.mark_deleted(child_id)?;
                        children.slots_mut()[slot_index] = None;
                    }
                }
                put_children(pool, item_id, children)?;
            }
            if gold_gained > 0 {
                self.gold = self.gold.wrapping_add(gold_gained);
            }
        }

        let added = self.backpack.add_item(pool, db, item_id)?;
        Ok(AwardOutcome {
            item: item_id,
            gold_gained,
            added: Some(added),
        })
    }

    /// Find the first backpack item matching an object ID, recursively through
    /// child containers.
    pub fn find_backpack_item(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<Option<ItemId>, InventoryError> {
        self.backpack.find_by_id_recursive(pool, db, object_id)
    }

    /// Set the identified bit on matching backpack items (`Identify` command).
    pub fn identify_backpack_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<usize, InventoryError> {
        self.backpack.identify_with_id(pool, db, object_id)
    }

    /// Damage the durability of the first matching backpack item using the
    /// verified multiplier shape.
    pub fn damage_backpack_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        n: i32,
    ) -> Result<Option<(ItemId, u16)>, InventoryError> {
        let Some(item_id) = self.find_backpack_item(pool, db, object_id)? else {
            return Ok(None);
        };
        let durability = pool.get_mut(item_id)?.damage_durability_percent(n);
        Ok(Some((item_id, durability)))
    }

    /// Consume one charge from the first matching backpack item.
    pub fn consume_backpack_charge(
        &self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<Option<bool>, InventoryError> {
        let Some(item_id) = self.find_backpack_item(pool, db, object_id)? else {
            return Ok(None);
        };
        Ok(Some(pool.get_mut(item_id)?.consume_charge()))
    }
}

impl Default for CharacterInventory {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn take_children(pool: &mut ItemPool, id: ItemId) -> Result<Inventory, InventoryError> {
    let instance = pool.get_mut(id)?;
    Ok(std::mem::replace(&mut instance.children, Inventory::new(0)))
}

pub(crate) fn put_children(
    pool: &mut ItemPool,
    id: ItemId,
    children: Inventory,
) -> Result<(), InventoryError> {
    let instance = pool.get_mut(id)?;
    instance.children = children;
    Ok(())
}

impl Inventory {
    pub(crate) fn slots_mut(&mut self) -> &mut [Option<ItemId>] {
        &mut self.slots
    }
}

fn inventory_has_free_slot(inv: &Inventory, pool: &ItemPool, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    if inv.slots.iter().any(Option::is_none) {
        return true;
    }
    for id in inv.slots.iter().flatten() {
        if let Some(instance) = pool.get(*id) {
            if instance.is_active()
                && instance.capacity > 0
                && inventory_has_free_slot(&instance.children, pool, depth + 1)
            {
                return true;
            }
        }
    }
    false
}

fn find_by_def_ref_recursive(
    pool: &ItemPool,
    slots: &[Option<ItemId>],
    def_ref: DefRef,
) -> Option<ItemId> {
    for slot in slots {
        let Some(id) = *slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        if instance.def_ref == def_ref {
            return Some(id);
        }
        if instance.capacity > 0 {
            if let Some(found) = find_by_def_ref_recursive(pool, instance.children.slots(), def_ref)
            {
                return Some(found);
            }
        }
    }
    None
}

fn find_container_in_slots(
    pool: &ItemPool,
    db: &ItemDatabase,
    slots: &[Option<ItemId>],
    container_id: &str,
    container_name: &str,
) -> Result<Option<ItemId>, InventoryError> {
    for slot in slots {
        let Some(id) = *slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        let def = db.require(instance.def_ref)?;
        if instance.capacity > 0
            && def.id.eq_ignore_ascii_case(container_id)
            && (container_name.is_empty() || instance.name.eq_ignore_ascii_case(container_name))
        {
            return Ok(Some(id));
        }
        if instance.capacity > 0 {
            if let Some(found) = find_container_in_slots(
                pool,
                db,
                instance.children.slots(),
                container_id,
                container_name,
            )? {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}

fn count_def_in_slots(
    pool: &ItemPool,
    slots: &[Option<ItemId>],
    def_ref: DefRef,
    recursive: bool,
) -> u32 {
    let mut total = 0u32;
    for slot in slots {
        let Some(id) = *slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        if instance.def_ref == def_ref {
            total = total.saturating_add(instance.stack_count as u32);
        }
        if recursive && instance.capacity > 0 {
            total = total.saturating_add(count_def_in_slots(
                pool,
                instance.children.slots(),
                def_ref,
                true,
            ));
        }
    }
    total
}

fn delete_matching_in_slots(
    slots: &mut [Option<ItemId>],
    pool: &mut ItemPool,
    def_ref: DefRef,
    limit: &mut Option<u32>,
    outcome: &mut DeleteOutcome,
) -> Result<(), InventoryError> {
    for index in 0..slots.len() {
        let Some(item_id) = slots[index] else {
            continue;
        };
        if limit == &Some(0) {
            return Ok(());
        }
        let (matches, stack_count, capacity) = match pool.get_active(item_id) {
            Ok(instance) => (
                instance.def_ref == def_ref,
                instance.stack_count,
                instance.capacity,
            ),
            Err(_) => continue,
        };

        if matches {
            match limit {
                None => {
                    outcome.removed_items += 1;
                    outcome.units = outcome.units.saturating_add(stack_count as u32);
                    {
                        let instance = pool.get_mut(item_id)?;
                        instance.slot_index = 0;
                        instance.mark_deleted();
                        instance.clear_cell_link();
                    }
                    slots[index] = None;
                }
                Some(remaining) => {
                    if *remaining == 0 {
                        return Ok(());
                    }
                    let take = (*remaining).min(stack_count as u32);
                    *remaining -= take;
                    outcome.units = outcome.units.saturating_add(take);
                    if take >= stack_count as u32 {
                        outcome.removed_items += 1;
                        {
                            let instance = pool.get_mut(item_id)?;
                            instance.slot_index = 0;
                            instance.mark_deleted();
                            instance.clear_cell_link();
                        }
                        slots[index] = None;
                    } else {
                        let instance = pool.get_mut(item_id)?;
                        instance.stack_count = (stack_count as u32 - take) as u16;
                    }
                    if *remaining == 0 {
                        return Ok(());
                    }
                }
            }
            continue;
        }

        if capacity > 0 {
            let mut children = take_children(pool, item_id)?;
            let result =
                delete_matching_in_slots(children.slots_mut(), pool, def_ref, limit, outcome);
            put_children(pool, item_id, children)?;
            result?;
            if limit == &Some(0) {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn identify_in_slots(
    pool: &mut ItemPool,
    slots: &[Option<ItemId>],
    def_ref: DefRef,
    count: &mut usize,
) -> Result<(), InventoryError> {
    for slot in slots {
        let Some(id) = *slot else {
            continue;
        };
        let (matches, child_slots) = match pool.get_active(id) {
            Ok(instance) => (
                instance.def_ref == def_ref,
                if instance.capacity > 0 {
                    instance.children.slots().to_vec()
                } else {
                    Vec::new()
                },
            ),
            Err(_) => continue,
        };
        if matches {
            pool.get_mut(id)?.set_identified(true);
            *count += 1;
        }
        if !child_slots.is_empty() {
            identify_in_slots(pool, &child_slots, def_ref, count)?;
        }
    }
    Ok(())
}
