//! View-only inventory sorting, filtering, and verified-field tooltip data.
//!
//! Every helper in this module reads [`InventorySnapshot`] / [`ItemSnapshot`]
//! values and [`ItemDatabase`] definitions. Nothing mutates authoritative
//! inventory slots, item pool records, script state, or save bytes.

use crate::config::{InventorySort, QolSection};
use crate::inventory::{
    InventorySnapshot, ItemCategory, ItemDatabase, ItemId, ItemPoolSnapshot, ItemSnapshot,
};
use crate::renderer::Rect;
use crate::session::{CharacterInventorySnapshot, EquipmentSnapshot};

/// Visible inventory rows in the windowed overlay.
pub const INVENTORY_VIEW_ROWS: usize = 14;

/// Sort keys supported by the inventory view. The configuration enum exposes
/// `original`, `name`, and `category`; `stack_count` and `value` are available
/// to callers and tests over the same snapshot view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InventorySortKey {
    Original,
    Name,
    Category,
    StackCount,
    Value,
}

impl Default for InventorySortKey {
    fn default() -> Self {
        Self::Original
    }
}

impl InventorySortKey {
    /// Map the `[qol] inventory_sort` value to a view sort key.
    pub fn from_config(sort: InventorySort) -> Self {
        match sort {
            InventorySort::Original => Self::Original,
            InventorySort::Name => Self::Name,
            InventorySort::Category => Self::Category,
        }
    }

    /// Stable lowercase name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Name => "name",
            Self::Category => "category",
            Self::StackCount => "count",
            Self::Value => "value",
        }
    }
}

/// View-only filter. Disabled by default so the default view is the original
/// slot order containing every occupied slot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InventoryFilter {
    /// Apply the query/category predicate.
    pub enabled: bool,
    /// Case-insensitive match against display name, object id, or instance name.
    pub query: Option<String>,
    /// Restrict entries to one item category.
    pub category: Option<ItemCategory>,
}

impl InventoryFilter {
    fn matches(&self, entry: &InventoryViewEntry) -> bool {
        if !self.enabled {
            return true;
        }
        if let Some(category) = self.category {
            if entry.category != Some(category) {
                return false;
            }
        }
        if let Some(query) = self.query.as_deref() {
            let query = query.trim().to_ascii_lowercase();
            if !query.is_empty() {
                let matches_name = entry.display_name.to_ascii_lowercase().contains(&query)
                    || entry.item.object_id.to_ascii_lowercase().contains(&query)
                    || entry.item.name.to_ascii_lowercase().contains(&query);
                if !matches_name {
                    return false;
                }
            }
        }
        true
    }
}

/// One occupied backpack slot projected for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryViewEntry {
    /// Original authoritative slot index (0-based).
    pub slot_index: usize,
    /// Snapshot of the item in that slot.
    pub item: ItemSnapshot,
    /// Verified category from the item definition, when resolved.
    pub category: Option<ItemCategory>,
    /// Display name key/fallback used for sorting and labels.
    pub display_name: String,
    /// Verified base value from the definition, when resolved.
    pub value: Option<i32>,
    /// Verified weight from the definition, when resolved.
    pub weight: Option<i32>,
}

/// Options consumed by [`build_inventory_view`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InventoryViewOptions {
    /// View sort key.
    pub sort: InventorySortKey,
    /// View filter.
    pub filter: InventoryFilter,
}

impl InventoryViewOptions {
    /// Build options from the resolved `[qol]` section. Defaults produce the
    /// original slot order with no filter.
    pub fn from_qol(qol: &QolSection) -> Self {
        Self {
            sort: InventorySortKey::from_config(qol.inventory_sort),
            filter: InventoryFilter {
                enabled: qol.inventory_filter,
                query: None,
                category: None,
            },
        }
    }
}

/// Sorted/filtered view of one inventory container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryListView {
    /// Original container capacity.
    pub capacity: usize,
    /// Entries in view order. Each entry keeps its original `slot_index`.
    pub entries: Vec<InventoryViewEntry>,
}

