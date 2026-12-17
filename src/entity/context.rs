//! Context trait and message types for script-facing entity operations.

use super::door::DoorState;
use super::ids::{CharacterId, DoorId, ObjectId};

/// Named position record from `spos.dat`, `tele.dat`, or `hexstone.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedPosition {
    /// Primary position ID, for example `pP_START`.
    pub name: String,
    /// World X coordinate in 24.8 fixed-point units.
    pub x: u16,
    /// World Y coordinate in 24.8 fixed-point units.
    pub y: u16,
    /// Facing/teleport angle in radians.
    pub angle: f32,
    /// Trigger rectangle width/radius A.
    pub size_a: u16,
    /// Trigger rectangle height/radius B.
    pub size_b: u16,
    /// Optional linked ID or destination name.
    pub linked_id: Option<String>,
}

impl NamedPosition {
    /// Spawn center as `x + size_a / 2`, `y + size_b / 2`.
    pub fn center(&self) -> (u16, u16) {
        (
            self.x.saturating_add(self.size_a / 2),
            self.y.saturating_add(self.size_b / 2),
        )
    }
}

/// Scope of a delete command result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteScope {
    World,
    Backpack(CharacterId),
}

/// Notification message emitted by an entity command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityMessage {
    /// `AwardOb` awarded an item or gold to a character.
    ItemAwarded {
        character_id: CharacterId,
        character_name: String,
        item_id: String,
        item_name: String,
        item_type: String,
        count: u32,
        object_id: Option<ObjectId>,
        gold: bool,
    },
    /// Objects were deleted by a world or backpack delete command.
    ObjectsDeleted {
        scope: DeleteScope,
        object_ids: Vec<ObjectId>,
    },
    /// `Reveal` marked placements visible and spawned map objects.
    ObjectsRevealed {
        item_type: String,
        id: String,
        spawned: Vec<ObjectId>,
    },
    /// `PlaceC` spawned or moved a character.
    CharacterPlaced {
        character_id: CharacterId,
        moved: bool,
    },
    /// `RemoveC` or `KillC` removed a character.
    CharacterRemoved {
        character_id: CharacterId,
        name: String,
        killed: bool,
    },
    /// A door command changed door state, speed, keys, or flags.
    DoorChanged {
        door_id: DoorId,
        name: String,
        state: DoorState,
    },
}

/// World, area, message, and flag queries needed by entity script handlers.
///
/// The session provides an adapter that implements this trait. The entity
/// module therefore does not depend on `crate::world` or `crate::session`
/// types.
pub trait EntityContext {
    /// Current level/map name, if a map is loaded.
    fn current_map(&self) -> Option<&str> {
        None
    }

    /// Resolve a named position (case-insensitive lookup).
    fn find_position(&self, _name: &str) -> Option<NamedPosition> {
        None
    }

    /// Test whether world point `(x, y)` lies inside the named area.
    ///
    /// Area name matching is case-insensitive in the implementation. Missing
    /// areas return `false`.
    fn point_in_area(&self, _area: &str, _x: u16, _y: u16) -> bool {
        false
    }

    /// Current world position of a cart by numeric cart ID.
    fn cart_position(&self, _cart_id: u32) -> Option<(u16, u16)> {
        None
    }

    /// Terrain/world height at a world coordinate, in integer world units.
    fn terrain_height(&self, _x: u16, _y: u16) -> Option<i32> {
        None
    }

    /// Current value of a script flag (CFlags) by name.
    fn script_flag_value(&self, _name: &str) -> Option<i64> {
        None
    }

    /// Receive a notification from an entity script command.
    fn message(&mut self, _message: EntityMessage) {}
}

impl EntityContext for () {}
