//! Deterministic world interaction: targeting, pickup/drop/examine,
//! containers, doors, and key use.
//!
//! Target selection is nearest-in-range with exact integer squared distance
//! and deterministic tie-breaks. Player inventory/container/door state is
//! reused from the existing entity, inventory, and save systems; removed NWOBJ
//! entity objects are persisted through the `s_live.json` sidecar.

use std::collections::BTreeSet;

use crate::entity::{
    CharacterId, Door, DoorId, DoorState, OBJECT_FLAG_IDENTIFIED, Object, ObjectId, WorldPosition,
};
use crate::inventory::inventory::{put_children, take_children};
use crate::inventory::{AwardOutcome, Inventory, InventoryError, ItemId, ItemInstance, ItemPool};
use crate::save::LiveWorldObjectRemoval;
use crate::session::{GameSession, PlayerInteractOutcome, SessionError, SessionEvent};

/// Maximum raw 24.8 world-unit distance for player world interaction.
pub const WORLD_INTERACT_RANGE: f32 = 1200.0;

/// High-level kind of an interaction target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorldTargetKind {
    Character,
    Object,
    Container,
    WorldItem,
    Door,
    Cart,
}

/// One candidate interaction target in the active map.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldTarget {
    /// Living non-player character.
    Character {
        id: CharacterId,
        name: String,
        position: WorldPosition,
        distance: f32,
    },
    /// Entity object from the active map/NWOBJ data.
    Object {
        id: ObjectId,
        name: String,
        item_type: String,
        display_name: String,
        position: WorldPosition,
        distance: f32,
        is_container: bool,
        item_count: usize,
    },
    /// Item-pool world item tagged to the active map (for example a dropped
    /// item or a world container from save/script state).
    WorldItem {
        id: ItemId,
        object_id: String,
        name: String,
        display_name: String,
        position: WorldPosition,
        distance: f32,
        is_container: bool,
        item_count: usize,
    },
    /// Door from the active map.
    Door {
        id: DoorId,
        name: String,
        position: WorldPosition,
        distance: f32,
        state: DoorState,
    },
    /// Cart from the active map (`rtr.dat` position or moved by `MoveCart`).
    Cart {
        id: i32,
        name: String,
        position: WorldPosition,
        distance: f32,
    },
}

impl WorldTarget {
    /// Target kind used for selection priority and rendering.
    pub fn kind(&self) -> WorldTargetKind {
        match self {
            Self::Character { .. } => WorldTargetKind::Character,
            Self::Object {
                is_container: true, ..
            } => WorldTargetKind::Container,
            Self::Object { .. } => WorldTargetKind::Object,
            Self::WorldItem {
                is_container: true, ..
            } => WorldTargetKind::Container,
            Self::WorldItem { .. } => WorldTargetKind::WorldItem,
            Self::Door { .. } => WorldTargetKind::Door,
            Self::Cart { .. } => WorldTargetKind::Cart,
        }
    }

    /// Stable instance name (script ID, object name, item name, door name, or
    /// cart name).
    pub fn name(&self) -> &str {
        match self {
            Self::Character { name, .. }
            | Self::Object { name, .. }
            | Self::WorldItem { name, .. }
            | Self::Door { name, .. }
            | Self::Cart { name, .. } => name,
        }
    }

    /// Readable item/target label for status and rendering.
    pub fn display_name(&self) -> &str {
        match self {
            Self::Character { name, .. } | Self::Door { name, .. } | Self::Cart { name, .. } => {
                name
            }
            Self::Object { display_name, .. } | Self::WorldItem { display_name, .. } => {
                display_name
            }
        }
    }

    /// World position used for distance and marker projection.
    pub fn position(&self) -> WorldPosition {
        match self {
            Self::Character { position, .. }
            | Self::Object { position, .. }
            | Self::WorldItem { position, .. }
            | Self::Door { position, .. }
            | Self::Cart { position, .. } => *position,
        }
    }

    /// Raw 24.8 world-unit distance from the player when selected.
    pub fn distance(&self) -> f32 {
        match self {
            Self::Character { distance, .. }
            | Self::Object { distance, .. }
            | Self::WorldItem { distance, .. }
            | Self::Door { distance, .. }
            | Self::Cart { distance, .. } => *distance,
        }
    }

    /// True for entity objects and world-item containers.
    pub fn is_container(&self) -> bool {
        matches!(
            self,
            Self::Object {
                is_container: true,
                ..
            } | Self::WorldItem {
                is_container: true,
                ..
            }
        )
    }
}

/// Reference to an open/searched container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContainerRef {
    /// Entity/NWOBJ object container.
    EntityObject(ObjectId),
    /// Item-pool container item in the world.
    WorldItem(ItemId),
}

/// Reference to one contained entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContainerSlotRef {
    Object(ObjectId),
    Item(ItemId),
}

/// One container entry as shown to UI/tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerItemView {
    pub slot: ContainerSlotRef,
    pub item_type: String,
    pub name: String,
    pub count: u16,
    pub is_container: bool,
}

/// Snapshot of one searched container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerView {
    pub container: ContainerRef,
    pub name: String,
    pub display_name: String,
    pub items: Vec<ContainerItemView>,
}

/// Result of a world interaction action.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldInteractionOutcome {
    NoTarget {
        range: f32,
    },
    NoPlayer,
    PlayerDead,
    Talked {
        target_name: String,
        topic: String,
    },
    PickedUp {
        name: String,
        item_type: String,
        item: ItemId,
        count: u16,
    },
    Dropped {
        name: String,
        item_type: String,
        item: ItemId,
    },
    Examined {
        name: String,
        description: String,
    },
    ContainerOpened {
        view: ContainerView,
    },
    TookItem {
        container: ContainerRef,
        container_name: String,
        item_type: String,
        item: ItemId,
        count: u16,
    },
    TookAll {
        container: ContainerRef,
        container_name: String,
        taken: Vec<ContainerItemView>,
        remaining: usize,
    },
    DoorOpened {
        name: String,
        state: DoorState,
        used_key: Option<String>,
    },
    DoorClosed {
        name: String,
        state: DoorState,
    },
    DoorLocked {
        name: String,
        key_hint: Option<String>,
    },
    DoorUnlocked {
        name: String,
        state: DoorState,
        key: String,
    },
    CartBoarded {
        id: i32,
        name: String,
    },
    CartLeft {
        id: i32,
        name: String,
    },
    OutOfRange {
        name: String,
        range: f32,
    },
    InventoryFull {
        item_type: String,
    },
    Failed {
        message: String,
    },
}