/// Build a view-only list from an inventory snapshot.
pub fn build_inventory_view(
    snapshot: &InventorySnapshot,
    db: &ItemDatabase,
    options: &InventoryViewOptions,
) -> InventoryListView {
    let mut entries = Vec::new();
    for (slot_index, slot) in snapshot.slots.iter().enumerate() {
        let Some(item) = slot else {
            continue;
        };
        let def = db.get(item.def_ref);
        let display_name = def
            .map(|def| def.identified_name_key.trim())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| item.object_id.clone());
        let entry = InventoryViewEntry {
            slot_index,
            item: item.clone(),
            category: def.map(|def| def.category),
            display_name,
            value: def.map(|def| def.value),
            weight: def.map(|def| def.weight),
        };
        if options.filter.matches(&entry) {
            entries.push(entry);
        }
    }
    sort_inventory_entries(&mut entries, options.sort);
    InventoryListView {
        capacity: snapshot.capacity,
        entries,
    }
}

fn category_rank(category: Option<ItemCategory>) -> u8 {
    match category {
        Some(ItemCategory::General) => 0,
        Some(ItemCategory::Weapon) => 1,
        Some(ItemCategory::Armor) => 2,
        None => 3,
    }
}

/// Sort view entries in place. Sorting is stable with `slot_index` as the
/// tie-breaker so equal keys keep deterministic original order.
pub fn sort_inventory_entries(entries: &mut [InventoryViewEntry], sort: InventorySortKey) {
    match sort {
        InventorySortKey::Original => entries.sort_by_key(|entry| entry.slot_index),
        InventorySortKey::Name => entries.sort_by(|left, right| {
            left.display_name
                .to_ascii_lowercase()
                .cmp(&right.display_name.to_ascii_lowercase())
                .then_with(|| left.item.object_id.cmp(&right.item.object_id))
                .then_with(|| left.slot_index.cmp(&right.slot_index))
        }),
        InventorySortKey::Category => entries.sort_by(|left, right| {
            category_rank(left.category)
                .cmp(&category_rank(right.category))
                .then_with(|| {
                    left.display_name
                        .to_ascii_lowercase()
                        .cmp(&right.display_name.to_ascii_lowercase())
                })
                .then_with(|| left.slot_index.cmp(&right.slot_index))
        }),
        InventorySortKey::StackCount => entries.sort_by(|left, right| {
            right
                .item
                .stack_count
                .cmp(&left.item.stack_count)
                .then_with(|| left.slot_index.cmp(&right.slot_index))
        }),
        InventorySortKey::Value => entries.sort_by(|left, right| {
            right
                .value
                .unwrap_or(i32::MIN)
                .cmp(&left.value.unwrap_or(i32::MIN))
                .then_with(|| left.display_name.cmp(&right.display_name))
                .then_with(|| left.slot_index.cmp(&right.slot_index))
        }),
    }
}

/// Verified item comparison fields (item minus equipped item).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemComparison {
    /// Equipped item snapshot used as the comparison baseline.
    pub equipped: ItemSnapshot,
    /// `item.durability - equipped.durability`.
    pub durability_delta: i32,
    /// `item_def.armor_rating - equipped_def.armor_rating` when both resolve.
    pub armor_rating_delta: Option<i32>,
    /// `item_def.weight - equipped_def.weight` when both resolve.
    pub weight_delta: Option<i32>,
    /// `item_def.value - equipped_def.value` when both resolve.
    pub value_delta: Option<i32>,
}

/// Tooltip view data built only from verified snapshot and definition fields.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemTooltipData {
    pub pool_index: Option<u32>,
    pub object_id: String,
    pub identified_name_key: String,
    pub unidentified_name_key: String,
    pub icon: String,
    pub category: Option<ItemCategory>,
    pub weight: Option<i32>,
    pub value: Option<i32>,
    pub durability: u16,
    pub armor_rating: Option<i32>,
    pub armor_coeff: Option<[f32; 3]>,
    pub stack_count: u16,
    pub charges: u16,
    pub examined: bool,
    pub equipped: bool,
    pub comparison: Option<ItemComparison>,
}

