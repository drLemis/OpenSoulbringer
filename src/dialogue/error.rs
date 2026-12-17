//! Error type for the dialogue module.

use std::fmt;
use std::path::PathBuf;

/// Errors returned by dialogue state, text lookup, and script-command handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogueError {
    /// A script command name is not handled by the dialogue module.
    UnknownCommand { name: String },
    /// A command was called with a bad argument count or unparsable value.
    InvalidArgument { command: String, message: String },
    /// A dialogue line ID or choice text key is not a 6-character ASCII key.
    InvalidKey { field: &'static str, value: String },
    /// More than 16 choice rows were added without clearing the list.
    ChoiceListFull { capacity: usize },
    /// A declared choice index is outside the byte range `0..=255`.
    InvalidChoiceIndex { index: i64 },
    /// Row selection was requested while no `GetChoice` menu is active.
    ChoiceMenuNotActive,
    /// A choice row index is outside the current row list.
    InvalidChoiceRow { row: usize, count: usize },
    /// No displayed row has the requested declared choice index.
    ChoiceNotFound { index: u8 },
    /// `GetChoice` was entered with an empty choice list.
    EmptyChoiceList,
    /// The fixed 16-slot message queue has no free slot.
    MessageQueueFull { capacity: usize },
    /// A command that needs a character ID received an empty or invalid ID.
    InvalidCharacterId { command: String, value: String },
    /// A voice part map entry must be in `1..=26`.
    InvalidVoicePartCount { count: u8 },
    /// A dialogue operation is not valid in the current state.
    InvalidState { message: String },
    /// Reading or parsing a localization file failed.
    Data { path: PathBuf, message: String },
}

impl fmt::Display for DialogueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCommand { name } => {
                write!(f, "dialogue command not handled: {name}")
            }
            Self::InvalidArgument { command, message } => {
                write!(f, "{command}: {message}")
            }
            Self::InvalidKey { field, value } => {
                write!(
                    f,
                    "invalid {field} '{value}': expected 6 ASCII letters or digits"
                )
            }
            Self::ChoiceListFull { capacity } => {
                write!(f, "choice list is full (capacity {capacity})")
            }
            Self::InvalidChoiceIndex { index } => {
                write!(f, "invalid declared choice index {index}: expected 0..=255")
            }
            Self::ChoiceMenuNotActive => {
                write!(f, "no dialogue choice menu is active")
            }
            Self::InvalidChoiceRow { row, count } => {
                write!(f, "choice row {row} is out of range for {count} rows")
            }
            Self::ChoiceNotFound { index } => {
                write!(f, "no choice row has declared index {index}")
            }
            Self::EmptyChoiceList => {
                write!(f, "GetChoice requires at least one AddChoice row")
            }
            Self::MessageQueueFull { capacity } => {
                write!(f, "message queue is full (capacity {capacity})")
            }
            Self::InvalidCharacterId { command, value } => {
                write!(f, "{command}: invalid character id '{value}'")
            }
            Self::InvalidVoicePartCount { count } => {
                write!(f, "voice part count {count} is outside 1..=26")
            }
            Self::InvalidState { message } => write!(f, "invalid dialogue state: {message}"),
            Self::Data { path, message } => write!(f, "{}: {message}", path.display()),
        }
    }
}

impl std::error::Error for DialogueError {}
