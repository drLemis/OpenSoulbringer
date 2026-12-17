//! Error type shared by the inventory, item definition, equipment, shop, and
//! script-command APIs.

use std::fmt;

use crate::inventory::item::ItemId;

/// Error returned by inventory and item data operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    /// A data file could not be read.
    Io { path: String, message: String },
    /// A data file is malformed.
    Parse {
        path: String,
        line: usize,
        message: String,
    },
    /// No item definition has the requested object ID.
    UnknownDefinition { id: String },
    /// A `(bucket, index)` definition reference does not exist.
    UnknownDefRef { bucket: u8, index: u16 },
    /// `obj.dat` contains a type outside the supported active buckets 1, 5, 6.
    UnsupportedItemType { line: usize, item_type: u8 },
    /// Two definitions use the same case-insensitive object ID.
    DuplicateDefinition { id: String, line: usize },
    /// A pool slot index does not exist.
    UnknownItem { item: ItemId },
    /// A pool slot exists but has its deleted marker (`+0x10 = 0xFF`).
    DeletedItem { item: ItemId },
    /// No free slot is available in a container.
    InventoryFull { capacity: usize },
    /// A slot index is outside the container capacity.
    BadSlot { slot: usize, capacity: usize },
    /// A slot exists but is empty.
    EmptySlot { slot: usize },
    /// The item is not in the requested inventory/container.
    ItemNotInInventory { item: ItemId },
    /// A split request is outside `1..stack_count`.
    InvalidSplit { requested: u16, stack_count: u16 },
    /// The definition has no armor/accessory slot mapping.
    NotEquippable { id: String, body_slot: u8 },
    /// An equipment slot index is outside `0..19`.
    InvalidEquipmentSlot { slot: usize },
    /// The referenced item has no child container capacity.
    NotAContainer { item: ItemId },
    /// A named backpack/world container was not found.
    ContainerNotFound {
        container_id: String,
        container_name: String,
    },
    /// A script character name did not resolve.
    UnknownCharacter { name: String },
    /// A script shop ID did not resolve.
    UnknownShop { name: String },
    /// A shop stock array is at its 1000-entry save limit.
    ShopStockFull { capacity: usize },
    /// A script command had the wrong argument form or unparsable value.
    InvalidArgument { command: String, message: String },
    /// A script command is valid globally but not implemented by this module.
    UnsupportedCommand { command: String },
    /// A script predicate is not handled by this module or is malformed.
    UnsupportedPredicate { predicate: String },
    /// A caller supplied an item in a state that cannot satisfy the operation.
    ItemState { message: String },
}

impl InventoryError {
    pub(crate) fn io(path: impl AsRef<std::path::Path>, error: &std::io::Error) -> Self {
        Self::Io {
            path: path.as_ref().display().to_string(),
            message: error.to_string(),
        }
    }

    pub(crate) fn parse(path: impl Into<String>, line: usize, message: impl Into<String>) -> Self {
        Self::Parse {
            path: path.into(),
            line,
            message: message.into(),
        }
    }

    pub(crate) fn arg(command: impl Into<String>, message: impl Into<String>) -> Self {
        Self::InvalidArgument {
            command: command.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for InventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{path}: {message}"),
            Self::Parse {
                path,
                line,
                message,
            } => write!(f, "{path}:{line}: {message}"),
            Self::UnknownDefinition { id } => write!(f, "unknown item definition: {id}"),
            Self::UnknownDefRef { bucket, index } => {
                write!(f, "unknown item definition reference ({bucket}, {index})")
            }
            Self::UnsupportedItemType { line, item_type } => {
                write!(f, "line {line}: unsupported item type {item_type}")
            }
            Self::DuplicateDefinition { id, line } => {
                write!(f, "line {line}: duplicate item definition {id}")
            }
            Self::UnknownItem { item } => write!(f, "unknown item pool slot {}", item.0),
            Self::DeletedItem { item } => write!(f, "item pool slot {} is deleted", item.0),
            Self::InventoryFull { capacity } => {
                write!(f, "inventory is full (capacity {capacity})")
            }
            Self::BadSlot { slot, capacity } => {
                write!(f, "slot {slot} is outside capacity {capacity}")
            }
            Self::EmptySlot { slot } => write!(f, "slot {slot} is empty"),
            Self::ItemNotInInventory { item } => {
                write!(f, "item {} is not in the container", item.0)
            }
            Self::InvalidSplit {
                requested,
                stack_count,
            } => write!(f, "cannot split {requested} from a stack of {stack_count}"),
            Self::NotEquippable { id, body_slot } => {
                write!(
                    f,
                    "item {id} with body slot {body_slot} is not armor/accessory equipment"
                )
            }
            Self::InvalidEquipmentSlot { slot } => {
                write!(f, "invalid equipment slot {slot}")
            }
            Self::NotAContainer { item } => {
                write!(f, "item {} is not a container", item.0)
            }
            Self::ContainerNotFound {
                container_id,
                container_name,
            } => write!(f, "container not found: {container_id} ({container_name})"),
            Self::UnknownCharacter { name } => write!(f, "unknown character: {name}"),
            Self::UnknownShop { name } => write!(f, "unknown shop: {name}"),
            Self::ShopStockFull { capacity } => {
                write!(f, "shop stock is full (capacity {capacity})")
            }
            Self::InvalidArgument { command, message } => {
                write!(f, "{command}: {message}")
            }
            Self::UnsupportedCommand { command } => {
                write!(f, "unsupported inventory command: {command}")
            }
            Self::UnsupportedPredicate { predicate } => {
                write!(f, "unsupported inventory predicate: {predicate}")
            }
            Self::ItemState { message } => write!(f, "invalid item state: {message}"),
        }
    }
}

impl std::error::Error for InventoryError {}
