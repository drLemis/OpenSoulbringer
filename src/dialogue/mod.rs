//! Dialogue module (Phase 4.6).
//!
//! This module implements the dialogue state machine used by script dialogue
//! commands: speaking/line progression, multi-part voice naming, the 16-row
//! choice menu, `Choice`/`MENUEXIT` results, the 16-slot message queue,
//! widescreen/player-control/freeze flags, portrait caching and profile
//! selection, and localized text lookup with literal fallback.
//!
//! [`Dialogue`] is the mutable state machine. [`Dialogue::handle_command`]
//! accepts the canonical dialogue script command names and returns a
//! [`CommandOutcome`] that tells `GameSession` or a `ScriptHost` whether the
//! command completed, was dropped, or must wait for ticks, a choice selection,
//! or a character control action. [`DialogueView`] is the read-only snapshot
//! for tests and the renderer.
//!
//! No audio is opened or played; expected voice paths are exposed as data.
//! See `docs/notes/dialogue-implementation.md` for the full API and mapping to
//! the original engine behavior in `ghidra/notes/dialogue.md`.

mod dialogue;
mod error;
mod profile;
mod text;
mod voice;

pub use dialogue::{
    CHOICE_CAPACITY, CachedPortraitView, ChoiceLayout, ChoiceView, CommandOutcome,
    DEFAULT_CHOICE_PORTRAIT, DEFAULT_PORTRAIT_SLOT, DIALOGUE_HISTORY_CAPACITY, DIALOGUE_TICK_MS,
    Dialogue, DialogueHistoryEntry, DialogueView, LineView, MAX_MESSAGE_LENGTH,
    MESSAGE_QUEUE_CAPACITY, PORTRAIT_CACHE_CAPACITY, PORTRAIT_CACHE_FIRST_SLOT, TimingModel,
    chars_for_part,
};
pub use error::DialogueError;
pub use profile::{Profile, ProfileAbility, ProfileRegistry};
pub use text::{
    KEY_LEN, TextDictionary, is_valid_key, load_stage1_dictionary, load_uni_dictionary,
};
pub use voice::{
    DEFAULT_VOICE_LANGUAGE, MAX_VOICE_PARTS, VOICE_SUBTITLE_CHUNK_CHARS, VoicePartMap, part_letter,
    split_subtitle_parts, voice_file_name, voice_file_path,
};

/// Canonical lowercase script command names handled by [`Dialogue::handle_command`].
pub const DIALOGUE_COMMANDS: &[&str] = &[
    "addchoice",
    "cacheportrait",
    "changeprofileportrait",
    "clearchoices",
    "clearmessagequeue",
    "freezec",
    "getchoice",
    "playercontrol",
    "postmsg",
    "quicksay",
    "resetchoice",
    "say",
    "setchoicetoexit",
    "unfreezec",
    "unimportantsay",
    "uucomplete",
    "uusay",
    "widescreen",
];

/// Return true when `name` is a dialogue command (case-insensitive).
pub fn handles_command(name: &str) -> bool {
    DIALOGUE_COMMANDS
        .iter()
        .any(|command| command.eq_ignore_ascii_case(name))
}
