//! Typed errors for the AI module.

use std::fmt;

use super::actor::ActorId;
use super::pathfind::PathfindError;

/// Errors returned by AI engine operations, script commands, and navigation.
#[derive(Debug, Clone, PartialEq)]
pub enum AiError {
    /// Two actors would share the same case-insensitive script name.
    DuplicateActorName { name: String },
    /// An actor ID is not present in the engine.
    ActorNotFound { actor: ActorId },
    /// A script name did not resolve to an actor.
    UnknownActorName { name: String },
    /// A script name did not resolve to an actor or a named position.
    UnknownTargetName { name: String },
    /// A named position did not resolve through [`super::script::ScriptWorld`].
    UnknownPosition { name: String },
    /// A command was recognized but its arguments are invalid.
    InvalidCommandArguments { command: String, message: String },
    /// A known AI-related script command is not modeled by this module.
    UnsupportedCommand { command: String, reason: String },
    /// The command name is not an AI command known to this module.
    UnknownCommand { command: String },
    /// An AI predicate atom could not be evaluated.
    UnknownPredicate { atom: String },
    /// Navigation failed while moving or building a grid.
    Nav(super::nav::PathError),
    /// `pathfind.tyy` or `pathfind.tyz` parsing failed.
    Pathfind(PathfindError),
    /// An engine operation was invalid for the current state.
    InvalidState(String),
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateActorName { name } => {
                write!(f, "actor script name already exists: {name}")
            }
            Self::ActorNotFound { actor } => write!(f, "actor {} not found", actor.0),
            Self::UnknownActorName { name } => write!(f, "unknown actor name: {name}"),
            Self::UnknownTargetName { name } => write!(f, "unknown target name: {name}"),
            Self::UnknownPosition { name } => write!(f, "unknown named position: {name}"),
            Self::InvalidCommandArguments { command, message } => {
                write!(f, "invalid arguments for command {command}: {message}")
            }
            Self::UnsupportedCommand { command, reason } => {
                write!(f, "unsupported AI command {command}: {reason}")
            }
            Self::UnknownCommand { command } => write!(f, "unknown AI command: {command}"),
            Self::UnknownPredicate { atom } => write!(f, "unknown AI predicate: {atom}"),
            Self::Nav(err) => write!(f, "navigation error: {err}"),
            Self::Pathfind(err) => write!(f, "pathfind error: {err}"),
            Self::InvalidState(message) => write!(f, "invalid AI state: {message}"),
        }
    }
}

impl std::error::Error for AiError {}

impl From<super::nav::PathError> for AiError {
    fn from(err: super::nav::PathError) -> Self {
        Self::Nav(err)
    }
}

impl From<PathfindError> for AiError {
    fn from(err: PathfindError) -> Self {
        Self::Pathfind(err)
    }
}
