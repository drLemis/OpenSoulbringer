//! Typed errors returned by the session integration layer.

use std::fmt;
use std::path::PathBuf;

use crate::dialogue::DialogueError;
use crate::entity::EntityError;
use crate::inventory::InventoryError;
use crate::save::SaveError;
use crate::script::VmError;
use crate::world::WorldError;

/// One script parse diagnostic captured while scanning `data/script`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptParseIssue {
    /// Script file name or path.
    pub file: String,
    /// 1-based line number, when known.
    pub line: usize,
    /// Human-readable parser diagnostic.
    pub message: String,
}

impl fmt::Display for ScriptParseIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

/// Errors returned by [`crate::session::GameSession`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// Reading a session-level file failed.
    Io { path: PathBuf, message: String },
    /// `data/maps.dat` is missing or invalid.
    MapsTable(WorldError),
    /// `data/nwobj.dat` is missing or invalid.
    NwObj { path: PathBuf, message: String },
    /// Loading the requested map failed.
    Map(WorldError),
    /// No map has been loaded yet.
    NoMapLoaded,
    /// Loading `obj.dat` or `iobjs.dat` failed.
    ItemDatabase(InventoryError),
    /// A script file referenced by name does not exist.
    MissingScript { name: String },
    /// A script file has parse errors.
    BadScript {
        file: String,
        issues: Vec<ScriptParseIssue>,
    },
    /// A script VM execution failed (including unsupported commands).
    Script(VmError),
    /// An entity operation failed.
    Entity(EntityError),
    /// An inventory operation failed.
    Inventory(InventoryError),
    /// A dialogue operation failed.
    Dialogue(DialogueError),
    /// A save/load operation failed.
    Save(SaveError),
    /// A named entity was not found.
    MissingEntity { name: String },
    /// A named item definition was not found.
    MissingItem { id: String },
    /// A script action command has no session handler.
    UnsupportedCommand { command: String },
    /// An AI script command failed.
    Ai(String),
    /// A combat script command or predicate failed.
    Combat(String),
    /// A required file is missing.
    MissingFile { path: PathBuf },
    /// A choice operation was requested without an active menu or valid row.
    Choice(String),
    /// A session operation received invalid state or arguments.
    InvalidState(String),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{}: {message}", path.display()),
            Self::MapsTable(err) => write!(f, "maps table error: {err}"),
            Self::NwObj { path, message } => {
                write!(f, "{}: nwobj error: {message}", path.display())
            }
            Self::Map(err) => write!(f, "map load error: {err}"),
            Self::NoMapLoaded => write!(f, "no map is loaded"),
            Self::ItemDatabase(err) => write!(f, "item database error: {err}"),
            Self::MissingScript { name } => write!(f, "script '{name}' not found"),
            Self::BadScript { file, issues } => {
                if let Some(first) = issues.first() {
                    write!(f, "script '{file}' failed to parse: {first}")
                } else {
                    write!(f, "script '{file}' failed to parse")
                }
            }
            Self::Script(err) => write!(f, "script error: {err}"),
            Self::Entity(err) => write!(f, "entity error: {err}"),
            Self::Inventory(err) => write!(f, "inventory error: {err}"),
            Self::Dialogue(err) => write!(f, "dialogue error: {err}"),
            Self::Save(err) => write!(f, "save error: {err}"),
            Self::MissingEntity { name } => write!(f, "entity '{name}' not found"),
            Self::MissingItem { id } => write!(f, "item '{id}' not found"),
            Self::UnsupportedCommand { command } => {
                write!(f, "unsupported script command '{command}'")
            }
            Self::Ai(message) => write!(f, "AI error: {message}"),
            Self::Combat(message) => write!(f, "combat error: {message}"),
            Self::MissingFile { path } => write!(f, "{}: file not found", path.display()),
            Self::Choice(message) => write!(f, "choice error: {message}"),
            Self::InvalidState(message) => write!(f, "invalid session state: {message}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<WorldError> for SessionError {
    fn from(err: WorldError) -> Self {
        Self::Map(err)
    }
}

impl From<EntityError> for SessionError {
    fn from(err: EntityError) -> Self {
        Self::Entity(err)
    }
}

impl From<InventoryError> for SessionError {
    fn from(err: InventoryError) -> Self {
        Self::Inventory(err)
    }
}

impl From<DialogueError> for SessionError {
    fn from(err: DialogueError) -> Self {
        Self::Dialogue(err)
    }
}

impl From<SaveError> for SessionError {
    fn from(err: SaveError) -> Self {
        Self::Save(err)
    }
}

impl From<VmError> for SessionError {
    fn from(err: VmError) -> Self {
        Self::Script(err)
    }
}
