//! Shop stock records and script stock helpers.
//!
//! Verified shop record fields (`0xFD8` bytes at `0x200F548`):
//!
//! - `+0x00 char[32]`: shop ID.
//! - `+0x20 u16`: `0x7FFF` or `0x00FF` in the retail save (role open).
//! - `+0x22 u16`: 3, 7, 0x13, 0x1B in the retail save (role open).
//! - `+0x24 f32`: sell-to-shop factor (default `0.6666667` = `0x3f2aaaab`).
//! - `+0x28 f32`: buy-from-shop factor (default `1.0` = `0x3f800000`).
//! - `+0x2C`: up to 1000 pool item pointers (saved as pool indices).
//! - `+0xFCC i32`: stock item count.
//!
//! `Stock` always creates a new pool instance named `"err"` with stack count
//! `+0x4A = n` and identified bit `0x02`. It does not merge with existing stock.
//! `DelStock` removes one matching stock entry in first-match order.
//!
//! Pricing follows the reversed formulas at `0x0063cfe4` (sell) and
//! `0x0063e910` (buy, repair, identify). The struct field names `buy_factor`
//! (offset `+0x24`) and `sell_factor` (`+0x28`) are kept for API stability, but
//! the formula assignment is by offset: `+0x24` is used when selling to a shop
//! and `+0x28` when buying from or repairing at a shop.

use crate::inventory::error::InventoryError;
use crate::inventory::item::{ItemId, ItemInstance, ItemPool};
use crate::inventory::obj::{DefRef, ItemDatabase};

/// Maximum stock entries in a shop record (`+0x2C` pointer[1000]).
pub const SHOP_STOCK_CAPACITY: usize = 1000;

/// Repair price multiplier (`0x36a142c`, `0.5f`).
pub const SHOP_REPAIR_PRICE_FACTOR: f64 = 0.5;
/// Identify price multiplier (`0x36a1440`, `0.05f`).
pub const SHOP_IDENTIFY_PRICE_FACTOR: f64 = 0.05;
/// Shop ID that enables free repairs (`DAT_01e466b4` / `CRUC_SHOP`).
pub const CRUC_SHOP_ID: &str = "CRUC_SHOP";

fn clamp_price(price: f64, factor: Option<f32>) -> f64 {
    if factor == Some(0.0) {
        0.0
    } else if price < 1.0 {
        1.0
    } else {
        price
    }
}

fn trunc_price(price: f64) -> i32 {
    if !price.is_finite() {
        0
    } else if price >= f64::from(i32::MAX) {
        i32::MAX
    } else if price <= f64::from(i32::MIN) {
        i32::MIN
    } else {
        price.trunc() as i32
    }
}

/// Shop record with its stock list.
#[derive(Debug, Clone, PartialEq)]
pub struct Shop {
    /// `+0x00`: shop ID (`HAMM_SHOP`, etc.).
    pub id: String,
    /// `+0x20`: unidentified short field.
    pub field_20: u16,
    /// `+0x22`: unidentified short field.
    pub field_22: u16,
    /// `+0x24`: buy-side factor constant (`0.6666667` in retail data).
    pub buy_factor: f32,
    /// `+0x28`: sell-side factor constant (`1.0` in retail data).
    pub sell_factor: f32,
    stock: Vec<ItemId>,
}

