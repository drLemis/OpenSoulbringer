//! Deterministic shop transaction core: stock listing, buy, sell, repair, and
//! identify.
//!
//! This module is renderer-independent and performs no session edits. It works
//! over the existing [`CharacterInventory`], [`Shop`], [`ItemPool`], and
//! [`ItemDatabase`] types so the future window shop screen and the headless
//! tests share one deterministic implementation.
//!
//! # Verified rules used here
//!
//! - Buy price per unit: `Shop::buy_price_for_def` (`FUN_0063e910` mode 2/7,
//!   factor `shop+0x28`).
//! - Sell price per unit: `Shop::sell_price` (`FUN_0063cfe4`, factor
//!   `shop+0x24`, durability-scaled).
//! - Gold: `CharacterInventory::can_afford` / `gold_add` / `gold_sub`
//!   (`AFFORD-`, `Gold+`, `Gold-`).
//! - Stock removal: [`Shop::take_stock_units`], first-match array order.
//! - Stock creation on sell: [`Shop::stock_item`], which creates the `"err"`
//!   instance with the identified bit, matching the `Stock` command.
//! - Backpack insertion: [`crate::inventory::Inventory::add_item`] stacking and
//!   free-slot rules.
//!
//! # Documented boundary
//!
//! The retail shop UI transaction wrapper (`WillBuy`, haggle/charisma checks,
//! shop-open/close state, and the exact order of stock/gold writes inside the
//! UI callback) is **not** decoded. This module therefore implements only the
//! verified pieces: verified prices, verified stock rules, and conserved
//! gold/item movement. It does not implement `WillBuy`, reputation, or any
//! price negotiation.

use std::fmt;

use crate::inventory::equipment::Equipment;
use crate::inventory::error::InventoryError;
use crate::inventory::inventory::{CharacterInventory, Inventory};
use crate::inventory::item::{ItemId, ItemPool};
use crate::inventory::obj::{DefRef, ItemDatabase};
use crate::inventory::shop::{SHOP_STOCK_CAPACITY, Shop};

/// Typed failure from a deterministic shop transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TradeError {
    /// `quantity` was zero or does not fit the saved `u16` stack field.
    InvalidQuantity,
    /// No shop has the requested shop ID.
    UnknownShop { shop_id: String },
    /// No character has the requested name.
    UnknownCharacter { name: String },
    /// No item definition has the requested object ID.
    UnknownItem { object_id: String },
    /// The item definition has no durability or the instance is undamaged.
    NotRepairable { object_id: String },
    /// The matching backpack item is worn or held by the character.
    EquippedNotRepairable { object_id: String },
    /// The item is a container or is already effectively identified.
    NotIdentifiable { object_id: String },
    /// The shop has no matching stock entry.
    NotInStock { object_id: String },
    /// The shop has fewer units than requested.
    InsufficientStock {
        object_id: String,
        available: u32,
        requested: u32,
    },
    /// The character cannot pay the total price.
    InsufficientGold { price: u32, gold: u32 },
    /// The backpack cannot accept the purchased units.
    BackpackFull { capacity: usize },
    /// The character has no matching item to sell.
    NotInBackpack { object_id: String },
    /// The character has fewer units than requested.
    InsufficientItems {
        object_id: String,
        available: u32,
        requested: u32,
    },
    /// The shop stock list is at its 1000-entry save limit.
    StockFull { capacity: usize },
    /// `unit price * quantity` does not fit the 32-bit gold field.
    PriceOverflow,
    /// Underlying inventory/pool failure.
    Inventory(InventoryError),
}

impl From<InventoryError> for TradeError {
    fn from(error: InventoryError) -> Self {
        Self::Inventory(error)
    }
}

