//! Character hand pointers, 19 armor/accessory slots, equipment bonuses, and
//! durability helpers.
//!
//! Verified character fields:
//!
//! - `+0x174`: right-hand/held item (`MakeHeld`).
//! - `+0x178`: equipped/drawn mirror copied from `+0x174` by `0x583644`.
//! - `+0x17C`: script left-hand item (`SetObjInLeftHand` / `SetObjNoInLeftHand`).
//! - `+0x180..+0x1C8`: 19 equipment slots.
//!
//! Verified T32 body-slot mapping: ring -> slots 9/10 (first free, then slot 9
//! swap), off-hand -> slot 4, gloves -> 7, boots -> 8, head -> 1, cloak -> 0,
//! body -> 3, legs -> 5, arms -> 6. Slots 2 and 11..18 are unused by retail
//! definitions. T32 values 0 and 3 follow a special drop/use path and are not
//! mapped to an equipment slot.
//!
//! Armor ratings and coefficients come from definition data (`+0x5C..+0x68`).
//! Ring stat bonuses are hardcoded ID checks in the executable (`0x46B430`,
//! `0x580D50`, `0x62D900`, `0x62E0D0`, `0x633640`), not data fields.

use crate::inventory::error::InventoryError;
use crate::inventory::item::{ItemId, ItemPool, is_item_examined};
use crate::inventory::obj::{DefRef, ItemDatabase};

/// Number of character equipment slot pointers at `+0x180..+0x1C8`.
pub const EQUIP_SLOT_COUNT: usize = 19;

pub const EQUIP_SLOT_CLOAK: usize = 0;
pub const EQUIP_SLOT_HEAD: usize = 1;
pub const EQUIP_SLOT_BODY: usize = 3;
pub const EQUIP_SLOT_OFFHAND: usize = 4;
pub const EQUIP_SLOT_LEGS: usize = 5;
pub const EQUIP_SLOT_ARMS: usize = 6;
pub const EQUIP_SLOT_GLOVES: usize = 7;
pub const EQUIP_SLOT_BOOTS: usize = 8;
pub const EQUIP_SLOT_RING_1: usize = 9;
pub const EQUIP_SLOT_RING_2: usize = 10;

/// Map a definition body-slot class T32 to candidate internal equipment slots.
///
/// Rings have two candidates (slots 9 and 10); all other mapped classes have
/// one. Unmapped classes return an empty slice.
pub const fn equipment_slots_for_body_slot(body_slot: u8) -> &'static [usize] {
    match body_slot {
        1 => &[EQUIP_SLOT_RING_1, EQUIP_SLOT_RING_2],
        2 => &[EQUIP_SLOT_OFFHAND],
        4 => &[EQUIP_SLOT_GLOVES],
        5 => &[EQUIP_SLOT_BOOTS],
        6 => &[EQUIP_SLOT_HEAD],
        7 => &[EQUIP_SLOT_CLOAK],
        8 => &[EQUIP_SLOT_BODY],
        9 => &[EQUIP_SLOT_LEGS],
        10 => &[EQUIP_SLOT_ARMS],
        _ => &[],
    }
}

/// Aggregated character stat bonuses from equipped rings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StatBonuses {
    /// `char+0x22` strength-like stat.
    pub strength: i32,
    /// `char+0x24` speed-like stat.
    pub speed: i32,
    /// `char+0x26` health-like stat.
    pub health: i32,
    /// `char+0x2A` mind-like stat.
    pub mind: i32,
    /// `char+0x2E` stat adjusted by the inventory UI.
    pub ui_health: i32,
    /// `char+0x32` stat adjusted by the inventory UI.
    pub ui_mind: i32,
}

impl StatBonuses {
    pub fn add(&mut self, other: Self) {
        self.strength += other.strength;
        self.speed += other.speed;
        self.health += other.health;
        self.mind += other.mind;
        self.ui_health += other.ui_health;
        self.ui_mind += other.ui_mind;
    }
}