impl Shop {
    /// Create an empty shop with the retail default factors.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            field_20: 0x7FFF,
            field_22: 0,
            buy_factor: 2.0 / 3.0,
            sell_factor: 1.0,
            stock: Vec::new(),
        }
    }

    pub fn with_fields(
        id: impl Into<String>,
        field_20: u16,
        field_22: u16,
        buy_factor: f32,
        sell_factor: f32,
    ) -> Self {
        Self {
            id: id.into(),
            field_20,
            field_22,
            buy_factor,
            sell_factor,
            stock: Vec::new(),
        }
    }

    /// Stock pool IDs in save array order.
    pub fn stock(&self) -> &[ItemId] {
        &self.stock
    }

    /// Saved stock count (`+0xFCC i32`).
    pub fn stock_count(&self) -> usize {
        self.stock.len()
    }

    /// Pool indices for save `SHOPS` records (`+0x2C`).
    pub fn stock_pool_indices(&self) -> Vec<i32> {
        self.stock.iter().map(|id| id.save_index()).collect()
    }

    /// Restore a stock list directly from save pool indices.
    pub fn restore_stock(&mut self, indices: impl IntoIterator<Item = i32>) {
        self.stock = indices
            .into_iter()
            .filter_map(ItemId::from_save_index)
            .collect();
    }

    /// Count stock entries whose active pool item matches `def_ref`.
    pub fn stock_count_for_def(&self, pool: &ItemPool, def_ref: DefRef) -> usize {
        self.stock
            .iter()
            .filter(|&&id| {
                pool.get_active(id)
                    .map(|instance| instance.def_ref == def_ref)
                    .unwrap_or(false)
            })
            .count()
    }

    /// `Stock <shop> <objId> <n>`: create a new `"err"` instance with stack
    /// count `count`, set identified bit `0x02`, and append it.
    pub fn stock_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        count: u16,
    ) -> Result<ItemId, InventoryError> {
        if self.stock.len() >= SHOP_STOCK_CAPACITY {
            return Err(InventoryError::ShopStockFull {
                capacity: SHOP_STOCK_CAPACITY,
            });
        }
        let def = db.resolve(object_id)?;
        let item_id = pool.create_from_def(db, def.def_ref(), "err", 100)?;
        {
            let instance = pool.get_mut(item_id)?;
            instance.stack_count = count;
            instance.set_identified(true);
        }
        self.stock.push(item_id);
        Ok(item_id)
    }

    /// `Restock <shop> <objId> <n>`: count existing stock entries matching
    /// the definition (entries, not summed stack counts) and create one new
    /// stock entry with count `target - existing` when `target > existing`.
    pub fn restock(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        target_count: u16,
    ) -> Result<Option<ItemId>, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let existing = self.stock_count_for_def(pool, def_ref);
        if (target_count as usize) > existing {
            let add = target_count - existing as u16;
            let id = self.stock_item(pool, db, object_id, add)?;
            Ok(Some(id))
        } else {
            Ok(None)
        }
    }

    /// `DelStock <shop> <objId>`: remove the first matching stock entry. The
    /// pool item is left untouched in the pool, matching the array-shift
    /// description in the reverse-engineering note.
    pub fn del_stock(
        &mut self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<Option<ItemId>, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let position = self.stock.iter().position(|&id| {
            pool.get_active(id)
                .map(|instance| instance.def_ref == def_ref)
                .unwrap_or(false)
        });
        Ok(position.map(|index| self.stock.remove(index)))
    }

    /// Remove up to `units` units of `object_id` from stock in first-match
    /// array order, mirroring the buy-side stock consumption rule used by the
    /// deterministic trade core.
    ///
    /// Matching entries lose units from their stack count. An entry that
    /// reaches zero is removed from the stock list and its pool instance is
    /// marked deleted, so the shop and the pool stay consistent. Returns the
    /// number of units actually removed (`0` when nothing matched).
    pub fn take_stock_units(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        units: u32,
    ) -> Result<u32, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let mut remaining = units;
        let mut removed = 0u32;
        let mut index = 0usize;
        while index < self.stock.len() && remaining > 0 {
            let id = self.stock[index];
            let matches = pool
                .get_active(id)
                .map(|instance| instance.def_ref == def_ref)
                .unwrap_or(false);
            if !matches {
                index += 1;
                continue;
            }
            let available = u32::from(pool.get_active(id)?.stack_count);
            if available == 0 {
                self.stock.remove(index);
                pool.mark_deleted(id)?;
                continue;
            }
            let take = available.min(remaining);
            if take >= available {
                self.stock.remove(index);
                pool.mark_deleted(id)?;
            } else {
                let instance = pool.get_mut(id)?;
                instance.stack_count = (available - take) as u16;
                index += 1;
            }
            remaining -= take;
            removed += take;
        }
        Ok(removed)
    }

    /// `ISINSHOP-<shop>-<objectId>`: true when any stock entry matches the
    /// definition pair.
    pub fn is_in_shop(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<bool, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        Ok(self.stock_count_for_def(pool, def_ref) > 0)
    }

    /// Base definition value (`+0x4C`) for an item sold by this shop UI.
    pub fn base_value(&self, db: &ItemDatabase, object_id: &str) -> Result<i32, InventoryError> {
        Ok(db.resolve(object_id)?.value)
    }

    /// Raw factor pair `(shop+0x24, shop+0x28)`.
    ///
    /// The first value is used by the sell-to-shop formula and the second by
    /// the buy-from-shop and repair formulas.
    pub fn price_factors(&self) -> (f32, f32) {
        (self.buy_factor, self.sell_factor)
    }

    /// True when this shop is `CRUC_SHOP` and repairs are free
    /// (`DAT_01e466b4 != 0`).
    pub fn free_repair(&self) -> bool {
        self.id.eq_ignore_ascii_case(CRUC_SHOP_ID)
    }

    /// Sell-to-shop price (`FUN_0063cfe4`, factor `shop+0x24`).
    ///
    /// - `D == 0`: `P = V * F`.
    /// - Else: `P = floor(V / 2) * (floor(d / D) + 1.0) * F`.
    /// - `F == 0` yields `0`; otherwise `P < 1.0` clamps to `1.0`.
    /// - Result is `trunc(P)`.
    pub fn sell_price(
        &self,
        db: &ItemDatabase,
        instance: &ItemInstance,
    ) -> Result<i32, InventoryError> {
        let def = db.require(instance.def_ref)?;
        let value = f64::from(def.value);
        let factor_f32 = self.buy_factor; // offset +0x24
        let factor = f64::from(factor_f32);
        let price = if def.durability == 0 {
            value * factor
        } else {
            let base = f64::from(def.durability);
            let current = f64::from(instance.durability);
            let half = (value / 2.0).floor();
            let durability_multiplier = (current / base).floor() + 1.0;
            half * durability_multiplier * factor
        };
        Ok(trunc_price(clamp_price(price, Some(factor_f32))))
    }

    /// Sell-to-shop price for a pool item.
    pub fn sell_price_for_item(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        item: ItemId,
    ) -> Result<i32, InventoryError> {
        let instance = pool.get_active(item)?;
        self.sell_price(db, instance)
    }

    /// Buy-from-shop price (`FUN_0063e910` modes 2 and 7, factor `shop+0x28`).
    ///
    /// `P = V * F`; `F == 0` yields `0`; otherwise `P < 1.0` clamps to `1.0`;
    /// result is `trunc(P)`.
    pub fn buy_price_for_def(
        &self,
        db: &ItemDatabase,
        def_ref: DefRef,
    ) -> Result<i32, InventoryError> {
        let def = db.require(def_ref)?;
        let factor_f32 = self.sell_factor; // offset +0x28
        let price = f64::from(def.value) * f64::from(factor_f32);
        Ok(trunc_price(clamp_price(price, Some(factor_f32))))
    }

    /// Buy-from-shop price by object ID.
    pub fn buy_price(&self, db: &ItemDatabase, object_id: &str) -> Result<i32, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        self.buy_price_for_def(db, def_ref)
    }

    /// Repair price (`FUN_0063e910` modes 4 and `0xd`, factor `shop+0x28`).
    ///
    /// `P = V * 0.5 * F * ((D - d) / D)`; clamp `P < 1.0` to `1.0`.
    /// `CRUC_SHOP` (`free_repair`) returns `0`. A zero factor also returns `0`.
    pub fn repair_price(
        &self,
        db: &ItemDatabase,
        instance: &ItemInstance,
    ) -> Result<i32, InventoryError> {
        let def = db.require(instance.def_ref)?;
        if self.free_repair() {
            return Ok(0);
        }
        let factor_f32 = self.sell_factor; // offset +0x28
        let base = f64::from(def.durability);
        if def.durability <= 0 {
            return Ok(0);
        }
        let current = f64::from(instance.durability);
        let missing = (base - current) / base;
        let price =
            f64::from(def.value) * SHOP_REPAIR_PRICE_FACTOR * f64::from(factor_f32) * missing;
        Ok(trunc_price(clamp_price(price, Some(factor_f32))))
    }

    /// Repair price for a pool item.
    pub fn repair_price_for_item(
        &self,
        pool: &ItemPool,
        db: &ItemDatabase,
        item: ItemId,
    ) -> Result<i32, InventoryError> {
        let instance = pool.get_active(item)?;
        self.repair_price(db, instance)
    }

    /// Identify price (`FUN_0063e910` mode 3).
    ///
    /// Non-containers cost `V * 0.05`, clamped to at least `1.0`; containers
    /// and backpacks are excluded and return `0`.
    pub fn identify_price(
        &self,
        db: &ItemDatabase,
        def_ref: DefRef,
    ) -> Result<i32, InventoryError> {
        let def = db.require(def_ref)?;
        if def.is_container() {
            return Ok(0);
        }
        let price = f64::from(def.value) * SHOP_IDENTIFY_PRICE_FACTOR;
        let clamped = if price < 1.0 { 1.0 } else { price };
        Ok(trunc_price(clamped))
    }

    /// Identify price by object ID.
    pub fn identify_price_for_id(
        &self,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<i32, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        self.identify_price(db, def_ref)
    }
}