impl fmt::Display for TradeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidQuantity => write!(f, "quantity must be between 1 and 65535"),
            Self::UnknownShop { shop_id } => write!(f, "unknown shop: {shop_id}"),
            Self::UnknownCharacter { name } => write!(f, "unknown character: {name}"),
            Self::UnknownItem { object_id } => write!(f, "unknown item: {object_id}"),
            Self::NotRepairable { object_id } => write!(f, "{object_id} is not damaged"),
            Self::EquippedNotRepairable { object_id } => {
                write!(f, "remove worn or held {object_id} before repair")
            }
            Self::NotIdentifiable { object_id } => {
                write!(f, "{object_id} cannot be identified")
            }
            Self::NotInStock { object_id } => write!(f, "shop has no {object_id} in stock"),
            Self::InsufficientStock {
                object_id,
                available,
                requested,
            } => write!(
                f,
                "shop has {available} {object_id} in stock (requested {requested})"
            ),
            Self::InsufficientGold { price, gold } => {
                write!(f, "not enough gold ({price} needed, {gold} available)")
            }
            Self::BackpackFull { capacity } => {
                write!(f, "backpack is full (capacity {capacity})")
            }
            Self::NotInBackpack { object_id } => {
                write!(f, "no {object_id} in the backpack")
            }
            Self::InsufficientItems {
                object_id,
                available,
                requested,
            } => write!(
                f,
                "backpack has {available} {object_id} (requested {requested})"
            ),
            Self::StockFull { capacity } => {
                write!(f, "shop stock is full (capacity {capacity})")
            }
            Self::PriceOverflow => write!(f, "price overflows the 32-bit gold range"),
            Self::Inventory(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for TradeError {}

/// One shop stock row prepared for rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopEntryView {
    /// Position of this entry in the shop stock array (`+0x2C`).
    pub stock_index: usize,
    /// Pool index of the stock instance.
    pub pool_index: u32,
    /// Definition reference of the stock instance.
    pub def_ref: DefRef,
    /// Object definition ID (`apple`, `sword`, ...).
    pub object_id: String,
    /// Identified display-name key, falling back to the object ID.
    pub display_name: String,
    /// Units available in this stock entry.
    pub count: u16,
    /// Verified buy price per unit.
    pub unit_price: i32,
    /// True when the viewer can pay for one unit.
    pub affordable: bool,
}

/// One backpack row prepared for the sell side of a shop screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellEntryView {
    /// Original backpack slot index.
    pub slot_index: usize,
    /// Pool index of the backpack item.
    pub pool_index: u32,
    /// Object definition ID.
    pub object_id: String,
    /// Identified display-name key, falling back to the object ID.
    pub display_name: String,
    /// Units in this backpack stack.
    pub count: u16,
    /// Verified sell price per unit for this instance.
    pub unit_price: i32,
}

/// One repairable backpack row prepared for a shop repair screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairEntryView {
    /// Original backpack slot index.
    pub slot_index: usize,
    /// Pool index of the backpack item.
    pub pool_index: u32,
    /// Object definition ID.
    pub object_id: String,
    /// Identified display-name key, falling back to the object ID.
    pub display_name: String,
    /// Current instance durability.
    pub durability: u16,
    /// Definition base durability clamped to `u16`.
    pub max_durability: u16,
    /// Verified repair price for this instance.
    pub unit_price: i32,
    /// True when the viewer can pay for this repair.
    pub affordable: bool,
}

/// One identifiable backpack row prepared for a shop identify screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentifyEntryView {
    /// Original backpack slot index.
    pub slot_index: usize,
    /// Pool index of the backpack item.
    pub pool_index: u32,
    /// Object definition ID.
    pub object_id: String,
    /// Identified display-name key, falling back to the object ID.
    pub display_name: String,
    /// Units in this backpack stack.
    pub count: u16,
    /// Verified identify price.
    pub unit_price: i32,
    /// True when the viewer can pay for this identification.
    pub affordable: bool,
}

/// Render-ready view of one shop for the future window shop screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopView {
    pub shop_id: String,
    /// Character gold at view-build time.
    pub gold: u32,
    /// Stock rows in save-array order.
    pub entries: Vec<ShopEntryView>,
}

/// Result of a successful buy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyOutcome {
    pub object_id: String,
    /// Units purchased.
    pub quantity: u16,
    /// Verified buy price per unit.
    pub unit_price: i32,
    /// `unit_price * quantity`.
    pub total_price: u32,
    pub gold_before: u32,
    pub gold_after: u32,
    /// Units of this object left in shop stock.
    pub stock_remaining: u32,
}

/// Result of a successful sell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SellOutcome {
    pub object_id: String,
    /// Units sold.
    pub quantity: u16,
    /// Verified sell price per unit.
    pub unit_price: i32,
    /// `unit_price * quantity`.
    pub total_price: u32,
    pub gold_before: u32,
    pub gold_after: u32,
    /// New stock instance created for the sold units.
    pub stock_entry: ItemId,
    /// Units of this object now in shop stock.
    pub stock_remaining: u32,
}