/// Hardcoded ring stat bonus table keyed by definition object ID.
///
/// The executable tests these IDs directly; the bonuses are not stored in
/// `obj.dat`.
pub fn ring_stat_bonuses(object_id: &str) -> StatBonuses {
    if object_id.eq_ignore_ascii_case("ring_str") {
        StatBonuses {
            strength: 5,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_strb") {
        StatBonuses {
            strength: 10,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_spd") {
        StatBonuses {
            speed: 5,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_spdb") {
        StatBonuses {
            speed: 10,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_hlth") {
        StatBonuses {
            health: 5,
            ui_health: -50,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_hlthb") {
        StatBonuses {
            health: 10,
            ui_health: -100,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_mind") {
        StatBonuses {
            mind: 10,
            ui_mind: -50,
            ..StatBonuses::default()
        }
    } else if object_id.eq_ignore_ascii_case("ring_mindb") {
        StatBonuses {
            mind: 5,
            ui_mind: -50,
            ..StatBonuses::default()
        }
    } else {
        StatBonuses::default()
    }
}

/// Aggregated equipment bonuses for combat/UI consumption.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EquipmentBonuses {
    /// Sum of equipped definition armor ratings (`+0x5C`).
    pub armor_rating: i32,
    /// Sum of equipped definition armor coefficients (`+0x60..+0x68`).
    pub armor_coefficients: [f32; 3],
    /// Number of equipped slot items contributing to armor totals.
    pub armor_pieces: u32,
    /// Hardcoded ring bonuses currently equipped.
    pub stats: StatBonuses,
}

/// Combat-facing equipment lookup result.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatEquipment {
    pub held: Option<ItemId>,
    pub equipped_mirror: Option<ItemId>,
    pub left_hand: Option<ItemId>,
    pub armor_rating: i32,
    pub armor_coefficients: [f32; 3],
    pub armor_pieces: u32,
    pub stats: StatBonuses,
    pub slots: [Option<ItemId>; EQUIP_SLOT_COUNT],
}

/// Result of equipping an item into an armor/accessory slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EquipOutcome {
    pub slot: usize,
    pub equipped: ItemId,
    pub displaced: Option<ItemId>,
}

/// Character hand pointers and 19 equipment slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Equipment {
    /// `+0x174` right-hand/held item pointer.
    pub held: Option<ItemId>,
    /// `+0x178` equipped/drawn weapon mirror.
    pub equipped_mirror: Option<ItemId>,
    /// `+0x17C` script left-hand item pointer.
    pub left_hand: Option<ItemId>,
    /// `+0x180..+0x1C8` equipment slot pointers.
    pub slots: [Option<ItemId>; EQUIP_SLOT_COUNT],
}

impl Default for Equipment {
    fn default() -> Self {
        Self::new()
    }
}

impl Equipment {
    pub fn new() -> Self {
        Self {
            held: None,
            equipped_mirror: None,
            left_hand: None,
            slots: [None; EQUIP_SLOT_COUNT],
        }
    }

    pub fn held(&self) -> Option<ItemId> {
        self.held
    }

    pub fn equipped_mirror(&self) -> Option<ItemId> {
        self.equipped_mirror
    }

    pub fn left_hand(&self) -> Option<ItemId> {
        self.left_hand
    }

    pub fn slot(&self, slot: usize) -> Result<Option<ItemId>, InventoryError> {
        self.slots
            .get(slot)
            .copied()
            .ok_or(InventoryError::InvalidEquipmentSlot { slot })
    }

    pub fn set_equip_slot(
        &mut self,
        slot: usize,
        item: Option<ItemId>,
    ) -> Result<Option<ItemId>, InventoryError> {
        let target = self
            .slots
            .get_mut(slot)
            .ok_or(InventoryError::InvalidEquipmentSlot { slot })?;
        Ok(std::mem::replace(target, item))
    }

    /// `MakeHeld` / `0x469328`: write the right-hand item pointer `+0x174`.
    pub fn make_held(&mut self, item: Option<ItemId>) {
        self.held = item;
    }

    /// `0x583644`: copy held `+0x174` into the equipped/drawn mirror `+0x178`.
    pub fn sync_equipped_mirror(&mut self) {
        self.equipped_mirror = self.held;
    }

    /// `0x5835A4`: clear the equipped/drawn mirror.
    pub fn clear_equipped_mirror(&mut self) {
        self.equipped_mirror = None;
    }

    /// `SetObjInLeftHand`: write `+0x17C`.
    pub fn set_left_hand(&mut self, item: Option<ItemId>) {
        self.left_hand = item;
    }

    /// `SetNoObjInLeftHand` / `0x41BB44`: clear `+0x17C`.
    pub fn clear_left_hand(&mut self) {
        self.left_hand = None;
    }

    /// `0x542300`: return `+0x178` when `arg == 12`, otherwise `+0x17C`.
    pub fn hand_or_left(&self, arg: u8) -> Option<ItemId> {
        if arg == 12 {
            self.equipped_mirror
        } else {
            self.left_hand
        }
    }

    /// Equip an item into its slot mapping. Rings prefer slot 9 then slot 10;
    /// when both are full the first ring slot is swapped. Other slots replace
    /// any existing item and return it as `displaced`.
    pub fn equip(
        &mut self,
        pool: &ItemPool,
        db: &ItemDatabase,
        item_id: ItemId,
    ) -> Result<EquipOutcome, InventoryError> {
        let instance = pool.get_active(item_id)?;
        let def = db.require(instance.def_ref)?;
        let body_slot = def.body_slot.raw();
        let candidates = equipment_slots_for_body_slot(body_slot);
        if candidates.is_empty() {
            return Err(InventoryError::NotEquippable {
                id: def.id.clone(),
                body_slot,
            });
        }
        let slot = candidates
            .iter()
            .copied()
            .find(|&candidate| self.slots[candidate].is_none())
            .unwrap_or(candidates[0]);
        let previous = self.slots[slot].replace(item_id);
        let displaced = if previous == Some(item_id) {
            None
        } else {
            previous
        };
        Ok(EquipOutcome {
            slot,
            equipped: item_id,
            displaced,
        })
    }

    /// Clear an equipment slot and return the item that was there.
    pub fn unequip(&mut self, slot: usize) -> Result<Option<ItemId>, InventoryError> {
        let target = self
            .slots
            .get_mut(slot)
            .ok_or(InventoryError::InvalidEquipmentSlot { slot })?;
        Ok(target.take())
    }

    /// Remove an item from any equipment slot.
    pub fn unequip_item(&mut self, item_id: ItemId) -> bool {
        let mut removed = false;
        for slot in &mut self.slots {
            if *slot == Some(item_id) {
                *slot = None;
                removed = true;
            }
        }
        removed
    }

    /// `ISEQUIPED-<char>-<objectId>`: scan the 19 equipment slots and the
    /// `+0x178` equipped mirror for a matching definition pair. Held `+0x174`,
    /// left hand `+0x17C`, and backpack references are not checked.
    pub fn is_equipped(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<bool, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        Ok(self.is_equipped_ref(pool, def_ref))
    }

    pub fn is_equipped_ref(&self, pool: &ItemPool, def_ref: DefRef) -> bool {
        let matches = |id: Option<ItemId>| {
            id.is_some_and(|id| {
                pool.get_active(id)
                    .map(|instance| instance.def_ref == def_ref)
                    .unwrap_or(false)
            })
        };
        self.slots.iter().any(|slot| matches(*slot)) || matches(self.equipped_mirror)
    }

    /// `ISEXAMINED-<objectId>` queries the global pool rather than equipment,
    /// so this method delegates to the shared examine predicate.
    pub fn is_examined(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        current_map_tag: &str,
    ) -> Result<bool, InventoryError> {
        is_item_examined(pool, db, object_id, current_map_tag)
    }

    /// Clear all pointers (hand, mirror, left hand, and slots) that reference
    /// an item being removed/dropped.
    pub fn clear_item_references(&mut self, item_id: ItemId) {
        if self.held == Some(item_id) {
            self.held = None;
        }
        if self.equipped_mirror == Some(item_id) {
            self.equipped_mirror = None;
        }
        if self.left_hand == Some(item_id) {
            self.left_hand = None;
        }
        for slot in &mut self.slots {
            if *slot == Some(item_id) {
                *slot = None;
            }
        }
    }

    /// Sum armor data fields and hardcoded ring bonuses for equipped items.
    pub fn bonuses(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
    ) -> Result<EquipmentBonuses, InventoryError> {
        let mut armor_rating = 0i32;
        let mut armor_coefficients = [0.0f32; 3];
        let mut armor_pieces = 0u32;
        let mut stats = StatBonuses::default();
        for slot in &self.slots {
            let Some(item_id) = *slot else {
                continue;
            };
            let instance = match pool.get_active(item_id) {
                Ok(instance) => instance,
                Err(_) => continue,
            };
            let def = db.require(instance.def_ref)?;
            if def.armor_rating != 0 || def.armor_subtype != 0 {
                armor_pieces += 1;
            }
            armor_rating = armor_rating.saturating_add(def.armor_rating);
            for (target, value) in armor_coefficients.iter_mut().zip(def.armor_coeff) {
                *target += value;
            }
            stats.add(ring_stat_bonuses(&def.id));
        }
        Ok(EquipmentBonuses {
            armor_rating,
            armor_coefficients,
            armor_pieces,
            stats,
        })
    }

    /// Combat lookup containing held/drawn/left-hand item IDs, armor totals,
    /// ring stat bonuses, and the raw equipment slots.
    pub fn combat_lookup(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
    ) -> Result<CombatEquipment, InventoryError> {
        let bonuses = self.bonuses(pool, db)?;
        Ok(CombatEquipment {
            held: self.held,
            equipped_mirror: self.equipped_mirror,
            left_hand: self.left_hand,
            armor_rating: bonuses.armor_rating,
            armor_coefficients: bonuses.armor_coefficients,
            armor_pieces: bonuses.armor_pieces,
            stats: bonuses.stats,
            slots: self.slots,
        })
    }

    /// Apply `DamageItemInBackpackWithID` durability scaling to a pool item.
    pub fn damage_item(
        pool: &mut ItemPool,
        item_id: ItemId,
        n: i32,
    ) -> Result<u16, InventoryError> {
        Ok(pool.get_mut(item_id)?.damage_durability_percent(n))
    }
}
