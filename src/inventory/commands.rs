//! Script-facing inventory commands, predicates, and a small host adapter.
//!
//! The processor is deliberately independent of `crate::entity` and
//! `crate::session`. Implement `CommandHost` to connect character backpacks,
//! world containers/items, shops, and map tags to the engine state.

use crate::inventory::error::InventoryError;
use crate::inventory::gold;
use crate::inventory::inventory::{CharacterInventory, put_children, take_children};
use crate::inventory::item::{ItemId, ItemPool, is_item_examined};
use crate::inventory::obj::ItemDatabase;
use crate::inventory::shop::Shop;

/// Split a script statement into whitespace tokens, honoring double-quoted
/// strings (e.g. `AwardOb P item "Magic Vambrace"`). Quotes are removed.
pub fn tokenize_command_line(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quote = false;
    let mut quote_char = '"';
    while let Some(ch) = chars.next() {
        if in_quote {
            if ch == quote_char {
                in_quote = false;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Result of a handled script command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandOutcome {
    Award {
        character: usize,
        item: Option<ItemId>,
        awarded_count: u32,
        gold_gained: u32,
        merged: bool,
    },
    ContainerAward {
        container: ItemId,
        item: ItemId,
        stack_count: u16,
    },
    GoldChanged {
        character: usize,
        old: u32,
        new: u32,
    },
    Deleted {
        removed_items: usize,
        units: u32,
        remaining: u32,
    },
    WorldDeleted {
        count: usize,
    },
    Held {
        character: usize,
        item: Option<ItemId>,
    },
    LeftHand {
        character: usize,
        item: Option<ItemId>,
    },
    Loose {
        character: usize,
        item: ItemId,
    },
    Identified {
        count: usize,
    },
    Damaged {
        item: ItemId,
        durability: u16,
    },
    Stocked {
        shop: String,
        item: ItemId,
    },
    Restocked {
        shop: String,
        item: Option<ItemId>,
    },
    DelStocked {
        shop: String,
        removed: Option<ItemId>,
    },
    NoOp {
        reason: String,
    },
}

/// Engine hook required by script commands and predicates.
pub trait CommandHost {
    fn current_map_tag(&self) -> &str;
    fn find_character(&self, name: &str) -> Option<usize>;
    fn character(&self, index: usize) -> Option<&CharacterInventory>;
    fn character_mut(&mut self, index: usize) -> Option<&mut CharacterInventory>;
    fn player_index(&self) -> Option<usize>;
    fn is_player(&self, index: usize) -> bool;
    /// Hook for granting a freshly created item to the world.
    fn grant_world_item(&mut self, pool: &mut ItemPool, item: ItemId)
    -> Result<(), InventoryError>;
    fn delete_world_items_with_id(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<usize, InventoryError>;
    fn drop_item_to_world(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        item: ItemId,
    ) -> Result<(), InventoryError>;
    fn find_world_container(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        container_id: &str,
        container_name: &str,
    ) -> Result<Option<ItemId>, InventoryError>;
    fn identify_world_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        map_tag: &str,
    ) -> Result<usize, InventoryError>;
    fn shop(&self, name: &str) -> Option<&Shop>;
    fn shop_mut(&mut self, name: &str) -> Option<&mut Shop>;
}

/// One in-memory character record used by `MemoryHost`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryCharacter {
    pub name: String,
    pub inventory: CharacterInventory,
}

/// Simple owned host implementation for tests and standalone sessions.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryHost {
    pub current_map: String,
    pub characters: Vec<MemoryCharacter>,
    pub player: Option<usize>,
    pub world_items: Vec<ItemId>,
    pub shops: Vec<Shop>,
}

impl MemoryHost {
    pub fn new(current_map: impl Into<String>) -> Self {
        Self {
            current_map: current_map.into(),
            characters: Vec::new(),
            player: None,
            world_items: Vec::new(),
            shops: Vec::new(),
        }
    }

    /// Add a character; name lookup is case-insensitive. The first character
    /// named `P` becomes the player index automatically.
    pub fn add_character(&mut self, name: impl Into<String>) -> usize {
        let name = name.into();
        let index = self.characters.len();
        if self.player.is_none() && name.eq_ignore_ascii_case("P") {
            self.player = Some(index);
        }
        self.characters.push(MemoryCharacter {
            name,
            inventory: CharacterInventory::new(),
        });
        index
    }

    pub fn set_player(&mut self, index: usize) {
        self.player = Some(index);
    }

    pub fn add_shop(&mut self, id: impl Into<String>) -> usize {
        let index = self.shops.len();
        self.shops.push(Shop::new(id));
        index
    }

    pub fn add_world_item(&mut self, item: ItemId) {
        self.world_items.push(item);
    }

    fn character_index(&self, name: &str) -> Option<usize> {
        self.characters
            .iter()
            .position(|character| character.name.eq_ignore_ascii_case(name))
    }
}

impl CommandHost for MemoryHost {
    fn current_map_tag(&self) -> &str {
        &self.current_map
    }

    fn find_character(&self, name: &str) -> Option<usize> {
        self.character_index(name)
    }

    fn character(&self, index: usize) -> Option<&CharacterInventory> {
        self.characters.get(index).map(|entry| &entry.inventory)
    }

    fn character_mut(&mut self, index: usize) -> Option<&mut CharacterInventory> {
        self.characters
            .get_mut(index)
            .map(|entry| &mut entry.inventory)
    }

    fn player_index(&self) -> Option<usize> {
        self.player
    }

    fn is_player(&self, index: usize) -> bool {
        self.player == Some(index)
    }

    fn grant_world_item(
        &mut self,
        pool: &mut ItemPool,
        item: ItemId,
    ) -> Result<(), InventoryError> {
        let map_tag = self.current_map.clone();
        let instance = pool.get_mut(item)?;
        if instance.tag == "new" || instance.tag.is_empty() {
            instance.tag = map_tag;
        }
        self.world_items.push(item);
        Ok(())
    }

    fn delete_world_items_with_id(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<usize, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let mut kept = Vec::with_capacity(self.world_items.len());
        let mut deleted = 0usize;
        for item_id in std::mem::take(&mut self.world_items) {
            let matches = pool
                .get_active(item_id)
                .map(|instance| instance.def_ref == def_ref)
                .unwrap_or(false);
            if matches {
                let instance = pool.get_mut(item_id)?;
                instance.name = "Someone".to_owned();
                instance.mark_deleted();
                instance.clear_cell_link();
                deleted += 1;
            } else {
                kept.push(item_id);
            }
        }
        self.world_items = kept;
        Ok(deleted)
    }

    fn drop_item_to_world(
        &mut self,
        pool: &mut ItemPool,
        _db: &ItemDatabase,
        item: ItemId,
    ) -> Result<(), InventoryError> {
        let map_tag = self.current_map.clone();
        let instance = pool.get_mut(item)?;
        instance.tag = map_tag;
        instance.slot_index = 0;
        self.world_items.push(item);
        Ok(())
    }

    fn find_world_container(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        container_id: &str,
        container_name: &str,
    ) -> Result<Option<ItemId>, InventoryError> {
        let def_ref = db.resolve_ref(container_id)?;
        for item_id in &self.world_items {
            let Ok(instance) = pool.get_active(*item_id) else {
                continue;
            };
            if instance.def_ref == def_ref
                && instance.capacity > 0
                && (container_name.is_empty() || instance.name.eq_ignore_ascii_case(container_name))
            {
                return Ok(Some(*item_id));
            }
        }
        Ok(None)
    }

    fn identify_world_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
        map_tag: &str,
    ) -> Result<usize, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        for item_id in &self.world_items {
            let matches = pool
                .get_active(*item_id)
                .map(|instance| {
                    instance.def_ref == def_ref
                        && (instance.tag.eq_ignore_ascii_case(map_tag)
                            || instance.name.eq_ignore_ascii_case(map_tag))
                })
                .unwrap_or(false);
            if matches {
                pool.get_mut(*item_id)?.set_identified(true);
                return Ok(1);
            }
        }
        Ok(0)
    }

    fn shop(&self, name: &str) -> Option<&Shop> {
        self.shops
            .iter()
            .find(|shop| shop.id.eq_ignore_ascii_case(name))
    }

    fn shop_mut(&mut self, name: &str) -> Option<&mut Shop> {
        self.shops
            .iter_mut()
            .find(|shop| shop.id.eq_ignore_ascii_case(name))
    }
}