/// Result of a successful repair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairOutcome {
    pub object_id: String,
    /// Verified repair price.
    pub unit_price: i32,
    pub gold_before: u32,
    pub gold_after: u32,
    pub durability_before: u16,
    pub durability_after: u16,
}

/// Result of a successful identify.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentifyOutcome {
    pub object_id: String,
    /// Verified identify price.
    pub unit_price: i32,
    pub gold_before: u32,
    pub gold_after: u32,
}

fn display_name(def: &crate::inventory::ItemDef, object_id: &str) -> String {
    let key = def.identified_name_key.trim();
    if key.is_empty() {
        object_id.to_owned()
    } else {
        key.to_owned()
    }
}

/// Total units of `object_id` currently available in shop stock.
pub fn available_stock(shop: &Shop, pool: &ItemPool, db: &ItemDatabase, object_id: &str) -> u32 {
    let Ok(def_ref) = db.resolve_ref(object_id) else {
        return 0;
    };
    shop.stock()
        .iter()
        .filter_map(|id| pool.get_active(*id).ok())
        .filter(|instance| instance.def_ref == def_ref)
        .map(|instance| u32::from(instance.stack_count))
        .sum()
}

/// List shop stock in save-array order.
///
/// Stock pointers that are missing, deleted, or whose definition cannot be
/// resolved are skipped; every other entry becomes one row. Prices come from
/// the verified buy formula, so no price or object ID is hard-coded here.
pub fn list_stock(
    shop: &Shop,
    pool: &ItemPool,
    db: &ItemDatabase,
    gold: u32,
) -> Vec<ShopEntryView> {
    let mut entries = Vec::new();
    for (stock_index, id) in shop.stock().iter().enumerate() {
        let Ok(instance) = pool.get_active(*id) else {
            continue;
        };
        let Some(def) = db.get(instance.def_ref) else {
            continue;
        };
        let Ok(unit_price) = shop.buy_price_for_def(db, instance.def_ref) else {
            continue;
        };
        entries.push(ShopEntryView {
            stock_index,
            pool_index: id.index(),
            def_ref: instance.def_ref,
            object_id: def.id.clone(),
            display_name: display_name(def, &def.id),
            count: instance.stack_count,
            unit_price,
            affordable: unit_price >= 0 && gold >= unit_price as u32,
        });
    }
    entries
}

/// Build the render-ready shop view for one character.
pub fn build_shop_view(
    character: &CharacterInventory,
    shop: &Shop,
    pool: &ItemPool,
    db: &ItemDatabase,
) -> ShopView {
    ShopView {
        shop_id: shop.id.clone(),
        gold: character.gold,
        entries: list_stock(shop, pool, db, character.gold),
    }
}

/// List backpack items that can be sold to `shop`, in slot order.
pub fn list_sellable(
    character: &CharacterInventory,
    shop: &Shop,
    pool: &ItemPool,
    db: &ItemDatabase,
) -> Vec<SellEntryView> {
    let mut entries = Vec::new();
    for (slot_index, slot) in character.backpack.slots().iter().enumerate() {
        let Some(id) = *slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        let Some(def) = db.get(instance.def_ref) else {
            continue;
        };
        let Ok(unit_price) = shop.sell_price(db, instance) else {
            continue;
        };
        entries.push(SellEntryView {
            slot_index,
            pool_index: id.index(),
            object_id: def.id.clone(),
            display_name: display_name(def, &def.id),
            count: instance.stack_count,
            unit_price,
        });
    }
    entries
}

fn equipment_references_item(equipment: &Equipment, item_id: ItemId) -> bool {
    equipment.slots.iter().any(|slot| *slot == Some(item_id))
        || equipment.held == Some(item_id)
        || equipment.equipped_mirror == Some(item_id)
        || equipment.left_hand == Some(item_id)
}

fn clamped_max_durability(base: i32) -> u16 {
    base.clamp(0, i32::from(u16::MAX)) as u16
}

