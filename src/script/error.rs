//! VM runtime errors.

use std::fmt;

/// Error raised while executing a script in the VM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmError {
    /// 1-based source line number, when known.
    pub line: usize,
    /// Lowercase command name, when the error is tied to a command.
    pub command: Option<String>,
    /// Human-readable error description.
    pub message: String,
}

impl VmError {
    pub fn new(line: usize, command: Option<&str>, message: impl Into<String>) -> Self {
        Self {
            line,
            command: command.map(str::to_owned),
            message: message.into(),
        }
    }

    pub fn at_line(line: usize, message: impl Into<String>) -> Self {
        Self::new(line, None, message)
    }
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.command {
            Some(command) => write!(f, "line {}: {command}: {}", self.line, self.message),
            None => write!(f, "line {}: {}", self.line, self.message),
        }
    }
}

impl std::error::Error for VmError {}