/// Script command and predicate processor bound to a database, item pool, and
/// host state.
pub struct CommandProcessor<'a> {
    pub db: &'a ItemDatabase,
    pub pool: &'a mut ItemPool,
    pub host: &'a mut dyn CommandHost,
}

impl<'a> CommandProcessor<'a> {
    pub fn new(
        db: &'a ItemDatabase,
        pool: &'a mut ItemPool,
        host: &'a mut dyn CommandHost,
    ) -> Self {
        Self { db, pool, host }
    }

    /// Tokenize and handle one script statement.
    pub fn handle_command_line(&mut self, line: &str) -> Result<CommandOutcome, InventoryError> {
        let tokens = tokenize_command_line(line);
        if tokens.is_empty() {
            return Ok(CommandOutcome::NoOp {
                reason: "empty command".to_owned(),
            });
        }
        self.handle_command(&tokens)
    }

    /// Handle a command whose first token is the command name and whose
    /// remaining tokens are arguments.
    pub fn handle_command(&mut self, tokens: &[String]) -> Result<CommandOutcome, InventoryError> {
        let command_name = tokens
            .first()
            .ok_or_else(|| InventoryError::arg("<command>", "missing command token"))?;
        let name = command_name.to_ascii_lowercase();
        let args = &tokens[1..];
        match name.as_str() {
            "awardob" => self.command_award_ob(command_name, args),
            "awardobjtocontainerinbackpack" => {
                self.command_award_to_container_backpack(command_name, args)
            }
            "awardobjtocontainerinworld" => {
                self.command_award_to_container_world(command_name, args)
            }
            "gold+" => self.command_gold(command_name, args, true),
            "gold-" => self.command_gold(command_name, args, false),
            "deleteobjectsinbackpackwithid" => self.command_delete_backpack(command_name, args),
            "deleteobjectinbackpackwithidanddebstr" => {
                self.command_delete_backpack_with_debstr(command_name, args)
            }
            "deleteobjectsinworldwithid" => self.command_delete_world(command_name, args),
            "deleteobjectinworldwithidanddebstr" => {
                self.command_delete_world_with_debstr(command_name, args)
            }
            "makeheld" => self.command_make_held(command_name, args),
            "getoutheldob" => self.command_get_out_held(command_name, args),
            "looseob" => self.command_loose(command_name, args),
            "setobjinlefthand" => self.command_set_left_hand(command_name, args),
            "setnoobjinlefthand" => self.command_clear_left_hand(command_name, args),
            "identify" => self.command_identify(command_name, args),
            "identifyobject" => self.command_identify_object(command_name, args),
            "damageiteminbackpackwithid" => self.command_damage_backpack_item(command_name, args),
            "stock" => self.command_stock(command_name, args),
            "restock" => self.command_restock(command_name, args),
            "delstock" => self.command_del_stock(command_name, args),
            _ => Err(InventoryError::UnsupportedCommand {
                command: command_name.clone(),
            }),
        }
    }