impl WorldInteractionOutcome {
    /// Human-readable status line for windowed feedback.
    pub fn message(&self) -> String {
        match self {
            Self::NoTarget { .. } => "Nothing nearby to interact with".to_owned(),
            Self::NoPlayer => "No player character to interact with".to_owned(),
            Self::PlayerDead => "Cannot interact while the player is dead".to_owned(),
            Self::Talked { target_name, .. } => format!("Talking to {target_name}"),
            Self::PickedUp {
                item_type, count, ..
            } => {
                if *count > 1 {
                    format!("Picked up {item_type} x{count}")
                } else {
                    format!("Picked up {item_type}")
                }
            }
            Self::Dropped { item_type, .. } => format!("Dropped {item_type}"),
            Self::Examined { name, description } => {
                if description.is_empty() {
                    format!("Examined {name}")
                } else {
                    format!("Examined {name}: {description}")
                }
            }
            Self::ContainerOpened { view } => {
                if view.items.is_empty() {
                    format!("Searched {}: empty", view.display_name)
                } else {
                    let summary = view
                        .items
                        .iter()
                        .take(4)
                        .map(|item| {
                            if item.count > 1 {
                                format!("{} x{}", item.item_type, item.count)
                            } else {
                                item.item_type.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    let more = view.items.len().saturating_sub(4);
                    if more > 0 {
                        format!("Searched {}: {summary}, +{more} more", view.display_name)
                    } else {
                        format!("Searched {}: {summary}", view.display_name)
                    }
                }
            }
            Self::TookItem {
                container_name,
                item_type,
                count,
                ..
            } => {
                if *count > 1 {
                    format!("Took {item_type} x{count} from {container_name}")
                } else {
                    format!("Took {item_type} from {container_name}")
                }
            }
            Self::TookAll {
                container_name,
                taken,
                remaining,
                ..
            } => {
                if taken.is_empty() && *remaining > 0 {
                    format!("Could not take anything from {container_name} (backpack full)")
                } else if taken.is_empty() {
                    format!("{container_name} is empty")
                } else if *remaining > 0 {
                    format!(
                        "Took {} item(s) from {container_name}; {remaining} remain",
                        taken.len()
                    )
                } else {
                    format!("Took {} item(s) from {container_name}", taken.len())
                }
            }
            Self::DoorOpened { name, used_key, .. } => match used_key {
                Some(key) => format!("Opened {name} with {key}"),
                None => format!("Opened {name}"),
            },
            Self::DoorClosed { name, .. } => format!("Closed {name}"),
            Self::DoorLocked { name, key_hint } => match key_hint {
                Some(key) => format!("{name} is locked (needs {key})"),
                None => format!("{name} is locked"),
            },
            Self::DoorUnlocked { name, key, .. } => format!("Unlocked {name} with {key}"),
            Self::CartBoarded { name, .. } => format!("Boarded {name}"),
            Self::CartLeft { name, .. } => format!("Left {name}"),
            Self::OutOfRange { name, .. } => format!("{name} is out of interaction range"),
            Self::InventoryFull { item_type } => {
                format!("Cannot pick up {item_type}: backpack is full")
            }
            Self::Failed { message } => message.clone(),
        }
    }
}

impl GameSession {
    // ------------------------------------------------------------------
    // Target selection and state
    // ------------------------------------------------------------------

    /// Current selected/nearest interaction target for rendering and input.
    pub fn world_target(&self) -> Option<&WorldTarget> {
        self.world_target.as_ref()
    }

    /// Currently searched container view, if any.
    pub fn open_container(&self) -> Option<&ContainerView> {
        self.open_container.as_ref()
    }

    /// Clear the transient target/container selection state.
    pub fn clear_world_interaction_state(&mut self) {
        self.world_target = None;
        self.open_container = None;
    }

    /// Recompute and store the nearest interaction target in range.
    pub fn refresh_world_target(&mut self) -> Option<WorldTarget> {
        let target = self.nearest_world_target();
        self.world_target = target.clone();
        target
    }

    /// Nearest interactable target within [`WORLD_INTERACT_RANGE`].
    pub fn nearest_world_target(&self) -> Option<WorldTarget> {
        self.targets_within(WORLD_INTERACT_RANGE).into_iter().next()
    }

    /// All interactable targets in range, nearest first with deterministic
    /// tie-breaks (kind priority, then stable numeric ID).
    pub fn world_targets_in_range(&self) -> Vec<WorldTarget> {
        self.targets_within(WORLD_INTERACT_RANGE)
    }

    fn targets_within(&self, range: f32) -> Vec<WorldTarget> {
        let Some(player) = self.entities.find_character_by_name("P") else {
            return Vec::new();
        };
        if !player.is_alive() {
            return Vec::new();
        }
        let player_pos = player.position;
        let Some(level) = self.active_level() else {
            return Vec::new();
        };
        if !range.is_finite() || range < 0.0 {
            return Vec::new();
        }
        let max_sq = f64::from(range) * f64::from(range);
        let mut candidates: Vec<(i64, u8, u32, WorldTarget)> = Vec::new();

        // Living NPCs.
        for character in self.entities.characters() {
            if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
                continue;
            }
            let dist_sq = raw_distance_sq(player_pos, character.position);
            if (dist_sq as f64) > max_sq {
                continue;
            }
            candidates.push((
                dist_sq,
                0,
                character.id.0,
                WorldTarget::Character {
                    id: character.id,
                    name: character.script_id.clone(),
                    position: character.position,
                    distance: distance_from_sq(dist_sq),
                },
            ));
        }

        // Entity objects from NWOBJ on the active map (top-level only).
        for object in self.entities.objects() {
            if !object.map.eq_ignore_ascii_case(&level) {
                continue;
            }
            let position = WorldPosition::new(object.x, object.y, i32::from(object.z));
            let dist_sq = raw_distance_sq(player_pos, position);
            if (dist_sq as f64) > max_sq {
                continue;
            }
            let is_container = self.object_is_container(object);
            let item_count = object.child_ids().len();
            let display_name = self.display_name_for_type(&object.item_type);
            candidates.push((
                dist_sq,
                3,
                object.id.0,
                WorldTarget::Object {
                    id: object.id,
                    name: object.name.clone(),
                    item_type: object.item_type.clone(),
                    display_name,
                    position,
                    distance: distance_from_sq(dist_sq),
                    is_container,
                    item_count,
                },
            ));
        }

        // Item-pool world items tagged with the active map.
        let referenced = self.referenced_item_ids();
        for (id, instance) in self.items.iter_active() {
            if !instance.tag.eq_ignore_ascii_case(&level) || referenced.contains(&id) {
                continue;
            }
            let position = WorldPosition::new(
                instance.world_x,
                instance.world_y,
                i32::from(instance.world_z),
            );
            let dist_sq = raw_distance_sq(player_pos, position);
            if (dist_sq as f64) > max_sq {
                continue;
            }
            let (object_id, display_name) = self.item_display_names(instance);
            let is_container = instance.capacity > 0 || !instance.children.is_empty();
            let item_count = instance
                .children
                .slots()
                .iter()
                .filter(|slot| slot.is_some())
                .count();
            candidates.push((
                dist_sq,
                4,
                id.0,
                WorldTarget::WorldItem {
                    id,
                    object_id,
                    name: instance.name.clone(),
                    display_name,
                    position,
                    distance: distance_from_sq(dist_sq),
                    is_container,
                    item_count,
                },
            ));
        }

        // Doors on the active map.
        for door in self.entities.doors() {
            if !door.map.eq_ignore_ascii_case(&level) || door.is_not_a_door() {
                continue;
            }
            let Some(position) = door_world_position(door, player_pos) else {
                continue;
            };
            let dist_sq = raw_distance_sq(player_pos, position);
            if (dist_sq as f64) > max_sq {
                continue;
            }
            candidates.push((
                dist_sq,
                1,
                door.id.0,
                WorldTarget::Door {
                    id: door.id,
                    name: door.name.clone(),
                    position,
                    distance: distance_from_sq(dist_sq),
                    state: door.state,
                },
            ));
        }

        // Carts on the active map with a known position.
        for (&cart_id, cart) in &self.presentation.carts {
            let Some((x, y)) = cart.position else {
                continue;
            };
            let z = self
                .world
                .as_ref()
                .and_then(|world| world.height_at(x, y))
                .unwrap_or(0);
            let position = WorldPosition::new(
                x.clamp(0, i32::from(u16::MAX)) as u16,
                y.clamp(0, i32::from(u16::MAX)) as u16,
                z,
            );
            let dist_sq = raw_distance_sq(player_pos, position);
            if (dist_sq as f64) > max_sq {
                continue;
            }
            candidates.push((
                dist_sq,
                2,
                cart_id.max(0) as u32,
                WorldTarget::Cart {
                    id: cart_id,
                    name: super::traversal::cart_name(cart_id),
                    position,
                    distance: distance_from_sq(dist_sq),
                },
            ));
        }

        candidates.sort_by_key(|(dist_sq, priority, id, _)| (*dist_sq, *priority, *id));
        candidates
            .into_iter()
            .map(|(_, _, _, target)| target)
            .collect()
    }

    fn object_is_container(&self, object: &Object) -> bool {
        object.child_slot_count > 0
            || !object.child_ids().is_empty()
            || self
                .item_db
                .find(&object.item_type)
                .is_some_and(|def| def.is_container())
    }

    fn display_name_for_type(&self, item_type: &str) -> String {
        self.item_db
            .find(item_type)
            .map(|def| def.id.clone())
            .unwrap_or_else(|| item_type.to_owned())
    }

    fn item_display_names(&self, instance: &ItemInstance) -> (String, String) {
        if let Some(def) = self.item_db.get(instance.def_ref) {
            (def.id.clone(), def.id.clone())
        } else {
            (instance.name.clone(), instance.name.clone())
        }
    }

    fn referenced_item_ids(&self) -> BTreeSet<ItemId> {
        let mut referenced = BTreeSet::new();
        for entry in &self.inventory.characters {
            collect_inventory_refs(&self.items, &entry.inventory.backpack, &mut referenced, 0);
            let equipment = &entry.inventory.equipment;
            for id in [
                equipment.held,
                equipment.equipped_mirror,
                equipment.left_hand,
            ]
            .into_iter()
            .flatten()
            .chain(equipment.slots.iter().flatten().copied())
            {
                referenced.insert(id);
            }
        }
        for (_, instance) in self.items.iter_active() {
            collect_child_refs(&self.items, &instance.children, &mut referenced, 0);
        }
        referenced
    }

    // ------------------------------------------------------------------
    // Unified interaction entry points
    // ------------------------------------------------------------------

    /// Interact with the nearest target in range: NPC talk, door use, loose
    /// item pickup, or container search/open. Deterministic and collision-safe
    /// through the raw world-distance range gate.
    pub fn interact_nearest_world(&mut self) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Some(target) = self.nearest_world_target() else {
            self.world_target = None;
            return WorldInteractionOutcome::NoTarget {
                range: WORLD_INTERACT_RANGE,
            };
        };
        self.world_target = Some(target.clone());
        let outcome = self.interact_with_world_target(&target);
        self.world_target = self.nearest_world_target();
        outcome
    }

    /// Execute the default interaction for one concrete target.
    pub fn interact_with_world_target(&mut self, target: &WorldTarget) -> WorldInteractionOutcome {
        let target = target.clone();
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Some(player) = self.entities.find_character_by_name("P") else {
            return WorldInteractionOutcome::NoPlayer;
        };
        let dist_sq = raw_distance_sq(player.position, target.position());
        let max_sq = f64::from(WORLD_INTERACT_RANGE) * f64::from(WORLD_INTERACT_RANGE);
        if (dist_sq as f64) > max_sq {
            return WorldInteractionOutcome::OutOfRange {
                name: target.display_name().to_owned(),
                range: WORLD_INTERACT_RANGE,
            };
        }
        match target {
            WorldTarget::Character { name, .. } => match self.interact_with(&name) {
                PlayerInteractOutcome::Interacted {
                    target_name, topic, ..
                } => WorldInteractionOutcome::Talked { target_name, topic },
                PlayerInteractOutcome::NoTargetInRange { range } => {
                    WorldInteractionOutcome::NoTarget { range }
                }
                PlayerInteractOutcome::UnknownTarget { name } => WorldInteractionOutcome::Failed {
                    message: format!("Unknown target '{name}'"),
                },
                PlayerInteractOutcome::TargetDead { target_name, .. } => {
                    WorldInteractionOutcome::Failed {
                        message: format!("{target_name} is not alive"),
                    }
                }
                PlayerInteractOutcome::TargetOutOfRange { target_name, .. } => {
                    WorldInteractionOutcome::OutOfRange {
                        name: target_name,
                        range: WORLD_INTERACT_RANGE,
                    }
                }
                PlayerInteractOutcome::NoPlayer => WorldInteractionOutcome::NoPlayer,
                PlayerInteractOutcome::PlayerDead => WorldInteractionOutcome::PlayerDead,
                PlayerInteractOutcome::Failed { message } => {
                    WorldInteractionOutcome::Failed { message }
                }
            },
            WorldTarget::Object { id, name, .. } => {
                if self.entities.object(id).is_err() {
                    return WorldInteractionOutcome::Failed {
                        message: format!("Object '{name}' is no longer present"),
                    };
                }
                if self
                    .entities
                    .object(id)
                    .map(|object| self.object_is_container(object))
                    .unwrap_or(false)
                {
                    self.open_container_object(id)
                } else {
                    self.pickup_object(id)
                }
            }
            WorldTarget::WorldItem { id, name, .. } => {
                if !self.items.is_active(id) {
                    return WorldInteractionOutcome::Failed {
                        message: format!("Item '{name}' is no longer present"),
                    };
                }
                if self
                    .items
                    .get_active(id)
                    .map(|instance| instance.capacity > 0 || !instance.children.is_empty())
                    .unwrap_or(false)
                {
                    self.open_container_world_item(id)
                } else {
                    self.pickup_world_item(id)
                }
            }
            WorldTarget::Door { id, name, .. } => {
                if self.entities.door(id).is_err() {
                    return WorldInteractionOutcome::Failed {
                        message: format!("Door '{name}' is no longer present"),
                    };
                }
                self.interact_with_door(id)
            }
            WorldTarget::Cart { id, .. } => self.interact_with_cart(id),
        }
    }

    /// Board or leave a cart within interaction range. While riding, player
    /// movement and script `MoveCart` moves carry the player with the cart.
    pub fn interact_with_cart(&mut self, cart_id: i32) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let name = super::traversal::cart_name(cart_id);
        let Some((x, y)) = self.cart_position(cart_id) else {
            return WorldInteractionOutcome::Failed {
                message: format!("Cart '{name}' is no longer present"),
            };
        };
        if self.riding_cart == Some(cart_id) {
            self.riding_cart = None;
            if let Ok(player) = self.entities.character_by_name_mut("P") {
                let player_id = player.id;
                self.mark_character_discontinuity(player_id);
            }
            return WorldInteractionOutcome::CartLeft { id: cart_id, name };
        }
        let position = {
            let z = self
                .world
                .as_ref()
                .and_then(|world| world.height_at(x, y))
                .unwrap_or(0);
            WorldPosition::new(
                x.clamp(0, i32::from(u16::MAX)) as u16,
                y.clamp(0, i32::from(u16::MAX)) as u16,
                z,
            )
        };
        if let Some(outcome) = self.player_distance_outcome(&name, position) {
            return outcome;
        }
        self.riding_cart = Some(cart_id);
        if let Ok(player) = self.entities.character_by_name_mut("P") {
            let player_id = player.id;
            player.position = position;
            self.mark_character_discontinuity(player_id);
        }
        self.sync_ai_from_entities();
        WorldInteractionOutcome::CartBoarded { id: cart_id, name }
    }

