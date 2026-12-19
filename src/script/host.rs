//! VM host contract and recording mock host.

use std::collections::{HashMap, VecDeque};

use super::error::VmError;

/// Runtime value passed to a host operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// Decimal integer.
    Int(i64),
    /// Unquoted word, such as an entity ID, filename, or command argument.
    Word(String),
    /// Double-quoted string from the script source (quotes removed).
    Text(String),
}

impl Value {
    /// Return the word text for an unquoted word.
    pub fn as_word(&self) -> Option<&str> {
        match self {
            Self::Word(value) => Some(value),
            _ => None,
        }
    }

    /// Return the text for either a quoted or unquoted string argument.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Word(value) | Self::Text(value) => Some(value),
            Self::Int(_) => None,
        }
    }

    /// Return the integer value.
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }
}

/// Recorded call made by the VM to a mock host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCall {
    pub command: String,
    pub args: Vec<Value>,
}

/// Host operations required by the script VM.
///
/// Game-facing action commands share [`ScriptHost::action`]. Phase 4's
/// `GameSession` host dispatches those commands to the real systems. The mock
/// host in this module records every call for Phase 2 tests.
pub trait ScriptHost {
    /// Evaluate one condition atom, for example `ISDEAD-P` or `ONESEC`.
    fn predicate(&mut self, atom: &str) -> Result<bool, VmError>;

    /// Evaluate one condition atom with read-only access to the VM's variable
    /// table (the `CFlags` table). Hosts that do not need variables can leave
    /// the default implementation, which forwards to [`Self::predicate`].
    fn predicate_with_variables(
        &mut self,
        atom: &str,
        _variables: &HashMap<String, i64>,
    ) -> Result<bool, VmError> {
        self.predicate(atom)
    }

    /// Snapshot the VM variable table before dispatching an action command.
    ///
    /// Session hosts use this so combat/entity actions that read flags
    /// (`AwardEP`, `ChangeXP`, ...) see `Set`/`AddTo` updates made earlier in
    /// the same resumable run, while the VM itself is temporarily borrowed.
    fn sync_variables(&mut self, _variables: &HashMap<String, i64>) {}

    /// Execute one game-facing or script-level command.
    fn action(&mut self, command: &str, args: &[Value]) -> Result<(), VmError>;

    /// Return true when the most recent action requested a yield from a
    /// resumable VM run. The default host never yields.
    fn take_yield_request(&mut self) -> bool {
        false
    }

    /// Last dialogue choice index used by `SWITCH Choice`.
    fn last_choice(&self) -> i64 {
        0
    }

    /// Return a value in `0..upper` for `SWITCH RAND-n`.
    fn random_below(&mut self, _upper: i64) -> Result<i64, VmError> {
        Ok(0)
    }

    /// Optional host-owned variable lookup used when the VM does not own a variable.
    fn variable(&self, _name: &str) -> Option<i64> {
        None
    }
}

/// Deterministic recording host for tests and Phase 2 validation.
#[derive(Debug, Clone, Default)]
pub struct MockHost {
    calls: Vec<HostCall>,
    predicate_calls: Vec<String>,
    predicate_responses: HashMap<String, bool>,
    host_variables: HashMap<String, i64>,
    random_values: VecDeque<i64>,
    last_choice: i64,
}

impl MockHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return all recorded action calls.
    pub fn calls(&self) -> &[HostCall] {
        &self.calls
    }

    /// Return all predicate atoms evaluated by the VM.
    pub fn predicate_calls(&self) -> &[String] {
        &self.predicate_calls
    }

    /// Configure the response for a predicate atom. Matching is case-insensitive.
    pub fn set_predicate(&mut self, atom: impl Into<String>, value: bool) {
        self.predicate_responses
            .insert(atom.into().to_ascii_lowercase(), value);
    }

    /// Configure a host-owned variable.
    pub fn set_variable(&mut self, name: impl Into<String>, value: i64) {
        self.host_variables
            .insert(name.into().to_ascii_lowercase(), value);
    }

    /// Queue a value for the next `random_below` call.
    pub fn push_random(&mut self, value: i64) {
        self.random_values.push_back(value);
    }

    /// Set the value returned by `last_choice`.
    pub fn set_last_choice(&mut self, value: i64) {
        self.last_choice = value;
    }

    /// Clear all recorded calls and configured responses.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl ScriptHost for MockHost {
    fn predicate(&mut self, atom: &str) -> Result<bool, VmError> {
        self.predicate_calls.push(atom.to_owned());
        Ok(self
            .predicate_responses
            .get(&atom.to_ascii_lowercase())
            .copied()
            .unwrap_or(false))
    }

    fn action(&mut self, command: &str, args: &[Value]) -> Result<(), VmError> {
        self.calls.push(HostCall {
            command: command.to_owned(),
            args: args.to_vec(),
        });
        Ok(())
    }

    fn last_choice(&self) -> i64 {
        self.last_choice
    }

    fn random_below(&mut self, _upper: i64) -> Result<i64, VmError> {
        Ok(self.random_values.pop_front().unwrap_or(0))
    }

    fn variable(&self, name: &str) -> Option<i64> {
        self.host_variables.get(&name.to_ascii_lowercase()).copied()
    }
}