    /// Evaluate one inventory predicate string (e.g. `ISINSHOP-HAMM_SHOP-knife`).
    pub fn handle_predicate(&mut self, predicate: &str) -> Result<bool, InventoryError> {
        let predicate = predicate.trim();
        if let Some(rest) = strip_prefix_ci(predicate, "AFFORD-") {
            let cost = parse_u32("AFFORD-", rest)?;
            let player = self.host.player_index();
            let Some(index) = player else {
                return Ok(false);
            };
            let Some(character) = self.host.character(index) else {
                return Ok(false);
            };
            return Ok(gold::can_afford(character.gold, cost));
        }
        if let Some(rest) = strip_prefix_ci(predicate, "ISEQUIPED-") {
            let Some((char_name, object_id)) = rest.split_once('-') else {
                return Err(InventoryError::arg(
                    "ISEQUIPED-",
                    "expected ISEQUIPED-<char>-<objectId>",
                ));
            };
            let Some(index) = self.host.find_character(char_name) else {
                return Ok(false);
            };
            let Some(character) = self.host.character(index) else {
                return Ok(false);
            };
            return character
                .equipment
                .is_equipped(self.pool, self.db, object_id);
        }
        if let Some(rest) = strip_prefix_ci(predicate, "ISINSHOP-") {
            let Some((shop_name, object_id)) = rest.split_once('-') else {
                return Err(InventoryError::arg(
                    "ISINSHOP-",
                    "expected ISINSHOP-<shop>-<objectId>",
                ));
            };
            let Some(shop) = self.host.shop(shop_name) else {
                return Ok(false);
            };
            return shop.is_in_shop(self.pool, self.db, object_id);
        }
        if let Some(object_id) = strip_prefix_ci(predicate, "ISEXAMINED-") {
            let map_tag = self.host.current_map_tag().to_owned();
            return is_item_examined(self.pool, self.db, object_id, &map_tag);
        }
        Err(InventoryError::UnsupportedPredicate {
            predicate: predicate.to_owned(),
        })
    }