    fn require_living_player(&self) -> Result<(), WorldInteractionOutcome> {
        let Some(player) = self.entities.find_character_by_name("P") else {
            return Err(WorldInteractionOutcome::NoPlayer);
        };
        if !player.is_alive() {
            return Err(WorldInteractionOutcome::PlayerDead);
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // Examine
    // ------------------------------------------------------------------

    /// Examine the nearest target in range and mark it examined/identified.
    pub fn examine_nearest_world(&mut self) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Some(target) = self.nearest_world_target() else {
            self.world_target = None;
            return WorldInteractionOutcome::NoTarget {
                range: WORLD_INTERACT_RANGE,
            };
        };
        self.world_target = Some(target.clone());
        self.examine_world_target(&target)
    }

    /// Examine one concrete target.
    pub fn examine_world_target(&mut self, target: &WorldTarget) -> WorldInteractionOutcome {
        match target {
            WorldTarget::Object { id, .. } => self.examine_object(*id),
            WorldTarget::WorldItem { id, .. } => self.examine_world_item(*id),
            WorldTarget::Door { id, .. } => {
                let Ok(door) = self.entities.door(*id) else {
                    return WorldInteractionOutcome::Failed {
                        message: "door is no longer present".to_owned(),
                    };
                };
                let keys = if door.keys.is_empty() {
                    "no key".to_owned()
                } else {
                    format!("keys: {}", door.keys.join(", "))
                };
                WorldInteractionOutcome::Examined {
                    name: door.name.clone(),
                    description: format!("door, {:?}, {keys}", door.state),
                }
            }
            WorldTarget::Character { name, .. } => WorldInteractionOutcome::Examined {
                name: name.clone(),
                description: "character".to_owned(),
            },
            WorldTarget::Cart {
                id, name, position, ..
            } => {
                let riding = self.riding_cart == Some(*id);
                let description = if riding {
                    format!("cart, ridden, at ({}, {})", position.x, position.y)
                } else {
                    format!("cart, at ({}, {})", position.x, position.y)
                };
                WorldInteractionOutcome::Examined {
                    name: name.clone(),
                    description,
                }
            }
        }
    }

    /// Examine an entity/NWOBJ object and mark it identified.
    pub fn examine_object(&mut self, object_id: ObjectId) -> WorldInteractionOutcome {
        let Ok(object) = self.entities.object(object_id) else {
            return WorldInteractionOutcome::Failed {
                message: "object is no longer present".to_owned(),
            };
        };
        let name = self.display_name_for_type(&object.item_type);
        let is_container = self.object_is_container(object);
        let count = object.stack_count;
        let children = object.child_ids().len();
        let instance = object.name.clone();
        if let Ok(object) = self.entities.object_mut(object_id) {
            object.flags |= OBJECT_FLAG_IDENTIFIED;
        }
        let mut description = if is_container {
            format!("container, {children} item(s)")
        } else if count > 1 {
            format!("item x{count}")
        } else {
            "item".to_owned()
        };
        if !instance.eq_ignore_ascii_case(&name) {
            description.push_str(&format!(" [{instance}]"));
        }
        WorldInteractionOutcome::Examined { name, description }
    }

    /// Examine a world item-pool item and set its examined flag.
    pub fn examine_world_item(&mut self, item_id: ItemId) -> WorldInteractionOutcome {
        let Ok(instance) = self.items.get_active(item_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "item is no longer present".to_owned(),
            };
        };
        let (object_id, name) = self.item_display_names(&instance);
        if let Ok(instance) = self.items.get_mut(item_id) {
            instance.set_examined(true);
        }
        let description = if instance.capacity > 0 {
            format!(
                "container, {} item(s) [{}]",
                instance
                    .children
                    .slots()
                    .iter()
                    .filter(|slot| slot.is_some())
                    .count(),
                instance.name
            )
        } else if instance.stack_count > 1 {
            format!("item x{} [{}]", instance.stack_count, instance.name)
        } else {
            format!("item [{}]", instance.name)
        };
        let _ = object_id;
        WorldInteractionOutcome::Examined { name, description }
    }

