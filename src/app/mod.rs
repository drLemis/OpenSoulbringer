//! Application front end (Phase 5.1 game loop).
//!
//! - [`cli`]: engine command-line parser, usage, and dispatch.
//! - [`replay`]: deterministic headless replay, checkpoints, PNG frames, saves.
//! - [`replay_input`]: line-based replay input script parser.
//! - [`window`]: winit window, main menu, in-game view, HUD/dialogue overlays,
//!   input, audio runtime, and save-on-exit.
//! - [`common`]: shared settings resolution, save-target loading, UI asset
//!   fallback, audio runtime, and session rendering helpers.
//! - [`input`]: action-based binding map, mouse sensitivity/invert math, and
//!   pointer-capture state for QoL input options.
//! - [`inventory_view`]: view-only inventory sorting/filtering and verified
//!   item comparison tooltip data over snapshots.
//! - [`screens`]: Phase 6 P6.1 screen state machine, save-slot listing and
//!   validation, and view builders for load/save, options, inventory, journal,
//!   pause, credits, and message popups.
//! - [`terrain`]: Phase 6 P6.3 camera selection and `render3d` terrain view
//!   resources for the windowed loop and replay frames, with fallback to the
//!   orthographic world preview when terrain resources are unavailable.
//!
//! See `docs/notes/game-loop-implementation.md` and
//! `docs/notes/qol-implementation.md`.

pub mod camera;
pub mod cli;
pub mod common;
pub mod console;
pub mod hud_click;
pub mod input;
pub mod interpolation;
pub mod inventory_view;
pub mod parity;
pub mod play_model;
pub mod presentation;
pub mod replay;
pub mod replay_input;
pub mod screens;
pub mod terrain;
pub mod window;
pub mod window_state;

pub use cli::usage;
pub use console::DebugConsoleState;
/// Run the engine command-line entry point and return the process exit code.
pub fn run<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_owned())
        .collect();
    cli::run(&args)
}