fn collect_matching_item_ids(
    slots: &[Option<ItemId>],
    pool: &ItemPool,
    def_ref: DefRef,
    depth: usize,
    out: &mut Vec<ItemId>,
) {
    if depth > 16 {
        return;
    }
    for id in slots.iter().flatten().copied() {
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        if instance.def_ref == def_ref {
            out.push(id);
        }
        if instance.capacity > 0 {
            collect_matching_item_ids(instance.children.slots(), pool, def_ref, depth + 1, out);
        }
    }
}

/// List backpack items that are damaged and can be repaired at `shop`, in slot
/// order. Worn and held items are skipped.
pub fn list_repairable(
    character: &CharacterInventory,
    shop: &Shop,
    pool: &ItemPool,
    db: &ItemDatabase,
    gold: u32,
) -> Vec<RepairEntryView> {
    let mut entries = Vec::new();
    for (slot_index, slot) in character.backpack.slots().iter().enumerate() {
        let Some(id) = *slot else {
            continue;
        };
        if equipment_references_item(&character.equipment, id) {
            continue;
        }
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        let Some(def) = db.get(instance.def_ref) else {
            continue;
        };
        let max_durability = clamped_max_durability(def.durability);
        if max_durability == 0 || instance.durability >= max_durability {
            continue;
        }
        let Ok(unit_price) = shop.repair_price(db, instance) else {
            continue;
        };
        entries.push(RepairEntryView {
            slot_index,
            pool_index: id.index(),
            object_id: def.id.clone(),
            display_name: display_name(def, &def.id),
            durability: instance.durability,
            max_durability,
            unit_price,
            affordable: gold >= unit_price.max(0) as u32,
        });
    }
    entries
}

/// List backpack items that are unidentified and can be identified at `shop`,
/// in slot order. Containers and already effectively identified items are
/// skipped.
pub fn list_identifiable(
    character: &CharacterInventory,
    shop: &Shop,
    pool: &ItemPool,
    db: &ItemDatabase,
    gold: u32,
) -> Vec<IdentifyEntryView> {
    let mut entries = Vec::new();
    for (slot_index, slot) in character.backpack.slots().iter().enumerate() {
        let Some(id) = *slot else {
            continue;
        };
        if equipment_references_item(&character.equipment, id) {
            continue;
        }
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        let Some(def) = db.get(instance.def_ref) else {
            continue;
        };
        if def.is_container() || instance.is_identified_effective(def, false) {
            continue;
        }
        let Ok(unit_price) = shop.identify_price(db, instance.def_ref) else {
            continue;
        };
        if unit_price <= 0 {
            continue;
        }
        entries.push(IdentifyEntryView {
            slot_index,
            pool_index: id.index(),
            object_id: def.id.clone(),
            display_name: display_name(def, &def.id),
            count: instance.stack_count,
            unit_price,
            affordable: gold >= unit_price.max(0) as u32,
        });
    }
    entries
}

