//! Inventory and equipment module (Phase 4.5).
//!
//! This module owns:
//!
//! - `obj.dat` item definitions (`ItemDef`, `ItemDatabase`) and `iobjs.dat`
//!   model indices (`IobjsTable`), including the known line-202 anomaly.
//! - Live item instances (`ItemInstance`, `ItemId`, `ItemPool`) matching the
//!   192-byte saved `I` record fields.
//! - Containers (`Inventory`) with stack merging, nested container placement,
//!   deletion, splitting, and deterministic snapshots.
//! - Character gold, backpack, hand pointers, 19 equipment slots, armor/ring
//!   bonuses, and durability helpers (`CharacterInventory`, `Equipment`).
//! - Shop stock basics (`Shop`) and script-facing command/predicate dispatch
//!   (`CommandProcessor`, `CommandHost`, `MemoryHost`).
//!
//! The public notes in `docs/notes/inventory-implementation.md` document the
//! verified rules, documented simplifications, and the open engine gaps.

pub mod commands;
pub mod equipment;
pub mod error;
pub mod gold;
pub mod inventory;
pub mod item;
pub mod item_use;
pub mod obj;
pub mod shop;

pub use commands::{
    CommandHost, CommandOutcome, CommandProcessor, MemoryCharacter, MemoryHost,
    tokenize_command_line,
};
pub use equipment::{
    CombatEquipment, EQUIP_SLOT_ARMS, EQUIP_SLOT_BODY, EQUIP_SLOT_BOOTS, EQUIP_SLOT_CLOAK,
    EQUIP_SLOT_COUNT, EQUIP_SLOT_GLOVES, EQUIP_SLOT_HEAD, EQUIP_SLOT_LEGS, EQUIP_SLOT_OFFHAND,
    EQUIP_SLOT_RING_1, EQUIP_SLOT_RING_2, EquipOutcome, Equipment, EquipmentBonuses, StatBonuses,
    equipment_slots_for_body_slot, ring_stat_bonuses,
};
pub use error::InventoryError;
pub use gold::{can_afford, gold_add, gold_sub};
pub use inventory::{
    AddOutcome, AwardOutcome, BACKPACK_SLOTS, CharacterInventory, DeleteOutcome, Inventory,
    InventorySnapshot,
};
pub use item::{
    DURABILITY_DAMAGE_SCALE, ItemId, ItemInstance, ItemInstanceFlags, ItemPool, ItemPoolSnapshot,
    ItemSnapshot, is_item_examined, mark_definition_examined, scale_durability,
};
pub use item_use::{
    ITEM_USE_ACTION_COUNT, ITEM_USE_OBJECT_IDS, ItemUseOutcome, ItemUseSpec,
    action_id_for_object_id, item_use_spec, item_use_spec_for_object_id,
};
pub use obj::{
    AmmoKind, BUCKET_ARMOR, BUCKET_COUNT, BUCKET_GENERAL, BUCKET_WEAPON, BodySlotClass, DefRef,
    IobjsTable, ItemCategory, ItemClass, ItemDatabase, ItemDef, ItemFlags, ParseAnomaly,
};
pub use shop::{
    CRUC_SHOP_ID, SHOP_IDENTIFY_PRICE_FACTOR, SHOP_REPAIR_PRICE_FACTOR, SHOP_STOCK_CAPACITY, Shop,
};