    fn resolve_character(&self, name: &str, _command: &str) -> Result<usize, InventoryError> {
        self.host
            .find_character(name)
            .ok_or_else(|| InventoryError::UnknownCharacter {
                name: name.to_owned(),
            })
    }

    fn command_award_ob(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 3 && args.len() != 4 {
            return Err(InventoryError::arg(
                command,
                "expected <char> <objectId> <name> [count]",
            ));
        }
        let character = self.resolve_character(&args[0], command)?;
        let def_ref = self.db.resolve_ref(&args[1])?;
        let name = &args[2];
        let count: u32 = if args.len() == 4 {
            parse_u32(command, &args[3])?
        } else {
            1
        };
        let is_player = self.host.is_player(character);
        let mut last_item = None;
        let mut gold_gained = 0u32;
        let mut any_merged = false;
        let mut awarded = 0u32;
        for _ in 0..count {
            let item_id = self
                .pool
                .create_from_def(self.db, def_ref, name.as_str(), 100)?;
            last_item = Some(item_id);
            let host = &mut *self.host;
            let inventory = host.character_mut(character).ok_or_else(|| {
                InventoryError::arg(command, format!("unknown character {}", args[0]))
            })?;
            let outcome = inventory.award_to_backpack(self.pool, self.db, item_id, is_player)?;
            gold_gained = gold_gained.wrapping_add(outcome.gold_gained);
            if let Some(added) = outcome.added {
                if !added.merged.is_empty() && added.placed.is_empty() {
                    any_merged = true;
                }
            }
            awarded += 1;
        }
        Ok(CommandOutcome::Award {
            character,
            item: last_item,
            awarded_count: awarded,
            gold_gained,
            merged: any_merged,
        })
    }

    fn command_award_to_container_backpack(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 6 {
            return Err(InventoryError::arg(
                command,
                "expected <objectId> <name> <count> <char> <containerId> <containerName>",
            ));
        }
        let def_ref = self.db.resolve_ref(&args[0])?;
        let name = &args[1];
        let count = parse_count_u16(command, &args[2])?;
        let count = if count == 0 {
            return Err(InventoryError::arg(command, "count must be positive"));
        } else {
            count
        };
        let character = self.resolve_character(&args[3], command)?;
        let container_id = &args[4];
        let container_name = &args[5];
        let container = {
            let Some(inventory) = self.host.character(character) else {
                return Err(InventoryError::arg(
                    command,
                    format!("unknown character {}", args[3]),
                ));
            };
            inventory
                .backpack
                .find_container(self.pool, self.db, container_id, container_name)?
                .ok_or_else(|| InventoryError::ContainerNotFound {
                    container_id: container_id.clone(),
                    container_name: container_name.clone(),
                })?
        };
        let item_id = self
            .pool
            .create_from_def(self.db, def_ref, name.as_str(), 100)?;
        self.pool.get_mut(item_id)?.stack_count = count;
        let mut children = take_children(self.pool, container)?;
        let result = children.add_item(self.pool, self.db, item_id);
        put_children(self.pool, container, children)?;
        result?;
        Ok(CommandOutcome::ContainerAward {
            container,
            item: item_id,
            stack_count: count,
        })
    }

