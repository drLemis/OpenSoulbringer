//! Script module.
//!
//! Phase 2 owns the `.s` tokenizer, parser, syntax tree, `ScriptVM`, command
//! handlers, VM host contract, and validation against every original script.

pub mod commands;
pub mod error;
pub mod host;
pub mod parser;
pub mod vm;

pub use error::VmError;
pub use host::{HostCall, MockHost, ScriptHost, Value};
pub use vm::{ScriptCursor, ScriptVM, StepOutcome, VmOptions, VmStats};
