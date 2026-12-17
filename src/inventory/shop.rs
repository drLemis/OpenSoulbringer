//! Shop stock records and script stock helpers.
//!
//! Verified shop record fields (`0xFD8` bytes at `0x200F548`):
//!
//! - `+0x00 char[32]`: shop ID.
//! - `+0x20 u16`: `0x7FFF` or `0x00FF` in the retail save (role open).
//! - `+0x22 u16`: 3, 7, 0x13, 0x1B in the retail save (role open).
//! - `+0x24 f32`: constant `0.6666667` in retail data.
//! - `+0x28 f32`: constant `1.0`.
//! - `+0x2C`: up to 1000 pool item pointers (saved as pool indices).
//! - `+0xFCC i32`: stock item count.
//!
//! `Stock` always creates a new pool instance named `"err"` with stack count
//! `+0x4A = n` and identified bit `0x02`. It does not merge with existing stock.
//! `DelStock` removes one matching stock entry in first-match order.
//!
//! The exact buy/sell price formula lives in untraced UI code. These helpers
//! expose the verified definition value and raw shop factors and do not invent
//! a pricing equation.

use crate::inventory::error::InventoryError;
use crate::inventory::item::{ItemId, ItemPool};
use crate::inventory::obj::{DefRef, ItemDatabase};

/// Maximum stock entries in a shop record (`+0x2C` pointer[1000]).
pub const SHOP_STOCK_CAPACITY: usize = 1000;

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
    /// This is verified item data; the final UI price formula is still open.
    pub fn base_value(&self, db: &ItemDatabase, object_id: &str) -> Result<i32, InventoryError> {
        Ok(db.resolve(object_id)?.value)
    }

    /// Raw buy/sell factor pair (`+0x24`, `+0x28`) for callers implementing
    /// the open price formula.
    pub fn price_factors(&self) -> (f32, f32) {
        (self.buy_factor, self.sell_factor)
    }
}
