//! Script-facing command and predicate dispatch for entity operations.

use std::collections::BTreeSet;

use super::character::{AiBehaviorMode, CharacterDefinition, CharacterSpawn, WalkMode};
use super::context::{DeleteScope, EntityContext, EntityMessage};
use super::door::{DOOR_FLAG_NOT_A_DOOR, DoorState};
use super::error::EntityError;
use super::ids::{CharacterId, DoorId, ObjectId, WorldPosition};
use super::object::{
    OBJECT_FLAG_ACTIVE, OBJECT_FLAG_IDENTIFIED, ObjectSpawn, PLACEMENT_FLAG_IDENTIFIED,
};
use super::store::EntityStore;

/// Action commands handled by the entity module. Sorted lowercase.
pub const ENTITY_COMMANDS: &[&str] = &[
    "addcharacter",
    "adddoorkey",
    "awardob",
    "canbehit",
    "cannotbehit",
    "clearcharlist",
    "deleteobjectsinbackpackwithid",
    "deleteobjectsinworldwithid",
    "freezec",
    "healcharacter",
    "identifyobject",
    "idoorclosed",
    "idoorlocked",
    "idooropen",
    "killc",
    "lock",
    "makeinvisible",
    "makevisible",
    "notadoor",
    "placec",
    "rdoorclosed",
    "rdoorlocked",
    "rdooropen",
    "removec",
    "reveal",
    "setdoorspeed",
    "setdoorspeedall",
    "sethp",
    "setwalktype",
    "stopc",
    "unfreezec",
    "unlock",
];

/// Predicate prefixes handled by the entity module. Sorted lowercase.
pub const ENTITY_PREDICATE_PREFIXES: &[&str] = &[
    "cartinarea-",
    "distfrom-",
    "doorclosed-",
    "dooropen-",
    "doorstill-",
    "hplessthan-",
    "inarea-",
    "isdead-",
    "ithislevel-",
    "objinarea-",
    "onmap-",
    "pos-",
    "thislevel-",
];

/// Result of one entity script command.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandResult {
    CharacterPlaced {
        character_id: CharacterId,
        moved: bool,
    },
    CharacterRemoved {
        character_id: CharacterId,
        name: String,
        killed: bool,
    },
    PendingCharacterRemoved {
        name: String,
    },
    HpSet {
        character_id: CharacterId,
        hp: i16,
    },
    Healed {
        character_id: CharacterId,
        hp: i16,
    },
    CharacterDefined {
        script_id: String,
        profile: String,
    },
    CharacterListCleared {
        definitions: usize,
    },
    ObjectsRevealed {
        spawned: Vec<ObjectId>,
    },
    ObjectsDeleted {
        scope: DeleteScope,
        object_ids: Vec<ObjectId>,
    },
    ObjectAwarded {
        character_id: CharacterId,
        object_id: Option<ObjectId>,
        item_id: String,
        count: u32,
        gold: bool,
    },
    ObjectIdentified {
        object_ids: Vec<ObjectId>,
    },
    DoorStateChanged {
        door_id: DoorId,
        name: String,
        state: DoorState,
    },
    DoorSpeedSet {
        door_id: Option<DoorId>,
        speed: f32,
    },
    DoorKeyAdded {
        door_id: DoorId,
        key: String,
    },
    DoorMarkedNotADoor {
        door_id: DoorId,
    },
    CharacterFlagChanged {
        character_id: CharacterId,
        flag: &'static str,
        value: bool,
    },
    CharacterVisibilityChanged {
        character_id: CharacterId,
        visible: bool,
    },
    CharacterStopped {
        character_id: CharacterId,
    },
    CharacterWalkModeChanged {
        character_id: CharacterId,
        walk_mode: WalkMode,
    },
}

/// True when `command` is an action command implemented by the entity module.
pub fn handles_command(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    ENTITY_COMMANDS.binary_search(&lower.as_str()).is_ok()
}