    /// Examine a matching item in a character's backpack and set its examined
    /// bit.
    pub fn examine_inventory_item(
        &mut self,
        character: &str,
        object_id: &str,
    ) -> WorldInteractionOutcome {
        let found = {
            let Some(inventory) = self.inventory.find(character) else {
                return WorldInteractionOutcome::Failed {
                    message: format!("unknown character '{character}'"),
                };
            };
            inventory
                .backpack
                .find_by_id_recursive(&self.items, &self.item_db, object_id)
        };
        let item_id = match found {
            Ok(Some(item_id)) => item_id,
            Ok(None) => {
                return WorldInteractionOutcome::Failed {
                    message: format!("item '{object_id}' is not in the backpack"),
                };
            }
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: format!("unknown item '{object_id}': {error}"),
                };
            }
        };
        let (name, count) = self
            .items
            .get_active(item_id)
            .ok()
            .map(|instance| (self.item_display_names(instance).1, instance.stack_count))
            .unwrap_or_else(|| (object_id.to_owned(), 1));
        if let Ok(instance) = self.items.get_mut(item_id) {
            instance.set_examined(true);
        }
        WorldInteractionOutcome::Examined {
            name,
            description: if count > 1 {
                format!("inventory item x{count}")
            } else {
                "inventory item".to_owned()
            },
        }
    }

    // ------------------------------------------------------------------
    // Pickup and drop
    // ------------------------------------------------------------------

    /// Pick up a loose entity object (or a whole container object) into the
    /// player backpack, creating item-pool instances for it and its children.
    pub fn pickup_object(&mut self, object_id: ObjectId) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Ok(object) = self.entities.object(object_id) else {
            return WorldInteractionOutcome::Failed {
                message: "object is no longer present".to_owned(),
            };
        };
        let object_position = WorldPosition::new(object.x, object.y, i32::from(object.z));
        let object_name = object.name.clone();
        let object_type = object.item_type.clone();
        let out_of_range = self.player_distance_outcome(&object_name, object_position);
        if let Some(outcome) = out_of_range {
            return outcome;
        }
        let (item_id, item_type, count) = match self.build_pool_item_from_object(object_id) {
            Ok(value) => value,
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: format!("cannot pick up {object_name}: {error}"),
                };
            }
        };
        match self.award_pool_item_to_player(item_id) {
            Ok(_) => {
                self.sync_inventory_gold_to_entities();
                let removed_parent = self.find_parent_object_name(object_id).unwrap_or_default();
                if let Err(error) = self.entities.despawn_object(object_id) {
                    self.discard_pool_item_tree(item_id);
                    return WorldInteractionOutcome::Failed {
                        message: format!("cannot remove {object_name}: {error}"),
                    };
                }
                self.record_world_object_removed(
                    &object_name,
                    &object_type,
                    object_position.x,
                    object_position.y,
                    &removed_parent,
                );
                self.open_container = None;
                WorldInteractionOutcome::PickedUp {
                    name: object_name,
                    item_type,
                    item: item_id,
                    count,
                }
            }
            Err(InventoryError::InventoryFull { .. }) => {
                self.discard_pool_item_tree(item_id);
                WorldInteractionOutcome::InventoryFull { item_type }
            }
            Err(error) => {
                self.discard_pool_item_tree(item_id);
                WorldInteractionOutcome::Failed {
                    message: format!("cannot pick up {object_name}: {error}"),
                }
            }
        }
    }

    /// Pick up a world item-pool item into the player backpack.
    pub fn pickup_world_item(&mut self, item_id: ItemId) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Ok(instance) = self.items.get_active(item_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "item is no longer present".to_owned(),
            };
        };
        let position = WorldPosition::new(
            instance.world_x,
            instance.world_y,
            i32::from(instance.world_z),
        );
        let (_, item_type) = self.item_display_names(&instance);
        if let Some(outcome) = self.player_distance_outcome(&item_type, position) {
            return outcome;
        }
        let name = instance.name.clone();
        let count = instance.stack_count;
        match self.award_pool_item_to_player(item_id) {
            Ok(_) => {
                if let Ok(instance) = self.items.get_mut(item_id) {
                    if instance.is_active() {
                        instance.tag = "new".to_owned();
                        instance.world_x = 0;
                        instance.world_y = 0;
                        instance.world_z = 0;
                        instance.cell_next = None;
                    }
                }
                self.sync_inventory_gold_to_entities();
                WorldInteractionOutcome::PickedUp {
                    name,
                    item_type,
                    item: item_id,
                    count,
                }
            }
            Err(InventoryError::InventoryFull { .. }) => {
                WorldInteractionOutcome::InventoryFull { item_type }
            }
            Err(error) => WorldInteractionOutcome::Failed {
                message: format!("cannot pick up {item_type}: {error}"),
            },
        }
    }

    /// Drop the first matching backpack item of `character` into the active
    /// map at the character's position.
    pub fn drop_inventory_item(
        &mut self,
        character: &str,
        object_id: &str,
    ) -> WorldInteractionOutcome {
        let Some(character_position) = self
            .entities
            .find_character_by_name(character)
            .map(|character| character.position)
        else {
            return WorldInteractionOutcome::Failed {
                message: format!("unknown character '{character}'"),
            };
        };
        let found = {
            let Some(inventory) = self.inventory.find(character) else {
                return WorldInteractionOutcome::Failed {
                    message: format!("unknown character '{character}'"),
                };
            };
            inventory
                .backpack
                .find_by_id_recursive(&self.items, &self.item_db, object_id)
        };
        let item_id = match found {
            Ok(Some(item_id)) => item_id,
            Ok(None) => {
                return WorldInteractionOutcome::Failed {
                    message: format!("item '{object_id}' is not in the backpack"),
                };
            }
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: format!("unknown item '{object_id}': {error}"),
                };
            }
        };
        self.drop_item_id(character, item_id, character_position)
    }

    /// Drop the first populated top-level backpack slot for `character`.
    pub fn drop_first_inventory_item(&mut self, character: &str) -> WorldInteractionOutcome {
        let Some(character_position) = self
            .entities
            .find_character_by_name(character)
            .map(|character| character.position)
        else {
            return WorldInteractionOutcome::Failed {
                message: format!("unknown character '{character}'"),
            };
        };
        let Some(item_id) = self
            .inventory
            .find(character)
            .and_then(|inventory| inventory.backpack.slots().iter().flatten().copied().next())
        else {
            return WorldInteractionOutcome::Failed {
                message: "nothing in the backpack to drop".to_owned(),
            };
        };
        self.drop_item_id(character, item_id, character_position)
    }

    /// Drop one specific backpack item by pool ID.
    pub fn drop_item_id(
        &mut self,
        character: &str,
        item_id: ItemId,
        character_position: WorldPosition,
    ) -> WorldInteractionOutcome {
        let Some(level) = self.active_level() else {
            return WorldInteractionOutcome::Failed {
                message: "no active map".to_owned(),
            };
        };
        let Ok(instance) = self.items.get_active(item_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "item is not active".to_owned(),
            };
        };
        let name = instance.name.clone();
        let (_, item_type) = self.item_display_names(&instance);
        {
            let Some(inventory) = self.inventory.find_mut(character) else {
                return WorldInteractionOutcome::Failed {
                    message: format!("unknown character '{character}'"),
                };
            };
            if let Err(error) = inventory
                .backpack
                .remove_item_recursive(&mut self.items, item_id)
            {
                return WorldInteractionOutcome::Failed {
                    message: format!("cannot remove {item_type}: {error}"),
                };
            }
            inventory.equipment.clear_item_references(item_id);
        }
        let height = self
            .world
            .as_ref()
            .and_then(|world| {
                world.height_at(
                    i32::from(character_position.x),
                    i32::from(character_position.y),
                )
            })
            .unwrap_or(character_position.z)
            .clamp(0, i32::from(u16::MAX)) as u16;
        if let Ok(instance) = self.items.get_mut(item_id) {
            instance.tag = level;
            instance.world_x = character_position.x;
            instance.world_y = character_position.y;
            instance.world_z = height;
            instance.slot_index = 0;
            instance.cell_next = None;
        }
        WorldInteractionOutcome::Dropped {
            name,
            item_type,
            item: item_id,
        }
    }

    // ------------------------------------------------------------------
    // Containers
    // ------------------------------------------------------------------

    /// Search/open an entity object container and return its contents.
    pub fn open_container_object(&mut self, object_id: ObjectId) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Ok(object) = self.entities.object(object_id) else {
            return WorldInteractionOutcome::Failed {
                message: "container is no longer present".to_owned(),
            };
        };
        if !self.object_is_container(object) {
            return WorldInteractionOutcome::Failed {
                message: format!("{} is not a container", object.name),
            };
        }
        let position = WorldPosition::new(object.x, object.y, i32::from(object.z));
        let display_name = self.display_name_for_type(&object.item_type);
        if let Some(outcome) = self.player_distance_outcome(&display_name, position) {
            return outcome;
        }
        match self.container_view(ContainerRef::EntityObject(object_id)) {
            Ok(view) => {
                self.open_container = Some(view.clone());
                WorldInteractionOutcome::ContainerOpened { view }
            }
            Err(error) => WorldInteractionOutcome::Failed {
                message: error.to_string(),
            },
        }
    }

    /// Search/open a world item-pool container and return its contents.
    pub fn open_container_world_item(&mut self, item_id: ItemId) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Ok(instance) = self.items.get_active(item_id) else {
            return WorldInteractionOutcome::Failed {
                message: "container is no longer present".to_owned(),
            };
        };
        if instance.capacity == 0 && instance.children.is_empty() {
            return WorldInteractionOutcome::Failed {
                message: format!("{} is not a container", instance.name),
            };
        }
        let position = WorldPosition::new(
            instance.world_x,
            instance.world_y,
            i32::from(instance.world_z),
        );
        let (_, display_name) = self.item_display_names(instance);
        if let Some(outcome) = self.player_distance_outcome(&display_name, position) {
            return outcome;
        }
        match self.container_view(ContainerRef::WorldItem(item_id)) {
            Ok(view) => {
                self.open_container = Some(view.clone());
                WorldInteractionOutcome::ContainerOpened { view }
            }
            Err(error) => WorldInteractionOutcome::Failed {
                message: error.to_string(),
            },
        }
    }

    /// Read the current contents of a container without changing selection.
    pub fn container_view(&self, container: ContainerRef) -> Result<ContainerView, SessionError> {
        match container {
            ContainerRef::EntityObject(object_id) => self.entity_container_view(object_id),
            ContainerRef::WorldItem(item_id) => self.world_item_container_view(item_id),
        }
    }

    fn entity_container_view(&self, object_id: ObjectId) -> Result<ContainerView, SessionError> {
        let object = self
            .entities
            .object(object_id)
            .map_err(SessionError::Entity)?;
        let display_name = self.display_name_for_type(&object.item_type);
        let mut items = Vec::new();
        for child_id in object.child_ids() {
            let Ok(child) = self.entities.object(child_id) else {
                continue;
            };
            items.push(ContainerItemView {
                slot: ContainerSlotRef::Object(child_id),
                item_type: self.display_name_for_type(&child.item_type),
                name: child.name.clone(),
                count: child.stack_count,
                is_container: self.object_is_container(child),
            });
        }
        Ok(ContainerView {
            container: ContainerRef::EntityObject(object_id),
            name: object.name.clone(),
            display_name,
            items,
        })
    }

    fn world_item_container_view(&self, item_id: ItemId) -> Result<ContainerView, SessionError> {
        let instance = self
            .items
            .get_active(item_id)
            .map_err(SessionError::Inventory)?;
        let (_, display_name) = self.item_display_names(instance);
        let mut items = Vec::new();
        for slot in instance.children.slots().iter().flatten() {
            let Ok(child) = self.items.get_active(*slot) else {
                continue;
            };
            let (child_type, _) = self.item_display_names(child);
            items.push(ContainerItemView {
                slot: ContainerSlotRef::Item(*slot),
                item_type: child_type,
                name: child.name.clone(),
                count: child.stack_count,
                is_container: child.capacity > 0 || !child.children.is_empty(),
            });
        }
        Ok(ContainerView {
            container: ContainerRef::WorldItem(item_id),
            name: instance.name.clone(),
            display_name,
            items,
        })
    }

    /// Take one container entry by zero-based position in the current view.
    pub fn take_container_index(
        &mut self,
        container: ContainerRef,
        index: usize,
    ) -> WorldInteractionOutcome {
        let view = match self.container_view(container) {
            Ok(view) => view,
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: error.to_string(),
                };
            }
        };
        let Some(item) = view.items.get(index).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: format!(
                    "container {} has no item at index {index}",
                    view.display_name
                ),
            };
        };
        self.take_container_slot(container, item.slot)
    }

    /// Take the first matching container entry by name, item type, or object
    /// name (case-insensitive).
    pub fn take_container_item(
        &mut self,
        container: ContainerRef,
        selector: &str,
    ) -> WorldInteractionOutcome {
        let view = match self.container_view(container) {
            Ok(view) => view,
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: error.to_string(),
                };
            }
        };
        let found = view.items.iter().find(|item| {
            item.name.eq_ignore_ascii_case(selector)
                || item.item_type.eq_ignore_ascii_case(selector)
        });
        let Some(item) = found.cloned() else {
            return WorldInteractionOutcome::Failed {
                message: format!(
                    "no '{selector}' in {} (found: {})",
                    view.display_name,
                    if view.items.is_empty() {
                        "empty".to_owned()
                    } else {
                        view.items
                            .iter()
                            .map(|entry| entry.item_type.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                ),
            };
        };
        self.take_container_slot(container, item.slot)
    }

    /// Take every item from a container, stopping safely if the backpack
    /// becomes full.
    pub fn take_all_from_container(&mut self, container: ContainerRef) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let mut taken = Vec::new();
        let container_name = match self.container_view(container) {
            Ok(view) => view.display_name,
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: error.to_string(),
                };
            }
        };
        loop {
            let view = match self.container_view(container) {
                Ok(view) => view,
                Err(error) => {
                    return WorldInteractionOutcome::Failed {
                        message: error.to_string(),
                    };
                }
            };
            let Some(next) = view.items.first().cloned() else {
                break;
            };
            match self.take_container_slot(container, next.slot) {
                WorldInteractionOutcome::TookItem { .. } => {
                    taken.push(next);
                }
                other => {
                    if taken.is_empty() {
                        return other;
                    }
                    let remaining = self
                        .container_view(container)
                        .map(|view| view.items.len())
                        .unwrap_or(0);
                    return WorldInteractionOutcome::TookAll {
                        container,
                        container_name,
                        taken,
                        remaining,
                    };
                }
            }
        }
        let remaining = self
            .container_view(container)
            .map(|view| view.items.len())
            .unwrap_or(0);
        WorldInteractionOutcome::TookAll {
            container,
            container_name,
            taken,
            remaining,
        }
    }

    /// Alias for [`GameSession::take_all_from_container`].
    pub fn loot_container(&mut self, container: ContainerRef) -> WorldInteractionOutcome {
        self.take_all_from_container(container)
    }

    fn take_container_slot(
        &mut self,
        container: ContainerRef,
        slot: ContainerSlotRef,
    ) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        match (container, slot) {
            (ContainerRef::EntityObject(container_id), ContainerSlotRef::Object(child_id)) => {
                self.take_entity_container_child(container_id, child_id)
            }
            (ContainerRef::WorldItem(container_id), ContainerSlotRef::Item(child_id)) => {
                self.take_world_container_child(container_id, child_id)
            }
            _ => WorldInteractionOutcome::Failed {
                message: "container slot does not belong to that container".to_owned(),
            },
        }
    }

    fn take_entity_container_child(
        &mut self,
        container_id: ObjectId,
        child_id: ObjectId,
    ) -> WorldInteractionOutcome {
        let Ok(container) = self.entities.object(container_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "container is no longer present".to_owned(),
            };
        };
        let Ok(child) = self.entities.object(child_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "container item is no longer present".to_owned(),
            };
        };
        if !container.references_child(child_id) {
            return WorldInteractionOutcome::Failed {
                message: format!("{} is not inside {}", child.name, container.name),
            };
        }
        let container_position =
            WorldPosition::new(container.x, container.y, i32::from(container.z));
        let container_name = self.display_name_for_type(&container.item_type);
        if let Some(outcome) = self.player_distance_outcome(&container_name, container_position) {
            return outcome;
        }
        let (item_id, item_type, count) = match self.build_pool_item_from_object(child_id) {
            Ok(value) => value,
            Err(error) => {
                return WorldInteractionOutcome::Failed {
                    message: format!("cannot take {}: {error}", child.name),
                };
            }
        };
        match self.award_pool_item_to_player(item_id) {
            Ok(_) => {
                self.sync_inventory_gold_to_entities();
                let child_position = WorldPosition::new(child.x, child.y, i32::from(child.z));
                if let Err(error) = self.entities.despawn_object(child_id) {
                    self.discard_pool_item_tree(item_id);
                    return WorldInteractionOutcome::Failed {
                        message: format!("cannot remove {}: {error}", child.name),
                    };
                }
                self.record_world_object_removed(
                    &child.name,
                    &child.item_type,
                    child_position.x,
                    child_position.y,
                    &container.name,
                );
                self.open_container = self
                    .container_view(ContainerRef::EntityObject(container_id))
                    .ok();
                WorldInteractionOutcome::TookItem {
                    container: ContainerRef::EntityObject(container_id),
                    container_name,
                    item_type,
                    item: item_id,
                    count,
                }
            }
            Err(InventoryError::InventoryFull { .. }) => {
                self.discard_pool_item_tree(item_id);
                WorldInteractionOutcome::InventoryFull { item_type }
            }
            Err(error) => {
                self.discard_pool_item_tree(item_id);
                WorldInteractionOutcome::Failed {
                    message: format!("cannot take {}: {error}", child.name),
                }
            }
        }
    }

    fn take_world_container_child(
        &mut self,
        container_id: ItemId,
        child_id: ItemId,
    ) -> WorldInteractionOutcome {
        let Ok(container) = self.items.get_active(container_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "container is no longer present".to_owned(),
            };
        };
        let Ok(child) = self.items.get_active(child_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "container item is no longer present".to_owned(),
            };
        };
        let child_slot = container
            .children
            .slots()
            .iter()
            .position(|slot| *slot == Some(child_id));
        if child_slot.is_none() {
            return WorldInteractionOutcome::Failed {
                message: format!("{} is not inside {}", child.name, container.name),
            };
        }
        let container_position = WorldPosition::new(
            container.world_x,
            container.world_y,
            i32::from(container.world_z),
        );
        let (_, container_name) = self.item_display_names(&container);
        if let Some(outcome) = self.player_distance_outcome(&container_name, container_position) {
            return outcome;
        }
        let (_, item_type) = self.item_display_names(&child);
        let count = child.stack_count;
        match self.award_pool_item_to_player(child_id) {
            Ok(_) => {
                let mut children = match {
                    let GameSession { items, .. } = self;
                    take_children(items, container_id)
                } {
                    Ok(children) => children,
                    Err(error) => {
                        return WorldInteractionOutcome::Failed {
                            message: format!("cannot open container: {error}"),
                        };
                    }
                };
                let slot = children
                    .slots()
                    .iter()
                    .position(|slot| *slot == Some(child_id));
                if let Some(slot) = slot {
                    let _ = children.remove_at(&mut self.items, slot);
                }
                let put_result = {
                    let GameSession { items, .. } = self;
                    put_children(items, container_id, children)
                };
                if let Err(error) = put_result {
                    return WorldInteractionOutcome::Failed {
                        message: format!("cannot update container: {error}"),
                    };
                }
                if let Ok(instance) = self.items.get_mut(child_id) {
                    if instance.is_active() {
                        instance.tag = "new".to_owned();
                        instance.world_x = 0;
                        instance.world_y = 0;
                        instance.world_z = 0;
                        instance.cell_next = None;
                    }
                }
                self.sync_inventory_gold_to_entities();
                self.open_container = self
                    .container_view(ContainerRef::WorldItem(container_id))
                    .ok();
                WorldInteractionOutcome::TookItem {
                    container: ContainerRef::WorldItem(container_id),
                    container_name,
                    item_type,
                    item: child_id,
                    count,
                }
            }
            Err(InventoryError::InventoryFull { .. }) => {
                WorldInteractionOutcome::InventoryFull { item_type }
            }
            Err(error) => WorldInteractionOutcome::Failed {
                message: format!("cannot take {item_type}: {error}"),
            },
        }
    }

    // ------------------------------------------------------------------
    // Doors and keys
    // ------------------------------------------------------------------

    /// Unlock a door with an explicit key object ID. The door must be locked
    /// and its `AddDoorKey` list must contain `key_object_id`.
    pub fn unlock_door_with_key(
        &mut self,
        door_id: DoorId,
        key_object_id: &str,
    ) -> Result<crate::session::DoorOutcome, SessionError> {
        let door = self.entities.door(door_id)?.clone();
        if door.state != DoorState::Locked {
            return Err(SessionError::InvalidState(format!(
                "door '{}' is not locked",
                door.name
            )));
        }
        if !door
            .keys
            .iter()
            .any(|key| key.eq_ignore_ascii_case(key_object_id))
        {
            return Err(SessionError::InvalidState(format!(
                "key '{}' does not unlock door '{}'",
                key_object_id, door.name
            )));
        }
        self.set_door_state(door_id, DoorState::Open)?;
        Ok(crate::session::DoorOutcome {
            name: door.name,
            map: door.map,
            state: DoorState::Open,
            was_locked: true,
        })
    }

    /// Unlock the nearest locked door in range whose key is held by the
    /// player. Used by the `Q` key action and the `KeyDoorHook` path.
    pub fn use_key_on_nearest_door(&mut self) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Some(player) = self.entities.find_character_by_name("P") else {
            return WorldInteractionOutcome::NoPlayer;
        };
        let player_pos = player.position;
        let Some(level) = self.active_level() else {
            return WorldInteractionOutcome::NoTarget {
                range: WORLD_INTERACT_RANGE,
            };
        };
        let max_sq = f64::from(WORLD_INTERACT_RANGE) * f64::from(WORLD_INTERACT_RANGE);
        let mut doors: Vec<(i64, u32, DoorId, String, DoorState, Vec<String>)> = self
            .entities
            .doors()
            .filter(|door| door.map.eq_ignore_ascii_case(&level) && !door.is_not_a_door())
            .filter_map(|door| {
                let position = door_world_position(door, player_pos)?;
                let dist_sq = raw_distance_sq(player_pos, position);
                if (dist_sq as f64) > max_sq {
                    return None;
                }
                Some((
                    dist_sq,
                    door.id.0,
                    door.id,
                    door.name.clone(),
                    door.state,
                    door.keys.clone(),
                ))
            })
            .collect();
        doors.sort_by_key(|(dist_sq, id, ..)| (*dist_sq, *id));
        let Some((_, _, door_id, name, state, keys)) = doors
            .iter()
            .find(|(_, _, _, _, state, _)| *state == DoorState::Locked)
            .cloned()
            .or_else(|| doors.first().cloned())
        else {
            return WorldInteractionOutcome::NoTarget {
                range: WORLD_INTERACT_RANGE,
            };
        };
        if state != DoorState::Locked {
            return WorldInteractionOutcome::Failed {
                message: format!("{name} is not locked"),
            };
        }
        let Some(key) = keys.iter().find(|key| self.player_has_key(key)).cloned() else {
            return WorldInteractionOutcome::DoorLocked {
                name,
                key_hint: keys.first().cloned(),
            };
        };
        match self.unlock_door_with_key(door_id, &key) {
            Ok(outcome) => WorldInteractionOutcome::DoorUnlocked {
                name: outcome.name,
                state: outcome.state,
                key,
            },
            Err(error) => WorldInteractionOutcome::Failed {
                message: error.to_string(),
            },
        }
    }

    /// Item-use hook for key items (`nf_tdoor`): unlock the nearest matching
    /// locked door in range for the player when they use the key from the
    /// backpack.
    pub(crate) fn handle_key_door_hook(
        &mut self,
        owner: &str,
        key_object_id: &str,
    ) -> Option<crate::session::DoorOutcome> {
        if !owner.eq_ignore_ascii_case("P") {
            return None;
        }
        let player = self.entities.find_character_by_name("P")?;
        if !player.is_alive() {
            return None;
        }
        let player_pos = player.position;
        let level = self.active_level()?;
        let max_sq = f64::from(WORLD_INTERACT_RANGE) * f64::from(WORLD_INTERACT_RANGE);
        let door_id = self
            .entities
            .doors()
            .filter(|door| {
                door.map.eq_ignore_ascii_case(&level)
                    && door.state == DoorState::Locked
                    && !door.is_not_a_door()
                    && door
                        .keys
                        .iter()
                        .any(|key| key.eq_ignore_ascii_case(key_object_id))
            })
            .filter_map(|door| {
                let position = door_world_position(door, player_pos)?;
                let dist_sq = raw_distance_sq(player_pos, position);
                ((dist_sq as f64) <= max_sq).then_some((dist_sq, door.id))
            })
            .min_by_key(|(dist_sq, id)| (*dist_sq, id.0))
            .map(|(_, id)| id)?;
        let outcome = self.unlock_door_with_key(door_id, key_object_id).ok()?;
        Some(outcome)
    }

    fn interact_with_door(&mut self, door_id: DoorId) -> WorldInteractionOutcome {
        if let Err(outcome) = self.require_living_player() {
            return outcome;
        }
        let Ok(door) = self.entities.door(door_id).cloned() else {
            return WorldInteractionOutcome::Failed {
                message: "door is no longer present".to_owned(),
            };
        };
        let Some(level) = self.active_level() else {
            return WorldInteractionOutcome::NoTarget {
                range: WORLD_INTERACT_RANGE,
            };
        };
        if !door.map.eq_ignore_ascii_case(&level) {
            return WorldInteractionOutcome::OutOfRange {
                name: door.name,
                range: WORLD_INTERACT_RANGE,
            };
        }
        let player_pos = self
            .entities
            .find_character_by_name("P")
            .map(|player| player.position)
            .unwrap_or_default();
        if let Some(position) = door_world_position(&door, player_pos) {
            if let Some(outcome) = self.player_distance_outcome(&door.name, position) {
                return outcome;
            }
        }
        match door.state {
            DoorState::Locked => {
                let Some(key) = door
                    .keys
                    .iter()
                    .find(|key| self.player_has_key(key))
                    .cloned()
                else {
                    return WorldInteractionOutcome::DoorLocked {
                        name: door.name,
                        key_hint: door.keys.first().cloned(),
                    };
                };
                match self.unlock_door_with_key(door_id, &key) {
                    Ok(outcome) => WorldInteractionOutcome::DoorUnlocked {
                        name: outcome.name,
                        state: outcome.state,
                        key,
                    },
                    Err(error) => WorldInteractionOutcome::Failed {
                        message: error.to_string(),
                    },
                }
            }
            DoorState::Open | DoorState::Opening => {
                match self.set_door_state(door_id, DoorState::Closed) {
                    Ok(()) => WorldInteractionOutcome::DoorClosed {
                        name: door.name,
                        state: DoorState::Closed,
                    },
                    Err(error) => WorldInteractionOutcome::Failed {
                        message: error.to_string(),
                    },
                }
            }
            DoorState::Closed | DoorState::Closing => {
                match self.set_door_state(door_id, DoorState::Open) {
                    Ok(()) => WorldInteractionOutcome::DoorOpened {
                        name: door.name,
                        state: DoorState::Open,
                        used_key: None,
                    },
                    Err(error) => WorldInteractionOutcome::Failed {
                        message: error.to_string(),
                    },
                }
            }
            DoorState::Locking => WorldInteractionOutcome::DoorLocked {
                name: door.name,
                key_hint: door.keys.first().cloned(),
            },
        }
    }

    fn set_door_state(&mut self, door_id: DoorId, state: DoorState) -> Result<(), SessionError> {
        let name = {
            let door = self.entities.door_mut(door_id)?;
            match state {
                DoorState::Open => door.open_direct(),
                DoorState::Closed => door.close_direct(),
                DoorState::Locked => door.lock_direct(),
                DoorState::Opening => door.open_remote(),
                DoorState::Closing => door.close_remote(),
                DoorState::Locking => door.lock_remote(),
            }
            door.name.clone()
        };
        self.pending_events.push(SessionEvent::DoorTransition {
            door_id,
            name,
            state,
        });
        Ok(())
    }

    pub(crate) fn player_has_key(&self, key_object_id: &str) -> bool {
        let Some(inventory) = self.inventory.find("P") else {
            return false;
        };
        let matches_id = |item_id: ItemId| {
            self.items
                .get_active(item_id)
                .ok()
                .and_then(|instance| self.item_db.get(instance.def_ref))
                .is_some_and(|def| def.id.eq_ignore_ascii_case(key_object_id))
        };
        if inventory
            .backpack
            .find_by_id_recursive(&self.items, &self.item_db, key_object_id)
            .ok()
            .flatten()
            .is_some()
        {
            return true;
        }
        let equipment = &inventory.equipment;
        [
            equipment.held,
            equipment.equipped_mirror,
            equipment.left_hand,
        ]
        .into_iter()
        .flatten()
        .chain(equipment.slots.iter().flatten().copied())
        .any(matches_id)
    }

    // ------------------------------------------------------------------
    // Internal helpers
    // ------------------------------------------------------------------

    fn player_distance_outcome(
        &self,
        name: &str,
        position: WorldPosition,
    ) -> Option<WorldInteractionOutcome> {
        let player = self.entities.find_character_by_name("P")?;
        let dist_sq = raw_distance_sq(player.position, position);
        let max_sq = f64::from(WORLD_INTERACT_RANGE) * f64::from(WORLD_INTERACT_RANGE);
        if (dist_sq as f64) > max_sq {
            Some(WorldInteractionOutcome::OutOfRange {
                name: name.to_owned(),
                range: WORLD_INTERACT_RANGE,
            })
        } else {
            None
        }
    }

    fn award_pool_item_to_player(
        &mut self,
        item_id: ItemId,
    ) -> Result<AwardOutcome, InventoryError> {
        self.award_pool_item_to_character("P", item_id)
    }

    fn award_pool_item_to_character(
        &mut self,
        character: &str,
        item_id: ItemId,
    ) -> Result<AwardOutcome, InventoryError> {
        let is_player = character.eq_ignore_ascii_case("P");
        let GameSession {
            items,
            item_db,
            inventory,
            ..
        } = self;
        let index =
            inventory
                .find_index(character)
                .ok_or_else(|| InventoryError::UnknownCharacter {
                    name: character.to_owned(),
                })?;
        inventory.characters[index]
            .inventory
            .award_to_backpack(items, item_db, item_id, is_player)
    }

    fn build_pool_item_from_object(
        &mut self,
        object_id: ObjectId,
    ) -> Result<(ItemId, String, u16), SessionError> {
        let object = self.entities.object(object_id)?.clone();
        let Some(def) = self.item_db.find(&object.item_type).cloned() else {
            return Err(SessionError::MissingItem {
                id: object.item_type.clone(),
            });
        };
        let capacity = if def.is_container() {
            usize::from(def.capacity)
        } else {
            0
        };
        let mut children = Inventory::new(capacity);
        for child_id in object.child_ids() {
            let (child_item, _, _) = self.build_pool_item_from_object(child_id)?;
            if capacity > 0 {
                let added = {
                    let GameSession { items, item_db, .. } = self;
                    children.add_item(items, item_db, child_item)
                };
                if let Err(error) = added {
                    self.discard_pool_item_tree(child_item);
                    return Err(error.into());
                }
            }
        }
        let mut instance = ItemInstance::from_def(&def, object.name.clone(), 100);
        let count = object.stack_count.max(1);
        instance.stack_count = count;
        if object.flags & OBJECT_FLAG_IDENTIFIED != 0 {
            instance.set_identified(true);
        }
        if def.is_container() {
            instance.capacity = def.capacity;
            instance.children = children;
        }
        let item_id = self.items.insert_instance(instance);
        Ok((item_id, def.id.clone(), count))
    }

    fn discard_pool_item_tree(&mut self, item_id: ItemId) {
        let Some(instance) = self.items.get(item_id).cloned() else {
            return;
        };
        let child_ids: Vec<ItemId> = instance
            .children
            .slots()
            .iter()
            .flatten()
            .copied()
            .collect();
        for child in child_ids {
            self.discard_pool_item_tree(child);
        }
        let _ = self.items.mark_deleted(item_id);
    }

    fn find_parent_object_name(&self, object_id: ObjectId) -> Option<String> {
        self.entities.objects().find_map(|object| {
            object
                .references_child(object_id)
                .then(|| object.name.clone())
        })
    }

    fn record_world_object_removed(
        &mut self,
        name: &str,
        item_type: &str,
        x: u16,
        y: u16,
        parent: &str,
    ) {
        let Some(level) = self.active_level() else {
            return;
        };
        let exists = self.world_removed_objects.iter().any(|entry| {
            entry.map.eq_ignore_ascii_case(&level)
                && entry.name.eq_ignore_ascii_case(name)
                && entry.item_type.eq_ignore_ascii_case(item_type)
                && entry.x == x
                && entry.y == y
                && entry.parent.eq_ignore_ascii_case(parent)
        });
        if exists {
            return;
        }
        let mut removal = LiveWorldObjectRemoval::new(level, name, item_type, x, y);
        if !parent.is_empty() {
            removal = removal.with_parent(parent);
        }
        self.world_removed_objects.push(removal);
    }

    /// Apply persisted interaction removals to freshly spawned NWOBJ objects
    /// on the active map. Called after map object spawning on map load/save
    /// restore.
    pub(crate) fn apply_world_removals_for_active_map(&mut self) {
        let Some(level) = self.active_level() else {
            return;
        };
        let removals: Vec<LiveWorldObjectRemoval> = self
            .world_removed_objects
            .iter()
            .filter(|entry| entry.map.eq_ignore_ascii_case(&level))
            .cloned()
            .collect();
        if removals.is_empty() {
            return;
        }
        let roots: Vec<ObjectId> = self
            .entities
            .objects()
            .filter(|object| object.map.eq_ignore_ascii_case(&level))
            .map(|object| object.id)
            .collect();
        let mut tree: Vec<ObjectTreeEntry> = Vec::new();
        for id in roots {
            self.collect_object_tree(id, "", &mut tree);
        }
        let mut matches = Vec::new();
        for removal in &removals {
            for entry in &tree {
                if entry.name.eq_ignore_ascii_case(&removal.name)
                    && entry.item_type.eq_ignore_ascii_case(&removal.item_type)
                    && entry.x == removal.x
                    && entry.y == removal.y
                    && entry.parent.eq_ignore_ascii_case(&removal.parent)
                {
                    matches.push(entry.id);
                }
            }
        }
        matches.sort_by_key(|id| std::cmp::Reverse(id.0));
        matches.dedup();
        for id in matches {
            let _ = self.entities.despawn_object(id);
        }
    }

    fn collect_object_tree(&self, id: ObjectId, parent: &str, out: &mut Vec<ObjectTreeEntry>) {
        let Ok(object) = self.entities.object(id) else {
            return;
        };
        out.push(ObjectTreeEntry {
            id,
            name: object.name.clone(),
            item_type: object.item_type.clone(),
            x: object.x,
            y: object.y,
            parent: parent.to_owned(),
        });
        let child_parent = object.name.clone();
        for child_id in object.child_ids() {
            self.collect_object_tree(child_id, &child_parent, out);
        }
    }
}

