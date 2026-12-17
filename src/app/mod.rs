//! Application front end (Phase 5.1 game loop).
//!
//! - [`cli`]: engine command-line parser, usage, and dispatch.
//! - [`replay`]: deterministic headless replay, checkpoints, PNG frames, saves.
//! - [`replay_input`]: line-based replay input script parser.
//! - [`window`]: winit window, main menu, in-game view, HUD/dialogue overlays,
//!   input, audio runtime, and save-on-exit.
//! - [`common`]: shared settings resolution, save-target loading, UI asset
//!   fallback, audio runtime, and session rendering helpers.
//!
//! See `docs/notes/game-loop-implementation.md`.

pub mod cli;
pub mod common;
pub mod replay;
pub mod replay_input;
pub mod window;
pub mod window_state;

pub use cli::usage;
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
