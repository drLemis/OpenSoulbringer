//! OpenSoulbringer engine library.
//!
//! Phase 5.1 adds the engine command-line front end, deterministic headless
//! replay with checkpoints/frames, and the windowed game loop over the shared
//! settings, session, renderer, text/UI, audio, and save modules.

pub mod ai;
pub mod animation;
pub mod app;
pub mod audio;
pub mod combat;
pub mod config;
pub mod d3d7;
pub mod data;
pub mod diagnostics;
pub mod dialogue;
pub mod entity;
mod inspect;
pub mod inventory;
pub mod launcher;
pub mod render3d;
pub mod renderer;
pub mod save;
pub mod script;
pub mod session;
pub mod text;
pub mod world;

/// Package version reported by `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Return the command-line usage text.
pub fn usage() -> String {
    app::usage()
}

/// Run the command-line entry point and return the process exit code.
pub fn run<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    app::run(args)
}