impl ItemTooltipData {
    /// Deterministic lines for the tooltip overlay. Only verified fields are
    /// shown; no derived price or effect formulas are included.
    pub fn lines(&self) -> Vec<String> {
        let name = if !self.identified_name_key.trim().is_empty() {
            &self.identified_name_key
        } else {
            &self.object_id
        };
        let mut lines = vec![name.clone()];
        if self.equipped {
            lines.push("equipped".to_owned());
        }
        if !self.icon.trim().is_empty() {
            lines.push(format!("icon: {}", self.icon));
        }
        if let Some(category) = self.category {
            lines.push(format!("category: {}", category.label()));
        }
        if let Some(weight) = self.weight {
            lines.push(format!("weight: {weight}"));
        }
        if let Some(value) = self.value {
            lines.push(format!("value: {value}"));
        }
        lines.push(format!("durability: {}", self.durability));
        if self.examined {
            lines.push("examined: yes".to_owned());
        }
        if let Some(rating) = self.armor_rating {
            lines.push(format!("armor rating: {rating}"));
        }
        if self.stack_count > 1 {
            lines.push(format!("stack: {}", self.stack_count));
        }
        if self.charges > 0 {
            lines.push(format!("charges: {}", self.charges));
        }
        if let Some(comparison) = &self.comparison {
            lines.push(format!(
                "vs equipped durability: {:+}",
                comparison.durability_delta
            ));
            if let Some(delta) = comparison.armor_rating_delta {
                lines.push(format!("vs equipped armor: {:+}", delta));
            }
            if let Some(delta) = comparison.weight_delta {
                lines.push(format!("vs equipped weight: {:+}", delta));
            }
            if let Some(delta) = comparison.value_delta {
                lines.push(format!("vs equipped value: {:+}", delta));
            }
        }
        lines
    }
}

/// Build tooltip data for one item snapshot, optionally comparing it with an
/// equipped item snapshot.
pub fn build_item_tooltip(
    item: &ItemSnapshot,
    db: &ItemDatabase,
    equipped: Option<&ItemSnapshot>,
) -> ItemTooltipData {
    let def = db.get(item.def_ref);
    let comparison = equipped.map(|equipped| {
        let equipped_def = db.get(equipped.def_ref);
        ItemComparison {
            equipped: equipped.clone(),
            durability_delta: i32::from(item.durability) - i32::from(equipped.durability),
            armor_rating_delta: def
                .zip(equipped_def)
                .map(|(item_def, equipped_def)| item_def.armor_rating - equipped_def.armor_rating),
            weight_delta: def
                .zip(equipped_def)
                .map(|(item_def, equipped_def)| item_def.weight - equipped_def.weight),
            value_delta: def
                .zip(equipped_def)
                .map(|(item_def, equipped_def)| item_def.value - equipped_def.value),
        }
    });
    ItemTooltipData {
        pool_index: item.pool_index,
        object_id: item.object_id.clone(),
        identified_name_key: def
            .map(|def| def.identified_name_key.clone())
            .unwrap_or_default(),
        unidentified_name_key: def
            .map(|def| def.unidentified_name_key.clone())
            .unwrap_or_default(),
        icon: def.map(|def| def.icon.clone()).unwrap_or_default(),
        category: def.map(|def| def.category),
        weight: def.map(|def| def.weight),
        value: def.map(|def| def.value),
        durability: item.durability,
        armor_rating: def.map(|def| def.armor_rating),
        armor_coeff: def.map(|def| def.armor_coeff),
        stack_count: item.stack_count,
        charges: item.charges,
        examined: item.examined,
        equipped: false,
        comparison,
    }
}

fn pool_item(pool: &ItemPoolSnapshot, id: ItemId) -> Option<&ItemSnapshot> {
    pool.slots.get(id.index() as usize)?.as_ref()
}

fn equipped_ids(equipment: &EquipmentSnapshot) -> Vec<ItemId> {
    let mut ids = Vec::new();
    ids.extend(equipment.slots.iter().flatten().copied());
    ids.extend(
        [
            equipment.held,
            equipment.equipped_mirror,
            equipment.left_hand,
        ]
        .into_iter()
        .flatten(),
    );
    ids
}

/// Find the equipped item that should be compared with `item`: same category,
/// and for armor the same body slot class. Held/mirror/left-hand entries are
/// considered after the 19 equipment slots. The viewed item itself is skipped.
pub fn equipped_comparison_target<'a>(
    item: &ItemSnapshot,
    character: &CharacterInventorySnapshot,
    pool: &'a ItemPoolSnapshot,
    db: &ItemDatabase,
) -> Option<&'a ItemSnapshot> {
    let def = db.get(item.def_ref)?;
    for id in equipped_ids(&character.equipment) {
        if item.pool_index == Some(id.index()) {
            continue;
        }
        let Some(candidate) = pool_item(pool, id) else {
            continue;
        };
        let Some(candidate_def) = db.get(candidate.def_ref) else {
            continue;
        };
        if candidate_def.category != def.category {
            continue;
        }
        if def.category == ItemCategory::Armor && candidate_def.body_slot != def.body_slot {
            continue;
        }
        return Some(candidate);
    }
    None
}