    fn command_award_to_container_world(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 5 && args.len() != 6 {
            return Err(InventoryError::arg(
                command,
                "expected <objectId> <name> <count> <containerId> <containerName> [conditionPercent]",
            ));
        }
        let def_ref = self.db.resolve_ref(&args[0])?;
        let name = &args[1];
        let count = parse_count_u16(command, &args[2])?;
        if count == 0 {
            return Err(InventoryError::arg(command, "count must be positive"));
        }
        let container_id = &args[3];
        let container_name = &args[4];
        let condition = if args.len() == 6 {
            parse_u8(command, &args[5])?
        } else {
            100
        };
        let container = self
            .host
            .find_world_container(self.pool, self.db, container_id, container_name)?
            .ok_or_else(|| InventoryError::ContainerNotFound {
                container_id: container_id.clone(),
                container_name: container_name.clone(),
            })?;
        let item_id = self
            .pool
            .create_from_def(self.db, def_ref, name.as_str(), condition)?;
        self.pool.get_mut(item_id)?.stack_count = count;
        let mut children = take_children(self.pool, container)?;
        let result = children.add_item(self.pool, self.db, item_id);
        put_children(self.pool, container, children)?;
        result?;
        Ok(CommandOutcome::ContainerAward {
            container,
            item: item_id,
            stack_count: count,
        })
    }

    fn command_gold(
        &mut self,
        command: &str,
        args: &[String],
        add: bool,
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 {
            return Err(InventoryError::arg(command, "expected <char> <integer>"));
        }
        let character = self.resolve_character(&args[0], command)?;
        let amount = parse_u32(command, &args[1])?;
        let host = &mut *self.host;
        let inventory = host.character_mut(character).ok_or_else(|| {
            InventoryError::arg(command, format!("unknown character {}", args[0]))
        })?;
        let old = inventory.gold;
        let new = if add {
            inventory.gold_add(amount)
        } else {
            inventory.gold_sub(amount)
        };
        Ok(CommandOutcome::GoldChanged {
            character,
            old,
            new,
        })
    }

    fn command_delete_backpack(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 && args.len() != 3 {
            return Err(InventoryError::arg(
                command,
                "expected <char> <objectId> [count]",
            ));
        }
        let character = self.resolve_character(&args[0], command)?;
        let object_id = &args[1];
        let count = if args.len() == 3 {
            Some(parse_u32(command, &args[2])?)
        } else {
            None
        };
        let host = &mut *self.host;
        let inventory = host.character_mut(character).ok_or_else(|| {
            InventoryError::arg(command, format!("unknown character {}", args[0]))
        })?;
        let outcome = inventory
            .backpack
            .delete_with_id(self.pool, self.db, object_id, count)?;
        Ok(CommandOutcome::Deleted {
            removed_items: outcome.removed_items,
            units: outcome.units,
            remaining: outcome.remaining,
        })
    }

    fn command_delete_backpack_with_debstr(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 3 {
            return Err(InventoryError::arg(
                command,
                "expected <char> <objectId> <debugString>",
            ));
        }
        self.command_delete_backpack(command, &args[..2])
    }

    fn command_delete_world(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 1 {
            return Err(InventoryError::arg(command, "expected <objectId>"));
        }
        let count = self
            .host
            .delete_world_items_with_id(self.pool, self.db, &args[0])?;
        Ok(CommandOutcome::WorldDeleted { count })
    }

