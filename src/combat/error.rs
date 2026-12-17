//! Error type for the combat module.

use std::fmt;

use super::types::CombatantId;

/// Errors returned by combat calculations, state updates, and script handlers.
#[derive(Debug, Clone, PartialEq)]
pub enum CombatError {
    /// A script command name is not handled by the combat module.
    UnknownCommand { name: String },
    /// A predicate atom is not one of the combat predicates.
    UnknownPredicate { atom: String },
    /// A recognized operation is not implemented in this module.
    Unsupported { name: String },
    /// A command received a bad argument count or unparsable value.
    InvalidArgument { command: String, message: String },
    /// A script character name did not resolve to a combatant.
    UnknownCharacter { name: String },
    /// A combatant ID is not present in the host world.
    UnknownCombatant { id: CombatantId },
    /// A numeric script argument is outside the signed 32-bit range.
    ArgumentOverflow { command: String, value: String },
    /// A damage, healing, or timer value exceeded its signed storage range.
    DamageOverflow,
    /// An RNG source returned a value outside `0..=32767`.
    RngOutOfRange { value: i32 },
    /// `CombatState::tick` received a negative or non-finite delta.
    InvalidTickDelta { delta: f64 },
}

impl fmt::Display for CombatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand { name } => write!(f, "combat command not handled: {name}"),
            Self::UnknownPredicate { atom } => write!(f, "combat predicate not handled: {atom}"),
            Self::Unsupported { name } => write!(f, "unsupported combat operation: {name}"),
            Self::InvalidArgument { command, message } => write!(f, "{command}: {message}"),
            Self::UnknownCharacter { name } => write!(f, "unknown character '{name}'"),
            Self::UnknownCombatant { id } => write!(f, "unknown combatant {id}"),
            Self::ArgumentOverflow { command, value } => {
                write!(f, "{command}: argument '{value}' is outside the i32 range")
            }
            Self::DamageOverflow => write!(f, "damage value overflowed the signed 32-bit range"),
            Self::RngOutOfRange { value } => {
                write!(f, "RNG returned {value}, expected 0..=32767")
            }
            Self::InvalidTickDelta { delta } => {
                write!(
                    f,
                    "invalid tick delta {delta}: expected a finite nonnegative number"
                )
            }
        }
    }
}

impl std::error::Error for CombatError {}
