//! Audio and cutscene module (Phase 5.3).
//!
//! Headless-first sound state:
//!
//! - [`flags`]: `flags.dat` gates (`SFX`, `MUSIC`, `FRONTEND`) with lossless
//!   round-trip preservation of unknown lines.
//! - [`tables`]: `wavs.dat` and `wsfx.dat` typed tables and lookups.
//! - [`wav`]: RIFF/WAVE PCM16 reader and header probe.
//! - [`assets`]: case-insensitive SFX/music/voice path resolution and
//!   missing-asset reports.
//! - [`engine`]: 64-slot cached SFX, streamed music, voice, attached SFX,
//!   volume controls, deterministic `advance(dt_ms)`, snapshots, and an
//!   optional cutscene player ticked by the same clock.
//! - [`events`]: backend trait, [`NullSoundBackend`], and event records.
//! - [`commands`]: script-facing command and predicate handlers.
//! - [`cutscene`]: `intro.bik` cutscene timeline, skip handling, and optional
//!   FFmpeg subprocess adapters.
//!
//! No audio device is opened and no game process is launched by this module.

pub mod assets;
pub mod commands;
pub mod cutscene;
pub mod engine;
pub mod error;
pub mod events;
pub mod flags;
pub mod tables;
pub mod wav;

pub use assets::*;
pub use commands::*;
pub use cutscene::*;
pub use engine::*;
pub use error::*;
pub use events::*;
pub use flags::*;
pub use tables::*;
pub use wav::*;