    fn command_delete_world_with_debstr(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 {
            return Err(InventoryError::arg(
                command,
                "expected <objectId> <debugString>",
            ));
        }
        self.command_delete_world(command, &args[..1])
    }

    fn command_make_held(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 {
            return Err(InventoryError::arg(command, "expected <char> <objectId>"));
        }
        let character = self.resolve_character(&args[0], command)?;
        let item_id = {
            let host = &mut *self.host;
            let inventory = host.character_mut(character).ok_or_else(|| {
                InventoryError::arg(command, format!("unknown character {}", args[0]))
            })?;
            let found = inventory
                .backpack
                .find_by_id_recursive(&*self.pool, self.db, &args[1])?;
            if found.is_some() {
                inventory.equipment.make_held(found);
            }
            found
        };
        Ok(CommandOutcome::Held {
            character,
            item: item_id,
        })
    }

    fn command_get_out_held(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 1 {
            return Err(InventoryError::arg(command, "expected <char>"));
        }
        let _character = self.resolve_character(&args[0], command)?;
        Ok(CommandOutcome::NoOp {
            reason: "GetOutHeldOb performs only character lookup in this build".to_owned(),
        })
    }

    fn command_loose(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 {
            return Err(InventoryError::arg(command, "expected <char> <objectId>"));
        }
        let character = self.resolve_character(&args[0], command)?;
        let dropped = {
            let host = &mut *self.host;
            let inventory = host.character_mut(character).ok_or_else(|| {
                InventoryError::arg(command, format!("unknown character {}", args[0]))
            })?;
            let found = inventory
                .backpack
                .find_by_id_recursive(&*self.pool, self.db, &args[1])?;
            if let Some(item_id) = found {
                inventory
                    .backpack
                    .remove_item_recursive(self.pool, item_id)?;
                inventory.equipment.clear_item_references(item_id);
                Some(item_id)
            } else {
                None
            }
        };
        let Some(item_id) = dropped else {
            return Ok(CommandOutcome::NoOp {
                reason: "item not found in backpack".to_owned(),
            });
        };
        self.host.drop_item_to_world(self.pool, self.db, item_id)?;
        Ok(CommandOutcome::Loose {
            character,
            item: item_id,
        })
    }

    fn command_set_left_hand(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 {
            return Err(InventoryError::arg(command, "expected <char> <objectId>"));
        }
        let character = self.resolve_character(&args[0], command)?;
        let host = &mut *self.host;
        let inventory = host.character_mut(character).ok_or_else(|| {
            InventoryError::arg(command, format!("unknown character {}", args[0]))
        })?;
        let found = inventory
            .backpack
            .find_by_id_recursive(&*self.pool, self.db, &args[1])?;
        if found.is_some() {
            inventory.equipment.set_left_hand(found);
        }
        Ok(CommandOutcome::LeftHand {
            character,
            item: found,
        })
    }

    fn command_clear_left_hand(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 1 {
            return Err(InventoryError::arg(command, "expected <char>"));
        }
        let character = self.resolve_character(&args[0], command)?;
        let host = &mut *self.host;
        let inventory = host.character_mut(character).ok_or_else(|| {
            InventoryError::arg(command, format!("unknown character {}", args[0]))
        })?;
        inventory.equipment.clear_left_hand();
        Ok(CommandOutcome::LeftHand {
            character,
            item: None,
        })
    }

    fn command_identify(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 1 {
            return Err(InventoryError::arg(command, "expected <objectId>"));
        }
        let Some(player) = self.host.player_index() else {
            return Ok(CommandOutcome::Identified { count: 0 });
        };
        let host = &mut *self.host;
        let inventory = host
            .character_mut(player)
            .ok_or_else(|| InventoryError::arg(command, "player character index is invalid"))?;
        let count = inventory.identify_backpack_item(self.pool, self.db, &args[0])?;
        Ok(CommandOutcome::Identified { count })
    }

    fn command_identify_object(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 1 {
            return Err(InventoryError::arg(command, "expected <objectId>"));
        }
        let map_tag = self.host.current_map_tag().to_owned();
        let count = self
            .host
            .identify_world_item(self.pool, self.db, &args[0], &map_tag)?;
        Ok(CommandOutcome::Identified { count })
    }

