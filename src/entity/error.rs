//! Entity error types.

use std::fmt;

use super::ids::{CharacterId, DoorId, ObjectId};

/// Errors returned by the entity module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityError {
    /// No character has this entity ID.
    CharacterNotFound(CharacterId),
    /// No active character has this script name (case-insensitive).
    CharacterNameNotFound(String),
    /// No object has this entity ID.
    ObjectNotFound(ObjectId),
    /// No object has this name (case-insensitive).
    ObjectNameNotFound(String),
    /// No door has this entity ID.
    DoorNotFound(DoorId),
    /// No door has this script name (case-insensitive).
    DoorNameNotFound(String),
    /// More than one door has this name and no current map selects one.
    AmbiguousDoorName(String),
    /// No placement with this name exists in the placement table.
    UnknownPlacement(String),
    /// No named position with this ID exists in the context.
    UnknownPosition(String),
    /// No character definition with this script ID exists.
    UnknownCharacterDefinition(String),
    /// An active character already uses this script name.
    DuplicateCharacter(String),
    /// A character definition already uses this script ID.
    DuplicateCharacterDefinition(String),
    /// A pending character template already uses this script ID.
    DuplicatePendingCharacter(String),
    /// A door already uses this map and script ID pair.
    DuplicateDoor { map: String, name: String },
    /// A placement key names a layer outside `0..8`.
    InvalidPlacementLayer(u8),
    /// A door has more than four component slots.
    InvalidDoorComponentCount(usize),
    /// A child slot count is greater than 25.
    InvalidChildSlotCount(u8),
    /// A raw record or spawn field has an invalid value.
    InvalidRecordData { kind: &'static str, message: String },
    /// A character has no free backpack slot.
    BackpackFull { character: String },
    /// An object has no free child container slot.
    ContainerFull(ObjectId),
    /// The command requires a living character.
    CharacterDead { name: String },
    /// A command received the wrong number of arguments.
    WrongArgumentCount {
        command: String,
        expected: String,
        got: usize,
    },
    /// A command argument has an invalid value.
    InvalidArgument { command: String, argument: String },
    /// The entity module does not implement this action command.
    UnsupportedCommand(String),
    /// The entity module does not implement this predicate.
    UnsupportedPredicate(String),
    /// A predicate atom has a malformed argument list.
    MalformedPredicate(String),
    /// No object placement matches this reveal target.
    UnknownRevealTarget { item_type: String, id: String },
    /// A monotonic ID or placement index counter reached its limit.
    IdSpaceExhausted(&'static str),
}

impl fmt::Display for EntityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CharacterNotFound(id) => write!(f, "character {} not found", id.0),
            Self::CharacterNameNotFound(name) => write!(f, "character '{name}' not found"),
            Self::ObjectNotFound(id) => write!(f, "object {} not found", id.0),
            Self::ObjectNameNotFound(name) => write!(f, "object '{name}' not found"),
            Self::DoorNotFound(id) => write!(f, "door {} not found", id.0),
            Self::DoorNameNotFound(name) => write!(f, "door '{name}' not found"),
            Self::AmbiguousDoorName(name) => {
                write!(f, "door '{name}' exists on more than one map")
            }
            Self::UnknownPlacement(name) => write!(f, "placement '{name}' not found"),
            Self::UnknownPosition(name) => write!(f, "named position '{name}' not found"),
            Self::UnknownCharacterDefinition(name) => {
                write!(f, "character definition '{name}' not found")
            }
            Self::DuplicateCharacter(name) => write!(f, "character '{name}' already exists"),
            Self::DuplicateCharacterDefinition(name) => {
                write!(f, "character definition '{name}' already exists")
            }
            Self::DuplicatePendingCharacter(name) => {
                write!(f, "pending character '{name}' already exists")
            }
            Self::DuplicateDoor { map, name } => {
                write!(f, "door '{name}' already exists on map '{map}'")
            }
            Self::InvalidPlacementLayer(layer) => {
                write!(f, "placement layer {layer} is outside 0..8")
            }
            Self::InvalidDoorComponentCount(count) => {
                write!(f, "door has {count} components; the maximum is 4")
            }
            Self::InvalidChildSlotCount(count) => {
                write!(f, "child slot count {count} is greater than 25")
            }
            Self::InvalidRecordData { kind, message } => {
                write!(f, "invalid {kind} record: {message}")
            }
            Self::BackpackFull { character } => {
                write!(f, "backpack of character '{character}' is full")
            }
            Self::ContainerFull(id) => write!(f, "container object {} is full", id.0),
            Self::CharacterDead { name } => write!(f, "character '{name}' is not alive"),
            Self::WrongArgumentCount {
                command,
                expected,
                got,
            } => write!(
                f,
                "command '{command}' expects {expected} arguments, got {got}"
            ),
            Self::InvalidArgument { command, argument } => {
                write!(f, "command '{command}' has invalid argument '{argument}'")
            }
            Self::UnsupportedCommand(command) => {
                write!(f, "entity module does not handle command '{command}'")
            }
            Self::UnsupportedPredicate(atom) => {
                write!(f, "entity module does not handle predicate '{atom}'")
            }
            Self::MalformedPredicate(atom) => write!(f, "malformed predicate '{atom}'"),
            Self::UnknownRevealTarget { item_type, id } => {
                write!(
                    f,
                    "no object placement matches reveal target '{item_type}' '{id}'"
                )
            }
            Self::IdSpaceExhausted(kind) => write!(f, "{kind} ID space exhausted"),
        }
    }
}

impl std::error::Error for EntityError {}
