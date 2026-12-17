//! Session configuration and script toggles.

use std::path::PathBuf;

/// Optional script execution limits and switches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptToggles {
    /// Load and register scripts from `data/script/*.s` during session creation.
    pub enabled: bool,
    /// Run SETUP blocks of non-level scripts once when the session is created.
    pub run_global_setup: bool,
    /// Run the active level script's SETUP block once when its map is loaded.
    pub run_level_setup: bool,
    /// Poll VIG blocks during [`crate::session::GameSession::tick`].
    pub poll_vigs: bool,
    /// Accept scripts with parse errors and record them instead of failing
    /// session creation.
    pub allow_parse_errors: bool,
    /// Maximum statements executed by one script run before an error.
    pub max_steps: usize,
    /// Maximum iterations of one `WHILE` loop before the loop is truncated.
    pub max_loop_iterations: usize,
    /// Maximum nested `RunS` / `TryToRunS` call depth.
    pub max_call_depth: usize,
}

impl Default for ScriptToggles {
    fn default() -> Self {
        Self {
            enabled: true,
            run_global_setup: true,
            run_level_setup: true,
            poll_vigs: true,
            allow_parse_errors: false,
            max_steps: 1_000_000,
            max_loop_iterations: 10_000,
            max_call_depth: 16,
        }
    }
}

/// Configuration for [`crate::session::GameSession::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionConfig {
    /// Root folder that contains `data/` and `levels/`.
    pub data_root: PathBuf,
    /// Deterministic simulation/RNG seed.
    pub seed: u64,
    /// Script loading, setup, polling, and loop limits.
    pub script: ScriptToggles,
}

impl SessionConfig {
    /// Config with seed `0` and default script toggles.
    pub fn new(data_root: impl Into<PathBuf>) -> Self {
        Self {
            data_root: data_root.into(),
            seed: 0,
            script: ScriptToggles::default(),
        }
    }

    /// Return a copy with a different seed.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// Return a copy with different script toggles.
    pub fn with_script_toggles(mut self, script: ScriptToggles) -> Self {
        self.script = script;
        self
    }

    /// Disable script loading, setup, and VIG polling.
    pub fn without_scripts(mut self) -> Self {
        self.script.enabled = false;
        self.script.run_global_setup = false;
        self.script.run_level_setup = false;
        self.script.poll_vigs = false;
        self
    }
}