/// True when `quantity` units of `def_ref` can enter the container using the
/// same merge/split rules as [`Inventory::add_item`].
fn accepts_quantity(
    inventory: &Inventory,
    pool: &ItemPool,
    db: &ItemDatabase,
    def_ref: DefRef,
    mut quantity: u32,
) -> Result<bool, InventoryError> {
    if quantity == 0 {
        return Ok(true);
    }
    let def = db.require(def_ref)?;
    let max_stack = if def.max_stack > 1 {
        u32::from(def.max_stack)
    } else {
        1
    };
    if def.max_stack > 1 {
        for slot in inventory.slots() {
            if quantity == 0 {
                break;
            }
            let Some(id) = *slot else {
                continue;
            };
            let Ok(instance) = pool.get_active(id) else {
                continue;
            };
            if instance.def_ref == def_ref && instance.stack_count < u16::from(def.max_stack) {
                let room = u32::from(u16::from(def.max_stack) - instance.stack_count);
                quantity -= room.min(quantity);
            }
        }
    }
    if quantity == 0 {
        return Ok(true);
    }
    let chunks = quantity.div_ceil(max_stack);
    if inventory.free_slot_indices().len() >= chunks as usize {
        return Ok(true);
    }
    // `add_item` only falls back to a nested container for a single chunk.
    if chunks == 1 {
        for slot in inventory.slots() {
            let Some(id) = *slot else {
                continue;
            };
            let Ok(instance) = pool.get_active(id) else {
                continue;
            };
            if instance.capacity > 0
                && instance.children.capacity() > 0
                && children_have_free_slot(&instance.children, pool, 0)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn children_have_free_slot(inventory: &Inventory, pool: &ItemPool, depth: usize) -> bool {
    if depth > 16 {
        return false;
    }
    if inventory.slots().iter().any(Option::is_none) {
        return true;
    }
    inventory.slots().iter().flatten().any(|id| {
        pool.get_active(*id)
            .map(|instance| {
                instance.capacity > 0
                    && children_have_free_slot(&instance.children, pool, depth + 1)
            })
            .unwrap_or(false)
    })
}

fn checked_total(unit_price: i32, quantity: u16) -> Result<u32, TradeError> {
    let total = i64::from(unit_price.max(0)) * i64::from(quantity);
    if total > i64::from(u32::MAX) {
        return Err(TradeError::PriceOverflow);
    }
    Ok(total as u32)
}

fn checked_quantity(quantity: u32) -> Result<u16, TradeError> {
    if quantity == 0 || quantity > u32::from(u16::MAX) {
        return Err(TradeError::InvalidQuantity);
    }
    Ok(quantity as u16)
}

/// Buy `quantity` units of `object_id` from `shop`.
///
/// Validation order is stock, price, gold, then backpack capacity, so a failed
/// buy leaves gold, items, and stock untouched. On success the stock units are
/// removed first, the new stack is inserted into the backpack, and gold is
/// subtracted last; each step is deterministic and conserved.
pub fn buy(
    character: &mut CharacterInventory,
    shop: &mut Shop,
    pool: &mut ItemPool,
    db: &ItemDatabase,
    object_id: &str,
    quantity: u32,
) -> Result<BuyOutcome, TradeError> {
    let quantity = checked_quantity(quantity)?;
    let def_ref = db
        .resolve_ref(object_id)
        .map_err(|_| TradeError::UnknownItem {
            object_id: object_id.to_owned(),
        })?;
    let available = available_stock(shop, pool, db, object_id);
    if available == 0 {
        return Err(TradeError::NotInStock {
            object_id: object_id.to_owned(),
        });
    }
    if u32::from(quantity) > available {
        return Err(TradeError::InsufficientStock {
            object_id: object_id.to_owned(),
            available,
            requested: u32::from(quantity),
        });
    }
    let unit_price = shop.buy_price_for_def(db, def_ref)?;
    let total_price = checked_total(unit_price, quantity)?;
    if !character.can_afford(total_price) {
        return Err(TradeError::InsufficientGold {
            price: total_price,
            gold: character.gold,
        });
    }
    if !accepts_quantity(&character.backpack, pool, db, def_ref, u32::from(quantity))? {
        return Err(TradeError::BackpackFull {
            capacity: character.backpack.capacity(),
        });
    }

    let gold_before = character.gold;
    let new_item = pool.create_from_def_with_count(db, def_ref, "err", 100, quantity)?;
    if character.backpack.add_item(pool, db, new_item).is_err() {
        // The capacity pre-check should make this unreachable; keep the pool
        // clean if it ever happens.
        let _ = pool.mark_deleted(new_item);
        return Err(TradeError::BackpackFull {
            capacity: character.backpack.capacity(),
        });
    }
    let removed = shop.take_stock_units(pool, db, object_id, u32::from(quantity))?;
    debug_assert_eq!(removed, u32::from(quantity));
    character.gold_sub(total_price);
    Ok(BuyOutcome {
        object_id: object_id.to_owned(),
        quantity,
        unit_price,
        total_price,
        gold_before,
        gold_after: character.gold,
        stock_remaining: available - removed,
    })
}

/// Sell `quantity` units of `object_id` from the character backpack to `shop`.
///
/// The sell price is the verified per-instance price of the first matching
/// backpack item. Units are removed recursively (child containers included)
/// using the same rule as the `Delete` family, then one stock entry with the
/// sold count is created through [`Shop::stock_item`], and gold is added last.
pub fn sell(
    character: &mut CharacterInventory,
    shop: &mut Shop,
    pool: &mut ItemPool,
    db: &ItemDatabase,
    object_id: &str,
    quantity: u32,
) -> Result<SellOutcome, TradeError> {
    let quantity = checked_quantity(quantity)?;
    let def_ref = db
        .resolve_ref(object_id)
        .map_err(|_| TradeError::UnknownItem {
            object_id: object_id.to_owned(),
        })?;
    let available = character
        .backpack
        .count_item_recursive(pool, db, object_id)?;
    if available == 0 {
        return Err(TradeError::NotInBackpack {
            object_id: object_id.to_owned(),
        });
    }
    if u32::from(quantity) > available {
        return Err(TradeError::InsufficientItems {
            object_id: object_id.to_owned(),
            available,
            requested: u32::from(quantity),
        });
    }
    if shop.stock_count() >= SHOP_STOCK_CAPACITY {
        return Err(TradeError::StockFull {
            capacity: SHOP_STOCK_CAPACITY,
        });
    }
    let priced_item = character
        .backpack
        .find_by_id_recursive(pool, db, object_id)?
        .ok_or_else(|| TradeError::NotInBackpack {
            object_id: object_id.to_owned(),
        })?;
    let unit_price = shop.sell_price_for_item(pool, db, priced_item)?;
    let total_price = checked_total(unit_price, quantity)?;

    let mut matching_ids = Vec::new();
    collect_matching_item_ids(
        character.backpack.slots(),
        pool,
        def_ref,
        0,
        &mut matching_ids,
    );
    let referenced_ids: Vec<ItemId> = matching_ids
        .into_iter()
        .filter(|&id| equipment_references_item(&character.equipment, id))
        .collect();

    let gold_before = character.gold;
    let deleted =
        character
            .backpack
            .delete_with_id(pool, db, object_id, Some(u32::from(quantity)))?;
    if deleted.units < u32::from(quantity) {
        return Err(TradeError::InsufficientItems {
            object_id: object_id.to_owned(),
            available: deleted.units,
            requested: u32::from(quantity),
        });
    }
    for id in referenced_ids {
        if !pool.is_active(id) {
            character.equipment.clear_item_references(id);
        }
    }
    let stock_entry = shop.stock_item(pool, db, object_id, quantity)?;
    character.gold_add(total_price);
    Ok(SellOutcome {
        object_id: object_id.to_owned(),
        quantity,
        unit_price,
        total_price,
        gold_before,
        gold_after: character.gold,
        stock_entry,
        stock_remaining: available_stock(shop, pool, db, object_id),
    })
}

/// Repair exactly `item` when it is a damaged, unequipped top-level backpack
/// item.
///
/// The item is resolved, checked for top-level backpack presence, equipment
/// references, damage, price, and gold before any mutation. A failed repair
/// leaves durability and gold untouched.
pub fn repair_item(
    character: &mut CharacterInventory,
    shop: &Shop,
    pool: &mut ItemPool,
    db: &ItemDatabase,
    item: ItemId,
) -> Result<RepairOutcome, TradeError> {
    let instance = pool.get_active(item)?;
    let def = db.require(instance.def_ref)?;
    let object_id = def.id.clone();
    if !character.backpack.contains(item) {
        return Err(TradeError::NotInBackpack { object_id });
    }
    if equipment_references_item(&character.equipment, item) {
        return Err(TradeError::EquippedNotRepairable { object_id });
    }
    let durability_before = instance.durability;
    let durability_after = clamped_max_durability(def.durability);
    if durability_after == 0 || durability_before >= durability_after {
        return Err(TradeError::NotRepairable { object_id });
    }
    let unit_price = shop.repair_price(db, instance)?;
    let cost = unit_price.max(0) as u32;
    if !character.can_afford(cost) {
        return Err(TradeError::InsufficientGold {
            price: cost,
            gold: character.gold,
        });
    }
    let gold_before = character.gold;
    pool.get_mut(item)?.durability = durability_after;
    character.gold_sub(cost);
    Ok(RepairOutcome {
        object_id,
        unit_price,
        gold_before,
        gold_after: character.gold,
        durability_before,
        durability_after,
    })
}

/// Identify exactly `item` when it is an unidentified, unequipped,
/// non-container top-level backpack item.
///
/// The item is resolved, checked for top-level backpack presence, equipment
/// references, identifiability, price, and gold before any mutation. A failed
/// identify leaves the instance flags and gold untouched.
pub fn identify_item(
    character: &mut CharacterInventory,
    shop: &Shop,
    pool: &mut ItemPool,
    db: &ItemDatabase,
    item: ItemId,
) -> Result<IdentifyOutcome, TradeError> {
    let instance = pool.get_active(item)?;
    let def = db.require(instance.def_ref)?;
    let object_id = def.id.clone();
    if !character.backpack.contains(item) {
        return Err(TradeError::NotInBackpack { object_id });
    }
    if equipment_references_item(&character.equipment, item) {
        return Err(TradeError::EquippedNotRepairable { object_id });
    }
    if def.is_container() || instance.is_identified_effective(def, false) {
        return Err(TradeError::NotIdentifiable { object_id });
    }
    let unit_price = shop.identify_price(db, instance.def_ref)?;
    if unit_price <= 0 {
        return Err(TradeError::NotIdentifiable { object_id });
    }
    let cost = unit_price.max(0) as u32;
    if !character.can_afford(cost) {
        return Err(TradeError::InsufficientGold {
            price: cost,
            gold: character.gold,
        });
    }
    let gold_before = character.gold;
    pool.get_mut(item)?.set_identified(true);
    character.gold_sub(cost);
    Ok(IdentifyOutcome {
        object_id,
        unit_price,
        gold_before,
        gold_after: character.gold,
    })
}

/// Repair the first eligible top-level backpack item matching `object_id`.
///
/// Scans slots in order, skips equipment-referenced or undamaged items, and
/// delegates the selected instance to [`repair_item`].
pub fn repair(
    character: &mut CharacterInventory,
    shop: &Shop,
    pool: &mut ItemPool,
    db: &ItemDatabase,
    object_id: &str,
) -> Result<RepairOutcome, TradeError> {
    let def_ref = db
        .resolve_ref(object_id)
        .map_err(|_| TradeError::UnknownItem {
            object_id: object_id.to_owned(),
        })?;
    let def = db.require(def_ref)?;
    let max_durability = clamped_max_durability(def.durability);
    let mut any_matching = false;
    let mut any_unequipped = false;
    let mut selected = None;
    for slot in character.backpack.slots() {
        let Some(id) = *slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        if instance.def_ref != def_ref {
            continue;
        }
        any_matching = true;
        if equipment_references_item(&character.equipment, id) {
            continue;
        }
        any_unequipped = true;
        if max_durability > 0 && instance.durability < max_durability {
            selected = Some(id);
            break;
        }
    }
    let Some(item_id) = selected else {
        if !any_matching {
            return Err(TradeError::NotInBackpack {
                object_id: object_id.to_owned(),
            });
        }
        if any_unequipped {
            return Err(TradeError::NotRepairable {
                object_id: object_id.to_owned(),
            });
        }
        return Err(TradeError::EquippedNotRepairable {
            object_id: object_id.to_owned(),
        });
    };
    repair_item(character, shop, pool, db, item_id)
}

/// Identify the first eligible top-level backpack item matching `object_id`.
///
/// Scans slots in order, skips equipment-referenced, container, or identified
/// items, and delegates the selected instance to [`identify_item`].
pub fn identify(
    character: &mut CharacterInventory,
    shop: &Shop,
    pool: &mut ItemPool,
    db: &ItemDatabase,
    object_id: &str,
) -> Result<IdentifyOutcome, TradeError> {
    let def_ref = db
        .resolve_ref(object_id)
        .map_err(|_| TradeError::UnknownItem {
            object_id: object_id.to_owned(),
        })?;
    let mut any_matching = false;
    let mut any_unequipped = false;
    let mut selected = None;
    for slot in character.backpack.slots() {
        let Some(id) = *slot else {
            continue;
        };
        let Ok(instance) = pool.get_active(id) else {
            continue;
        };
        if instance.def_ref != def_ref {
            continue;
        }
        any_matching = true;
        if equipment_references_item(&character.equipment, id) {
            continue;
        }
        any_unequipped = true;
        let Some(def) = db.get(instance.def_ref) else {
            continue;
        };
        if def.is_container() || instance.is_identified_effective(def, false) {
            continue;
        }
        selected = Some(id);
        break;
    }
    let Some(item_id) = selected else {
        if !any_matching {
            return Err(TradeError::NotInBackpack {
                object_id: object_id.to_owned(),
            });
        }
        if any_unequipped {
            return Err(TradeError::NotIdentifiable {
                object_id: object_id.to_owned(),
            });
        }
        return Err(TradeError::EquippedNotRepairable {
            object_id: object_id.to_owned(),
        });
    };
    identify_item(character, shop, pool, db, item_id)
}
