//! Internal mutable state containers for the session.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::inventory::{CharacterInventory, Shop};
use crate::script::ScriptCursor;
use crate::script::parser::{Expr, Script, Statement};

/// One character inventory entry owned by the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InventoryCharacter {
    pub name: String,
    pub inventory: CharacterInventory,
}

/// Character inventories and shops shared by the inventory command host.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SessionInventoryState {
    pub characters: Vec<InventoryCharacter>,
    pub shops: Vec<Shop>,
}

impl SessionInventoryState {
    pub fn clear_characters(&mut self) {
        self.characters.clear();
    }

    pub fn find_index(&self, name: &str) -> Option<usize> {
        self.characters
            .iter()
            .position(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    pub fn find(&self, name: &str) -> Option<&CharacterInventory> {
        self.find_index(name)
            .map(|index| &self.characters[index].inventory)
    }

    pub fn find_mut(&mut self, name: &str) -> Option<&mut CharacterInventory> {
        let index = self.find_index(name)?;
        Some(&mut self.characters[index].inventory)
    }

    pub fn player_index(&self) -> Option<usize> {
        self.find_index("P")
    }

    /// Insert or replace an entry for `name`.
    pub fn insert(&mut self, name: &str, inventory: CharacterInventory) -> usize {
        if let Some(index) = self.find_index(name) {
            self.characters[index].name = name.to_owned();
            self.characters[index].inventory = inventory;
            return index;
        }
        let index = self.characters.len();
        self.characters.push(InventoryCharacter {
            name: name.to_owned(),
            inventory,
        });
        index
    }

    pub fn remove(&mut self, name: &str) -> Option<InventoryCharacter> {
        let index = self.find_index(name)?;
        Some(self.characters.remove(index))
    }

    pub fn shop_index(&self, name: &str) -> Option<usize> {
        self.shops
            .iter()
            .position(|shop| shop.id.eq_ignore_ascii_case(name))
    }

    pub fn shop(&self, name: &str) -> Option<&Shop> {
        self.shop_index(name).map(|index| &self.shops[index])
    }

    pub fn shop_mut(&mut self, name: &str) -> Option<&mut Shop> {
        let index = self.shop_index(name)?;
        Some(&mut self.shops[index])
    }

    pub fn ensure_shop(&mut self, name: &str) -> usize {
        if let Some(index) = self.shop_index(name) {
            return index;
        }
        let index = self.shops.len();
        self.shops.push(Shop::new(name));
        index
    }
}

/// One parsed script loaded by the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedScript {
    /// File name, for example `eriv.s`.
    pub file_name: String,
    /// Absolute or root-relative source path.
    pub path: PathBuf,
    /// Parsed syntax tree.
    pub script: Script,
}

/// Deduplicated VIG block used by the session tick poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VigBlock {
    pub name: String,
    pub condition: Expr,
    pub body: Vec<Statement>,
    pub script_file: String,
    pub line: usize,
}

/// A suspended script computation waiting for dialogue or timer progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingScriptJob {
    pub cursor: ScriptCursor,
    pub script_file: String,
    pub block: String,
}

/// Blocking command outcome currently owning the script cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PendingWait {
    Speech,
    Choice,
    Character {
        char_id: String,
        timeout_ticks: Option<u64>,
    },
    #[allow(dead_code)]
    Ticks {
        remaining: u64,
    },
    /// `Wait <n>` resolved through the session clock (`n * 0.0015` seconds).
    Clock {
        deadline_ms: u64,
    },
    /// `UUFade` waits for the active fade transition to finish.
    Fade,
    /// `UUCameraComplete` waits for the active camera move to finish.
    Camera,
    /// `UUDoorStill <door>` waits while the door is in state 4, 8, or 16.
    DoorStill {
        door: String,
    },
}

/// Recorded hook counters for AI, combat, quest-log, and presentation
/// commands accepted before their owning modules are wired into the session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ScriptHookState {
    pub macro_entries: u64,
    pub hex_stones: u64,
    pub hex_compass_entries: u64,
    pub quest_log_entries: u64,
    pub filters: Vec<(String, String)>,
    pub controls: u64,
    pub deferred_waits: u64,
    pub misc_commands: u64,
    pub charsets: BTreeMap<String, String>,
}