/// True when `atom` is a predicate implemented by the entity module.
pub fn handles_predicate(atom: &str) -> bool {
    let lower = atom.to_ascii_lowercase();
    ENTITY_PREDICATE_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

impl EntityStore {
    /// Execute one entity script command with string arguments.
    ///
    /// Unknown commands return [`EntityError::UnsupportedCommand`].
    pub fn handle_command(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        let lower = command.to_ascii_lowercase();
        match lower.as_str() {
            "placec" => self.command_placec(&lower, args, ctx),
            "removec" => self.command_removec(&lower, args, ctx, false),
            "killc" => self.command_removec(&lower, args, ctx, true),
            "sethp" => self.command_sethp(&lower, args),
            "healcharacter" => self.command_healcharacter(&lower, args),
            "addcharacter" => self.command_addcharacter(&lower, args),
            "clearcharlist" => self.command_clearcharlist(&lower, args),
            "reveal" => self.command_reveal(&lower, args, ctx),
            "deleteobjectsinworldwithid" => self.command_delete_world(&lower, args, ctx),
            "deleteobjectsinbackpackwithid" => self.command_delete_backpack(&lower, args, ctx),
            "awardob" => self.command_awardob(&lower, args, ctx),
            "identifyobject" => self.command_identify_object(&lower, args),
            "idooropen" => self.command_door_state(&lower, args, ctx, DoorOp::OpenDirect),
            "rdooropen" => self.command_door_state(&lower, args, ctx, DoorOp::OpenRemote),
            "idoorclosed" => self.command_door_state(&lower, args, ctx, DoorOp::CloseDirect),
            "rdoorclosed" => self.command_door_state(&lower, args, ctx, DoorOp::CloseRemote),
            "idoorlocked" => self.command_door_state(&lower, args, ctx, DoorOp::LockDirect),
            "rdoorlocked" => self.command_door_state(&lower, args, ctx, DoorOp::LockRemote),
            "setdoorspeed" => self.command_set_door_speed(&lower, args, ctx),
            "setdoorspeedall" => self.command_set_door_speed_all(&lower, args, ctx),
            "adddoorkey" => self.command_add_door_key(&lower, args, ctx),
            "notadoor" => self.command_not_a_door(&lower, args, ctx),
            "makevisible" => {
                self.command_character_simple(&lower, args, CharacterSimple::Visible(true))
            }
            "makeinvisible" => {
                self.command_character_simple(&lower, args, CharacterSimple::Visible(false))
            }
            "freezec" => self.command_character_simple(&lower, args, CharacterSimple::Frozen(true)),
            "unfreezec" => {
                self.command_character_simple(&lower, args, CharacterSimple::Frozen(false))
            }
            "canbehit" => {
                self.command_character_simple(&lower, args, CharacterSimple::CanBeHit(true))
            }
            "cannotbehit" => {
                self.command_character_simple(&lower, args, CharacterSimple::CanBeHit(false))
            }
            "lock" => self.command_character_simple(&lower, args, CharacterSimple::Locked(true)),
            "unlock" => self.command_character_simple(&lower, args, CharacterSimple::Locked(false)),
            "stopc" => self.command_stopc(&lower, args),
            "setwalktype" => self.command_setwalktype(&lower, args),
            _ => Err(EntityError::UnsupportedCommand(command.to_owned())),
        }
    }

    /// Execute one entity script command with script VM values.
    pub fn handle_value_command(
        &mut self,
        command: &str,
        args: &[crate::script::Value],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        let owned: Vec<String> = args
            .iter()
            .map(|value| match value {
                crate::script::Value::Int(int) => int.to_string(),
                crate::script::Value::Word(word) | crate::script::Value::Text(word) => word.clone(),
            })
            .collect();
        self.handle_command(command, &owned, ctx)
    }

    /// Evaluate one entity predicate atom.
    ///
    /// Unknown predicates return [`EntityError::UnsupportedPredicate`].
    pub fn handle_predicate(
        &self,
        atom: &str,
        ctx: &dyn EntityContext,
    ) -> Result<bool, EntityError> {
        let lower = atom.to_ascii_lowercase();
        if lower.starts_with("pos-") {
            let (character, object) = split_required_pair(atom, "pos-".len())?;
            let Some(character) = self.find_character_by_name(character) else {
                return Ok(false);
            };
            let Some(key) = self.placements.key_for_name(object) else {
                return Ok(false);
            };
            return Ok(self.character_holds_placement(character, key));
        }
        if lower.starts_with("isdead-") {
            let name = required_rest(atom, "isdead-".len())?;
            return Ok(self
                .find_character_by_name(name)
                .map(|character| character.is_dead())
                .unwrap_or(true));
        }
        if lower.starts_with("dooropen-") {
            let name = required_rest(atom, "dooropen-".len())?;
            return Ok(self
                .find_door_id_for_predicate(name, ctx.current_map())
                .and_then(|id| self.doors.get(&id))
                .map(|door| door.state.is_open_predicate())
                .unwrap_or(false));
        }
        if lower.starts_with("doorclosed-") {
            let name = required_rest(atom, "doorclosed-".len())?;
            return Ok(self
                .find_door_id_for_predicate(name, ctx.current_map())
                .and_then(|id| self.doors.get(&id))
                .map(|door| !door.state.is_open_predicate())
                .unwrap_or(true));
        }
        if lower.starts_with("doorstill-") {
            let name = required_rest(atom, "doorstill-".len())?;
            return Ok(self
                .find_door_id_for_predicate(name, ctx.current_map())
                .and_then(|id| self.doors.get(&id))
                .map(|door| door.state.is_still())
                .unwrap_or(true));
        }
        if lower.starts_with("inarea-") {
            let (character, area) = split_required_pair(atom, "inarea-".len())?;
            let Some(character) = self.find_character_by_name(character) else {
                return Ok(false);
            };
            return Ok(ctx.point_in_area(area, character.position.x, character.position.y));
        }
        if lower.starts_with("objinarea-") {
            let (object_name, area) = split_required_pair(atom, "objinarea-".len())?;
            let Some(key) = self.placements.key_for_name(object_name) else {
                return Ok(false);
            };
            let current_map = ctx.current_map();
            for object in self.objects.values() {
                if object.placement != Some(key) {
                    continue;
                }
                let map_matches = object.map.eq_ignore_ascii_case("new")
                    || current_map
                        .map(|map| object.map.eq_ignore_ascii_case(map))
                        .unwrap_or(false);
                if map_matches && ctx.point_in_area(area, object.x, object.y) {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if lower.starts_with("cartinarea-") {
            let (cart_text, area) = split_required_pair(atom, "cartinarea-".len())?;
            let cart_id: u32 = cart_text
                .parse()
                .map_err(|_| EntityError::MalformedPredicate(atom.to_owned()))?;
            let Some((x, y)) = ctx.cart_position(cart_id) else {
                return Ok(false);
            };
            return Ok(ctx.point_in_area(area, x, y));
        }
        if lower.starts_with("distfrom-") {
            let rest = &atom["distfrom-".len()..];
            let Some((first, rest2)) = rest.split_once('-') else {
                return Err(EntityError::MalformedPredicate(atom.to_owned()));
            };
            let Some((second, distance_text)) = rest2.rsplit_once('-') else {
                return Err(EntityError::MalformedPredicate(atom.to_owned()));
            };
            if first.is_empty() || second.is_empty() || distance_text.is_empty() {
                return Err(EntityError::MalformedPredicate(atom.to_owned()));
            }
            let distance: i64 = distance_text
                .parse()
                .map_err(|_| EntityError::MalformedPredicate(atom.to_owned()))?;
            let Some(a) = self.find_character_by_name(first) else {
                return Ok(false);
            };
            let Some(b) = self.find_character_by_name(second) else {
                return Ok(false);
            };
            let dx = i64::from(a.position.x >> 5) - i64::from(b.position.x >> 5);
            let dy = i64::from(a.position.y >> 5) - i64::from(b.position.y >> 5);
            let distance_world = (dx as f64 * dx as f64 + dy as f64 * dy as f64).sqrt() * 32.0;
            let limit = distance as f64 * 256.0;
            return Ok(distance_world <= limit);
        }
        if lower.starts_with("hplessthan-") {
            let (character, flag) = split_required_pair(atom, "hplessthan-".len())?;
            let Some(character) = self.find_character_by_name(character) else {
                return Ok(false);
            };
            let threshold = ctx.script_flag_value(flag).unwrap_or(0);
            return Ok(i64::from(character.hp) < threshold);
        }
        if lower.starts_with("ithislevel-") {
            let level = required_rest(atom, "ithislevel-".len())?;
            return Ok(ctx
                .current_map()
                .map(|map| map.eq_ignore_ascii_case(level))
                .unwrap_or(false));
        }
        if lower.starts_with("thislevel-") {
            let level = required_rest(atom, "thislevel-".len())?;
            return Ok(ctx
                .current_map()
                .map(|map| map.eq_ignore_ascii_case(level))
                .unwrap_or(false));
        }
        if lower.starts_with("onmap-") {
            let name = required_rest(atom, "onmap-".len())?;
            return Ok(self.find_character_by_name(name).is_some());
        }
        Err(EntityError::UnsupportedPredicate(atom.to_owned()))
    }

    // ------------------------------------------------------------------
    // Command helpers
    // ------------------------------------------------------------------

    fn command_placec(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 3, "2 or 3")?;
        let name = args[0].as_str();
        let position_id = args[1].as_str();
        let mcap = args
            .get(2)
            .map(|arg| arg.eq_ignore_ascii_case("mcap"))
            .unwrap_or(false);
        let position = ctx
            .find_position(position_id)
            .ok_or_else(|| EntityError::UnknownPosition(position_id.to_owned()))?;
        let (center_x, center_y) = position.center();
        let z = ctx.terrain_height(center_x, center_y).unwrap_or(0);
        let world_position = WorldPosition::new(center_x, center_y, z);
        if let Some(existing) = self
            .find_character_by_name(name)
            .map(|character| character.id)
        {
            let character = self.character_mut(existing)?;
            character.position = world_position;
            character.facing = position.angle;
            character.mcap = mcap;
            ctx.message(EntityMessage::CharacterPlaced {
                character_id: existing,
                moved: true,
            });
            return Ok(CommandResult::CharacterPlaced {
                character_id: existing,
                moved: true,
            });
        }
        let created = if let Some(pending) = self.remove_pending_character(name) {
            let mut spawn = CharacterSpawn::new(pending.script_id, pending.profile);
            spawn.model_index = pending.model_index;
            spawn.position = world_position;
            spawn.facing = position.angle;
            spawn.hp = pending.hp;
            spawn.max_hp = pending.max_hp;
            spawn.ep = pending.ep;
            spawn.gold = pending.gold;
            spawn.flags = pending.flags;
            spawn.stats = pending.stats;
            spawn.profile_floats = pending.profile_floats;
            spawn.actor_model = pending.actor_model;
            spawn.mcap = mcap || pending.mcap;
            self.spawn_character(spawn)?
        } else if self.definition(name).is_some() {
            let id = self.spawn_character_from_definition(name, world_position, position.angle)?;
            if let Ok(character) = self.character_mut(id) {
                character.mcap = mcap;
            }
            id
        } else {
            return Err(EntityError::UnknownCharacterDefinition(name.to_owned()));
        };
        ctx.message(EntityMessage::CharacterPlaced {
            character_id: created,
            moved: false,
        });
        Ok(CommandResult::CharacterPlaced {
            character_id: created,
            moved: false,
        })
    }

    fn command_removec(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
        killed: bool,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let name = args[0].as_str();
        if let Some(id) = self
            .find_character_by_name(name)
            .map(|character| character.id)
        {
            let character = self.character_mut(id)?;
            if killed {
                character.set_hp(0);
            }
            let removed = self.despawn_character(id)?;
            ctx.message(EntityMessage::CharacterRemoved {
                character_id: id,
                name: removed.script_id.clone(),
                killed,
            });
            return Ok(CommandResult::CharacterRemoved {
                character_id: id,
                name: removed.script_id,
                killed,
            });
        }
        if !killed {
            if let Some(pending) = self.remove_pending_character(name) {
                return Ok(CommandResult::PendingCharacterRemoved {
                    name: pending.script_id,
                });
            }
        }
        Err(EntityError::CharacterNameNotFound(name.to_owned()))
    }

    fn command_sethp(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 2, "2")?;
        let name = args[0].as_str();
        let value: i32 = args[1].parse().map_err(|_| EntityError::InvalidArgument {
            command: command.to_owned(),
            argument: args[1].clone(),
        })?;
        let id = self
            .find_character_by_name(name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        let character = self.character_mut(id)?;
        if character.hp <= 0 || !character.alive {
            return Err(EntityError::CharacterDead {
                name: character.script_id.clone(),
            });
        }
        character.set_hp(value as i16);
        Ok(CommandResult::HpSet {
            character_id: id,
            hp: character.hp,
        })
    }

    fn command_healcharacter(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let name = args[0].as_str();
        let id = self
            .find_character_by_name(name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        let character = self.character_mut(id)?;
        if !character.heal() {
            return Err(EntityError::CharacterDead {
                name: character.script_id.clone(),
            });
        }
        Ok(CommandResult::Healed {
            character_id: id,
            hp: character.hp,
        })
    }

    fn command_addcharacter(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 2, "2")?;
        let script_id = args[0].clone();
        let profile = args[1].clone();
        self.define_character(CharacterDefinition::new(script_id.clone(), profile.clone()))?;
        Ok(CommandResult::CharacterDefined { script_id, profile })
    }

    fn command_clearcharlist(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 0, 0, "0")?;
        let definitions = self.clear_char_list();
        Ok(CommandResult::CharacterListCleared { definitions })
    }

    fn command_reveal(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 2, "2")?;
        let item_type = args[0].as_str();
        let id = args[1].as_str();
        let mut matched = false;
        for placement in &mut self.object_placements {
            if placement.item_type.eq_ignore_ascii_case(item_type)
                && placement.id.eq_ignore_ascii_case(id)
            {
                placement.visible = true;
                matched = true;
            }
        }
        if !matched {
            return Err(EntityError::UnknownRevealTarget {
                item_type: item_type.to_owned(),
                id: id.to_owned(),
            });
        }
        let current_map = ctx.current_map().map(str::to_owned);
        let spawned = match current_map {
            Some(map) => self.spawn_visible_map_objects(&map, ctx)?,
            None => Vec::new(),
        };
        ctx.message(EntityMessage::ObjectsRevealed {
            item_type: item_type.to_owned(),
            id: id.to_owned(),
            spawned: spawned.clone(),
        });
        Ok(CommandResult::ObjectsRevealed { spawned })
    }

    fn command_delete_world(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let placement_name = args[0].as_str();
        let key = self
            .placements
            .key_for_name(placement_name)
            .ok_or_else(|| EntityError::UnknownPlacement(placement_name.to_owned()))?;
        let current_map = ctx.current_map().map(str::to_owned);
        let ids: Vec<ObjectId> = self
            .objects
            .values()
            .filter(|object| {
                object.placement == Some(key)
                    && current_map
                        .as_deref()
                        .map(|map| object.map.eq_ignore_ascii_case(map))
                        .unwrap_or(true)
            })
            .map(|object| object.id)
            .collect();
        let mut deleted = Vec::new();
        for id in ids {
            if !self.objects.contains_key(&id) {
                continue;
            }
            self.despawn_object(id)?;
            deleted.push(id);
        }
        ctx.message(EntityMessage::ObjectsDeleted {
            scope: DeleteScope::World,
            object_ids: deleted.clone(),
        });
        Ok(CommandResult::ObjectsDeleted {
            scope: DeleteScope::World,
            object_ids: deleted,
        })
    }

    fn command_delete_backpack(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 3, "2 or 3")?;
        let character_name = args[0].as_str();
        let placement_name = args[1].as_str();
        let count = match args.get(2) {
            Some(text) => Some(
                text.parse::<u32>()
                    .map_err(|_| EntityError::InvalidArgument {
                        command: command.to_owned(),
                        argument: text.clone(),
                    })?,
            ),
            None => None,
        };
        let character_id = self
            .find_character_by_name(character_name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(character_name.to_owned()))?;
        let key = self
            .placements
            .key_for_name(placement_name)
            .ok_or_else(|| EntityError::UnknownPlacement(placement_name.to_owned()))?;
        let referenced = self.collect_character_backpack_objects(character_id);
        let mut removed = Vec::new();
        match count {
            None => {
                for id in referenced {
                    if !self
                        .objects
                        .get(&id)
                        .map(|object| object.placement == Some(key))
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    self.despawn_object(id)?;
                    removed.push(id);
                }
            }
            Some(mut remaining) => {
                for id in referenced {
                    if remaining == 0 {
                        break;
                    }
                    let Some(object) = self.objects.get(&id) else {
                        continue;
                    };
                    if object.placement != Some(key) {
                        continue;
                    }
                    let stack = u32::from(object.stack_count);
                    if remaining >= stack {
                        if let Some(object) = self.objects.get(&id) {
                            remaining = remaining.saturating_sub(u32::from(object.stack_count));
                        }
                        self.despawn_object(id)?;
                        removed.push(id);
                    } else {
                        if let Some(object) = self.objects.get_mut(&id) {
                            object.stack_count =
                                object.stack_count.saturating_sub(remaining as u16);
                        }
                        remaining = 0;
                    }
                }
            }
        }
        let scope = DeleteScope::Backpack(character_id);
        ctx.message(EntityMessage::ObjectsDeleted {
            scope,
            object_ids: removed.clone(),
        });
        Ok(CommandResult::ObjectsDeleted {
            scope,
            object_ids: removed,
        })
    }

    fn command_awardob(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 3, 4, "3 or 4")?;
        let character_name = args[0].as_str();
        let placement_name = args[1].as_str();
        let display_name = args[2].as_str();
        let count: u32 = match args.get(3) {
            Some(text) => text
                .parse::<u32>()
                .map_err(|_| EntityError::InvalidArgument {
                    command: command.to_owned(),
                    argument: text.clone(),
                })?,
            None => 1,
        };
        if count == 0 {
            return Err(EntityError::InvalidArgument {
                command: command.to_owned(),
                argument: args.get(3).cloned().unwrap_or_else(|| "0".to_owned()),
            });
        }
        let character_id = self
            .find_character_by_name(character_name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(character_name.to_owned()))?;
        let (key, placement) = self
            .placements
            .find_by_name(placement_name)
            .map(|(key, def)| (key, def.clone()))
            .ok_or_else(|| EntityError::UnknownPlacement(placement_name.to_owned()))?;
        let is_gold = placement.item_type.eq_ignore_ascii_case("gold")
            || placement_name.eq_ignore_ascii_case("gold");
        if is_gold {
            let character = self.character_mut(character_id)?;
            character.gold = character.gold.saturating_add(count);
            let character_name_owned = character.script_id.clone();
            ctx.message(EntityMessage::ItemAwarded {
                character_id,
                character_name: character_name_owned,
                item_id: placement_name.to_owned(),
                item_name: display_name.to_owned(),
                item_type: placement.item_type.clone(),
                count,
                object_id: None,
                gold: true,
            });
            return Ok(CommandResult::ObjectAwarded {
                character_id,
                object_id: None,
                item_id: placement_name.to_owned(),
                count,
                gold: true,
            });
        }
        let stack_count = u16::try_from(count).map_err(|_| EntityError::InvalidArgument {
            command: command.to_owned(),
            argument: count.to_string(),
        })?;
        let slot = self
            .characters
            .get(&character_id)
            .ok_or(EntityError::CharacterNotFound(character_id))?
            .find_free_backpack_slot()
            .ok_or_else(|| EntityError::BackpackFull {
                character: character_name.to_owned(),
            })?;
        let scaled_value =
            ((placement.value as f64) * 100.0 * 0.01).clamp(0.0, f64::from(u16::MAX)) as u16;
        let mut flags = OBJECT_FLAG_ACTIVE;
        if placement.flags & PLACEMENT_FLAG_IDENTIFIED != 0 {
            flags |= OBJECT_FLAG_IDENTIFIED;
        }
        let mut spawn = ObjectSpawn::new(display_name.to_owned(), placement.item_type.clone());
        spawn.map = "new".to_owned();
        spawn.placement = Some(key);
        spawn.orientation = placement.orientation;
        spawn.placement_value = scaled_value;
        spawn.flags = flags;
        spawn.stack_count = stack_count;
        let object_id = self.spawn_object(spawn)?;
        let character = self.character_mut(character_id)?;
        character.backpack[slot] = Some(object_id);
        let character_name_owned = character.script_id.clone();
        ctx.message(EntityMessage::ItemAwarded {
            character_id,
            character_name: character_name_owned,
            item_id: placement_name.to_owned(),
            item_name: display_name.to_owned(),
            item_type: placement.item_type.clone(),
            count,
            object_id: Some(object_id),
            gold: false,
        });
        Ok(CommandResult::ObjectAwarded {
            character_id,
            object_id: Some(object_id),
            item_id: placement_name.to_owned(),
            count,
            gold: false,
        })
    }

    fn command_identify_object(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let placement_name = args[0].as_str();
        let key = self
            .placements
            .key_for_name(placement_name)
            .ok_or_else(|| EntityError::UnknownPlacement(placement_name.to_owned()))?;
        let ids: Vec<ObjectId> = self
            .objects
            .values()
            .filter(|object| object.placement == Some(key))
            .map(|object| object.id)
            .collect();
        for id in &ids {
            if let Some(object) = self.objects.get_mut(id) {
                object.flags |= OBJECT_FLAG_IDENTIFIED;
            }
        }
        Ok(CommandResult::ObjectIdentified { object_ids: ids })
    }

    fn command_door_state(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
        op: DoorOp,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let name = args[0].as_str();
        let current_map = ctx.current_map().map(str::to_owned);
        let id = self
            .find_door_id_for_command(name, current_map.as_deref())?
            .ok_or_else(|| EntityError::DoorNameNotFound(name.to_owned()))?;
        let door = self.door_mut(id)?;
        match op {
            DoorOp::OpenDirect => door.open_direct(),
            DoorOp::OpenRemote => door.open_remote(),
            DoorOp::CloseDirect => door.close_direct(),
            DoorOp::CloseRemote => door.close_remote(),
            DoorOp::LockDirect => door.lock_direct(),
            DoorOp::LockRemote => door.lock_remote(),
        }
        let door_name = door.name.clone();
        let state = door.state;
        ctx.message(EntityMessage::DoorChanged {
            door_id: id,
            name: door_name.clone(),
            state,
        });
        Ok(CommandResult::DoorStateChanged {
            door_id: id,
            name: door_name,
            state,
        })
    }

    fn command_set_door_speed(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 2, "2")?;
        let name = args[0].as_str();
        let speed_value: i32 = args[1].parse().map_err(|_| EntityError::InvalidArgument {
            command: command.to_owned(),
            argument: args[1].clone(),
        })?;
        let current_map = ctx.current_map().map(str::to_owned);
        let id = self
            .find_door_id_for_command(name, current_map.as_deref())?
            .ok_or_else(|| EntityError::DoorNameNotFound(name.to_owned()))?;
        let speed = speed_value as f32 * 0.0001;
        let door = self.door_mut(id)?;
        door.speed = speed;
        Ok(CommandResult::DoorSpeedSet {
            door_id: Some(id),
            speed,
        })
    }

    fn command_set_door_speed_all(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let speed_value: i32 = args[0].parse().map_err(|_| EntityError::InvalidArgument {
            command: command.to_owned(),
            argument: args[0].clone(),
        })?;
        let speed = speed_value as f32 * 0.0001;
        let ids: Vec<DoorId> = self.doors.keys().copied().collect();
        for id in ids {
            if let Some(door) = self.doors.get_mut(&id) {
                door.speed = speed;
                ctx.message(EntityMessage::DoorChanged {
                    door_id: id,
                    name: door.name.clone(),
                    state: door.state,
                });
            }
        }
        Ok(CommandResult::DoorSpeedSet {
            door_id: None,
            speed,
        })
    }

    fn command_add_door_key(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 2, "2")?;
        let name = args[0].as_str();
        let key = args[1].clone();
        let current_map = ctx.current_map().map(str::to_owned);
        let id = self
            .find_door_id_for_command(name, current_map.as_deref())?
            .ok_or_else(|| EntityError::DoorNameNotFound(name.to_owned()))?;
        let door = self.door_mut(id)?;
        door.keys.push(key.clone());
        ctx.message(EntityMessage::DoorChanged {
            door_id: id,
            name: door.name.clone(),
            state: door.state,
        });
        Ok(CommandResult::DoorKeyAdded { door_id: id, key })
    }

    fn command_not_a_door(
        &mut self,
        command: &str,
        args: &[String],
        ctx: &mut dyn EntityContext,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 2, "1 or 2")?;
        let id = if args.len() == 2 {
            let door = self.door_by_map_name(&args[0], &args[1])?;
            door.id
        } else {
            let current_map = ctx.current_map().map(str::to_owned);
            self.find_door_id_for_command(&args[0], current_map.as_deref())?
                .ok_or_else(|| EntityError::DoorNameNotFound(args[0].clone()))?
        };
        let door = self.door_mut(id)?;
        door.flags |= DOOR_FLAG_NOT_A_DOOR;
        ctx.message(EntityMessage::DoorChanged {
            door_id: id,
            name: door.name.clone(),
            state: door.state,
        });
        Ok(CommandResult::DoorMarkedNotADoor { door_id: id })
    }

    fn command_character_simple(
        &mut self,
        command: &str,
        args: &[String],
        action: CharacterSimple,
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let name = args[0].as_str();
        let id = self
            .find_character_by_name(name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        let character = self.character_mut(id)?;
        match action {
            CharacterSimple::Visible(value) => {
                character.visible = value;
                Ok(CommandResult::CharacterVisibilityChanged {
                    character_id: id,
                    visible: value,
                })
            }
            CharacterSimple::Frozen(value) => {
                character.ai.frozen = value;
                Ok(CommandResult::CharacterFlagChanged {
                    character_id: id,
                    flag: "frozen",
                    value,
                })
            }
            CharacterSimple::CanBeHit(value) => {
                character.ai.can_be_hit = value;
                Ok(CommandResult::CharacterFlagChanged {
                    character_id: id,
                    flag: "can_be_hit",
                    value,
                })
            }
            CharacterSimple::Locked(value) => {
                character.ai.locked = value;
                Ok(CommandResult::CharacterFlagChanged {
                    character_id: id,
                    flag: "locked",
                    value,
                })
            }
        }
    }

    fn command_stopc(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 1, 1, "1")?;
        let name = args[0].as_str();
        let id = self
            .find_character_by_name(name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        let character = self.character_mut(id)?;
        character.ai.movement_target = None;
        character.ai.behavior = AiBehaviorMode::Idle;
        Ok(CommandResult::CharacterStopped { character_id: id })
    }

    fn command_setwalktype(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandResult, EntityError> {
        need_args(command, args, 2, 2, "2")?;
        let name = args[0].as_str();
        let walk_mode = if args[1].eq_ignore_ascii_case("walk") {
            WalkMode::Walk
        } else if args[1].eq_ignore_ascii_case("run") {
            WalkMode::Run
        } else {
            return Err(EntityError::InvalidArgument {
                command: command.to_owned(),
                argument: args[1].clone(),
            });
        };
        let id = self
            .find_character_by_name(name)
            .map(|character| character.id)
            .ok_or_else(|| EntityError::CharacterNameNotFound(name.to_owned()))?;
        let character = self.character_mut(id)?;
        character.ai.walk_mode = walk_mode;
        Ok(CommandResult::CharacterWalkModeChanged {
            character_id: id,
            walk_mode,
        })
    }

    fn character_holds_placement(
        &self,
        character: &super::character::Character,
        key: super::ids::PlacementKey,
    ) -> bool {
        let mut visited = BTreeSet::new();
        let mut stack: Vec<ObjectId> = character.backpack.iter().rev().flatten().copied().collect();
        while let Some(id) = stack.pop() {
            if !visited.insert(id) {
                continue;
            }
            let Some(object) = self.objects.get(&id) else {
                continue;
            };
            if object.placement == Some(key) {
                return true;
            }
            for child in object.children.iter().rev().flatten().copied() {
                stack.push(child);
            }
        }
        false
    }

    fn collect_character_backpack_objects(&self, character_id: CharacterId) -> Vec<ObjectId> {
        let Some(character) = self.characters.get(&character_id) else {
            return Vec::new();
        };
        let mut visited = BTreeSet::new();
        let mut output = Vec::new();
        let mut stack: Vec<ObjectId> = character.backpack.iter().rev().flatten().copied().collect();
        while let Some(id) = stack.pop() {
            if !visited.insert(id) {
                continue;
            }
            let Some(object) = self.objects.get(&id) else {
                continue;
            };
            output.push(id);
            for child in object.children.iter().rev().flatten().copied() {
                stack.push(child);
            }
        }
        output
    }
}

#[derive(Debug, Clone, Copy)]
enum DoorOp {
    OpenDirect,
    OpenRemote,
    CloseDirect,
    CloseRemote,
    LockDirect,
    LockRemote,
}

#[derive(Debug, Clone, Copy)]
enum CharacterSimple {
    Visible(bool),
    Frozen(bool),
    CanBeHit(bool),
    Locked(bool),
}

fn need_args(
    command: &str,
    args: &[String],
    min: usize,
    max: usize,
    expected: &str,
) -> Result<(), EntityError> {
    if args.len() < min || args.len() > max {
        return Err(EntityError::WrongArgumentCount {
            command: command.to_owned(),
            expected: expected.to_owned(),
            got: args.len(),
        });
    }
    Ok(())
}

fn split_required_pair<'a>(
    atom: &'a str,
    prefix_len: usize,
) -> Result<(&'a str, &'a str), EntityError> {
    let rest = &atom[prefix_len..];
    let Some((left, right)) = rest.split_once('-') else {
        return Err(EntityError::MalformedPredicate(atom.to_owned()));
    };
    if left.is_empty() || right.is_empty() {
        return Err(EntityError::MalformedPredicate(atom.to_owned()));
    }
    Ok((left, right))
}

fn required_rest<'a>(atom: &'a str, prefix_len: usize) -> Result<&'a str, EntityError> {
    let rest = &atom[prefix_len..];
    if rest.is_empty() {
        return Err(EntityError::MalformedPredicate(atom.to_owned()));
    }
    Ok(rest)
}