    fn command_damage_backpack_item(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 3 {
            return Err(InventoryError::arg(
                command,
                "expected <char> <objectId> <n>",
            ));
        }
        let character = self.resolve_character(&args[0], command)?;
        let n = args[2]
            .parse::<i32>()
            .map_err(|_| InventoryError::arg(command, format!("invalid integer {:?}", args[2])))?;
        let host = &mut *self.host;
        let inventory = host.character_mut(character).ok_or_else(|| {
            InventoryError::arg(command, format!("unknown character {}", args[0]))
        })?;
        let damaged = inventory.damage_backpack_item(self.pool, self.db, &args[1], n)?;
        match damaged {
            Some((item, durability)) => Ok(CommandOutcome::Damaged { item, durability }),
            None => Ok(CommandOutcome::NoOp {
                reason: "item not found in backpack".to_owned(),
            }),
        }
    }

    fn command_stock(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 3 {
            return Err(InventoryError::arg(
                command,
                "expected <shop> <objectId> <n>",
            ));
        }
        let count = parse_count_u16(command, &args[2])?;
        let host = &mut *self.host;
        let shop = host
            .shop_mut(&args[0])
            .ok_or_else(|| InventoryError::UnknownShop {
                name: args[0].clone(),
            })?;
        let shop_id = shop.id.clone();
        let item = shop.stock_item(self.pool, self.db, &args[1], count)?;
        Ok(CommandOutcome::Stocked {
            shop: shop_id,
            item,
        })
    }

    fn command_restock(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 3 {
            return Err(InventoryError::arg(
                command,
                "expected <shop> <objectId> <n>",
            ));
        }
        let count = parse_count_u16(command, &args[2])?;
        let host = &mut *self.host;
        let shop = host
            .shop_mut(&args[0])
            .ok_or_else(|| InventoryError::UnknownShop {
                name: args[0].clone(),
            })?;
        let shop_id = shop.id.clone();
        let item = shop.restock(self.pool, self.db, &args[1], count)?;
        Ok(CommandOutcome::Restocked {
            shop: shop_id,
            item,
        })
    }

    fn command_del_stock(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, InventoryError> {
        if args.len() != 2 {
            return Err(InventoryError::arg(command, "expected <shop> <objectId>"));
        }
        let host = &mut *self.host;
        let shop = host
            .shop_mut(&args[0])
            .ok_or_else(|| InventoryError::UnknownShop {
                name: args[0].clone(),
            })?;
        let shop_id = shop.id.clone();
        let removed = shop.del_stock(self.pool, self.db, &args[1])?;
        Ok(CommandOutcome::DelStocked {
            shop: shop_id,
            removed,
        })
    }
}

fn strip_prefix_ci<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let candidate = value.get(..prefix.len())?;
    if candidate.eq_ignore_ascii_case(prefix) {
        value.get(prefix.len()..)
    } else {
        None
    }
}

fn parse_u32(command: &str, token: &str) -> Result<u32, InventoryError> {
    let value = token
        .parse::<i64>()
        .map_err(|_| InventoryError::arg(command, format!("invalid integer {token:?}")))?;
    if value < 0 || value > u32::MAX as i64 {
        return Err(InventoryError::arg(
            command,
            format!("integer {token:?} is outside the unsigned 32-bit range"),
        ));
    }
    Ok(value as u32)
}

fn parse_u8(command: &str, token: &str) -> Result<u8, InventoryError> {
    let value = parse_u32(command, token)?;
    u8::try_from(value).map_err(|_| {
        InventoryError::arg(
            command,
            format!("integer {token:?} is outside the u8 range"),
        )
    })
}

fn parse_count_u16(command: &str, token: &str) -> Result<u16, InventoryError> {
    let value = parse_u32(command, token)?;
    u16::try_from(value).map_err(|_| {
        InventoryError::arg(
            command,
            format!("integer {token:?} is outside the u16 range"),
        )
    })
}