/// Build tooltip data for an item in a character's inventory view, comparing
/// it with the matching equipped item when one exists.
pub fn item_tooltip_for_character(
    item: &ItemSnapshot,
    character: &CharacterInventorySnapshot,
    pool: &ItemPoolSnapshot,
    db: &ItemDatabase,
) -> ItemTooltipData {
    let equipped = equipped_comparison_target(item, character, pool, db);
    let mut tooltip = build_item_tooltip(item, db, equipped);
    tooltip.equipped = item.pool_index.is_some_and(|pool_index| {
        equipped_ids(&character.equipment)
            .iter()
            .any(|id| id.index() == pool_index)
    });
    tooltip
}

/// True when an item instance is referenced by the character's equipment
/// slots or held/drawn/left-hand pointers.
pub fn character_has_equipped(
    character: &CharacterInventorySnapshot,
    pool_index: Option<u32>,
) -> bool {
    pool_index.is_some_and(|pool_index| {
        equipped_ids(&character.equipment)
            .iter()
            .any(|id| id.index() == pool_index)
    })
}

/// Deterministic one-line row label for the windowed inventory overlay.
pub fn inventory_row_label(entry: &InventoryViewEntry) -> String {
    let value = entry
        .value
        .map(|value| format!(" ({value})"))
        .unwrap_or_default();
    format!(
        "#{:02} {} x{}{}",
        entry.slot_index + 1,
        entry.display_name,
        entry.item.stack_count,
        value
    )
}

/// Display name for an item snapshot: verified identified name key from the
/// definition, falling back to the object id. No localization or derived
/// stats are applied here.
pub fn item_display_name(item: &ItemSnapshot, db: &ItemDatabase) -> String {
    db.get(item.def_ref)
        .map(|def| def.identified_name_key.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| item.object_id.clone())
}

/// Deterministic one-line labels for a character's equipped items (held item,
/// left hand, equipped mirror, and the 19 equipment slots). The entries are
/// read from the snapshot only; missing pool slots are skipped.
pub fn equipped_item_lines(
    character: &CharacterInventorySnapshot,
    pool: &ItemPoolSnapshot,
    db: &ItemDatabase,
) -> Vec<String> {
    let mut entries: Vec<(String, ItemId)> = Vec::new();
    let equipment = &character.equipment;
    if let Some(id) = equipment.held {
        entries.push(("held".to_owned(), id));
    }
    if let Some(id) = equipment.left_hand {
        entries.push(("left hand".to_owned(), id));
    }
    if let Some(id) = equipment.equipped_mirror {
        if equipment.held != Some(id) {
            entries.push(("mirror".to_owned(), id));
        }
    }
    for (index, slot) in equipment.slots.iter().enumerate() {
        if let Some(id) = slot {
            entries.push((format!("slot {}", index + 1), *id));
        }
    }
    let mut lines = Vec::new();
    for (label, id) in entries {
        let Some(item) = pool
            .slots
            .get(id.index() as usize)
            .and_then(|slot| slot.as_ref())
        else {
            continue;
        };
        lines.push(format!("{label}: {}", item_display_name(item, db)));
    }
    if lines.is_empty() {
        lines.push("(nothing equipped)".to_owned());
    }
    lines
}

/// Panel rectangle for the windowed inventory overlay.
pub fn inventory_panel_rect() -> Rect {
    Rect::new(40.0, 40.0, 560.0, 400.0)
}

/// Row rectangle for a visible inventory entry.
pub fn inventory_row_rect(index: usize) -> Rect {
    Rect::new(56.0, 84.0 + index as f32 * 21.0, 300.0, 20.0)
}

/// Tooltip rectangle beside the inventory list.
pub fn inventory_tooltip_rect() -> Rect {
    Rect::new(372.0, 84.0, 212.0, 280.0)
}

/// Label for the current view-only filter category.
pub fn inventory_filter_label(category: Option<ItemCategory>) -> &'static str {
    match category {
        Some(ItemCategory::General) => "general",
        Some(ItemCategory::Weapon) => "weapon",
        Some(ItemCategory::Armor) => "armor",
        None => "all",
    }
}