struct ObjectTreeEntry {
    id: ObjectId,
    name: String,
    item_type: String,
    x: u16,
    y: u16,
    parent: String,
}

fn raw_distance_sq(a: WorldPosition, b: WorldPosition) -> i64 {
    let dx = i64::from(a.x) - i64::from(b.x);
    let dy = i64::from(a.y) - i64::from(b.y);
    dx * dx + dy * dy
}

fn distance_from_sq(dist_sq: i64) -> f32 {
    (dist_sq as f64).sqrt() as f32
}

/// Nearest present component ground position of a door in raw world units
/// from the serialized `(x, height, y)` token order.
fn door_world_position(door: &Door, player: WorldPosition) -> Option<WorldPosition> {
    let position = door.nearest_ground_position(f32::from(player.x), f32::from(player.y))?;
    Some(WorldPosition::new(
        position[0].round().clamp(0.0, f32::from(u16::MAX)) as u16,
        position[1].round().clamp(0.0, f32::from(u16::MAX)) as u16,
        position[2].round().clamp(i32::MIN as f32, i32::MAX as f32) as i32,
    ))
}

fn collect_inventory_refs(
    pool: &ItemPool,
    inventory: &Inventory,
    out: &mut BTreeSet<ItemId>,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    for id in inventory.slots().iter().flatten().copied() {
        if !out.insert(id) {
            continue;
        }
        if let Ok(instance) = pool.get_active(id) {
            if instance.capacity > 0 {
                collect_child_refs(pool, &instance.children, out, depth + 1);
            }
        }
    }
}

fn collect_child_refs(
    pool: &ItemPool,
    inventory: &Inventory,
    out: &mut BTreeSet<ItemId>,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    for id in inventory.slots().iter().flatten().copied() {
        if !out.insert(id) {
            continue;
        }
        if let Ok(instance) = pool.get_active(id) {
            if instance.capacity > 0 {
                collect_child_refs(pool, &instance.children, out, depth + 1);
            }
        }
    }
}
