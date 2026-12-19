//! Dialogue state machine, choice menu, message queue, and script command entry.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::error::DialogueError;
use super::profile::{Profile, ProfileRegistry, validate_character_id};
use super::text::{TextDictionary, validate_key};
use super::voice::{
    DEFAULT_VOICE_LANGUAGE, VoicePartMap, part_letter, split_subtitle_parts, voice_file_name,
    voice_file_path,
};

/// Maximum number of choice rows (`0x0213f3f0[16]` in the original engine).
pub const CHOICE_CAPACITY: usize = 16;
/// Fixed message-queue slot count (`0x0213f474[16]`).
pub const MESSAGE_QUEUE_CAPACITY: usize = 16;
/// Maximum byte length of a queued message (`char[16][256]` buffer).
pub const MAX_MESSAGE_LENGTH: usize = 256;
/// Portrait material slot used when no portrait is selected (`0x4E`).
pub const DEFAULT_PORTRAIT_SLOT: u32 = 0x4E;
/// First portrait cache material slot (`0x6d`).
pub const PORTRAIT_CACHE_FIRST_SLOT: u32 = 0x6D;
/// Number of cached portrait slots (`0x6d`, `0x6e`, `0x6f`).
pub const PORTRAIT_CACHE_CAPACITY: usize = 3;
/// Fallback portrait used by 1-argument `GetChoice` profiles (`tpage78.bin`).
pub const DEFAULT_CHOICE_PORTRAIT: &str = "tpage78.bin";
/// Maximum number of recent dialogue lines kept in the QoL in-memory history.
pub const DIALOGUE_HISTORY_CAPACITY: usize = 64;
/// Deterministic session tick length in milliseconds.
pub const DIALOGUE_TICK_MS: u64 = 100;

/// Deterministic headless timing model for dialogue line parts.
///
/// The original engine uses voice audio length and input advance state. With
/// no audio playback, each part lasts a deterministic number of ticks derived
/// from the number of text characters assigned to the part:
///
/// `duration = max(min_ticks_per_part, fixed_ticks_per_part + chars * ticks_per_character, 1)`
///
/// Characters are distributed across parts as evenly as possible; when the
/// count does not divide evenly, earlier parts receive one extra character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingModel {
    /// Ticks per displayed character.
    pub ticks_per_character: u64,
    /// Extra fixed ticks added to each part.
    pub fixed_ticks_per_part: u64,
    /// Minimum ticks for any part (at least one tick is always enforced).
    pub min_ticks_per_part: u64,
}

impl Default for TimingModel {
    fn default() -> Self {
        Self {
            ticks_per_character: 1,
            fixed_ticks_per_part: 0,
            min_ticks_per_part: 1,
        }
    }
}

impl TimingModel {
    /// Create an explicit timing model.
    pub fn new(
        ticks_per_character: u64,
        fixed_ticks_per_part: u64,
        min_ticks_per_part: u64,
    ) -> Self {
        Self {
            ticks_per_character,
            fixed_ticks_per_part,
            min_ticks_per_part,
        }
    }

    /// Deterministic duration in ticks for a part with `chars_in_part` characters.
    pub fn part_duration(&self, chars_in_part: usize) -> u64 {
        let chars = u64::try_from(chars_in_part).unwrap_or(u64::MAX);
        let scaled = chars
            .saturating_mul(self.ticks_per_character)
            .saturating_add(self.fixed_ticks_per_part);
        scaled.max(self.min_ticks_per_part).max(1)
    }
}

/// Number of characters assigned to `part_index` out of `total_chars`.
pub fn chars_for_part(total_chars: usize, part_count: usize, part_index: usize) -> usize {
    if part_count == 0 || part_index >= part_count {
        return 0;
    }
    let base = total_chars / part_count;
    let extra = total_chars % part_count;
    base + usize::from(part_index < extra)
}

/// Screen layout used by the choice hit-test helper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoiceLayout {
    /// Top Y coordinate of row 0.
    pub first_row_top: i32,
    /// Row height in pixels; row bounds are `[top, top + row_height)`.
    pub row_height: i32,
}

impl Default for ChoiceLayout {
    fn default() -> Self {
        Self {
            first_row_top: 260,
            row_height: 24,
        }
    }
}

/// Result of one dialogue script command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandOutcome {
    /// The command finished without waiting.
    Completed,
    /// `UnimportantSay` was dropped because a line was already active.
    Dropped,
    /// The caller must pump ticks until `is_speaking()` becomes false.
    WaitSpeech,
    /// The caller must resolve the active choice menu with a selection or skip.
    WaitChoice,
    /// The caller must complete or time out a character control action.
    WaitCharacter {
        char_id: String,
        timeout_ticks: Option<u64>,
    },
}

impl CommandOutcome {
    /// Return true when the command left dialogue waiting for external progress.
    pub fn is_blocking(&self) -> bool {
        matches!(
            self,
            Self::WaitSpeech | Self::WaitChoice | Self::WaitCharacter { .. }
        )
    }
}

/// Read-only snapshot of the active dialogue line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineView {
    pub id: String,
    pub text_key: String,
    pub text: String,
    pub speaker: Option<String>,
    pub portrait: Option<String>,
    pub portrait_slot: u32,
    pub voice_part: char,
    pub voice_file: String,
    pub voice_path: PathBuf,
    pub part_index: usize,
    pub part_count: usize,
    pub part_elapsed_ticks: u64,
    pub part_duration_ticks: u64,
    /// Current subtitle chunk displayed and voiced for this part.
    pub part_text: String,
    /// Monotonic line-start sequence, incremented for each started line.
    pub sequence: u64,
    pub hx_layout: bool,
    pub important: bool,
}

/// One recent dialogue line stored in the QoL in-memory history.
///
/// History is presentation-only state: it is never part of [`DialogueView`],
/// the save format, or simulation snapshots, and recording it never changes
/// ticks, RNG, scripts, or frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueHistoryEntry {
    /// Source line id passed to `Say` / `QuickSay` / `UnimportantSay`.
    pub line_id: String,
    /// Resolved speaker label when a profile matched, else `None`.
    pub speaker: Option<String>,
    /// Resolved localized line text.
    pub text: String,
}

/// Read-only snapshot of one choice row in display order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceView {
    /// Display row (`0..choice_count`).
    pub row: usize,
    /// Declared index byte returned when this row is selected.
    pub declared_index: u8,
    pub text_key: String,
    pub text: String,
    pub y_top: i32,
    pub y_bottom: i32,
    pub hovered: bool,
}

/// Read-only snapshot of one occupied portrait cache slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedPortraitView {
    pub slot: u32,
    pub file: String,
}

/// Read-only dialogue snapshot for tests and the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogueView {
    pub speaking: bool,
    pub current_line: Option<LineView>,
    pub current_text: Option<String>,
    pub speaker: Option<String>,
    pub portrait: Option<String>,
    pub portrait_slot: u32,
    pub hx_layout: bool,
    pub choices: Vec<ChoiceView>,
    pub menu_active: bool,
    pub selected_row: Option<usize>,
    pub selected_choice: Option<u8>,
    /// Current `Choice` result used by `SWITCH Choice`.
    pub last_choice: i32,
    pub menu_exit: bool,
    pub message_queue: Vec<String>,
    pub widescreen: bool,
    pub player_control: bool,
    pub frozen: Vec<String>,
    pub cached_portraits: Vec<CachedPortraitView>,
    /// Global skip flag (`0x0355910c`).
    pub skip_flag: bool,
    /// Global abort flag (`0x02b92004`).
    pub abort_flag: bool,
    /// `ChangeXP` profile field (`+0x4c`) values keyed by lowercase profile ID.
    pub profile_change_xp: BTreeMap<String, i32>,
    pub tick: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CurrentLine {
    id: String,
    text_key: String,
    text: String,
    speaker: Option<String>,
    portrait: Option<String>,
    portrait_slot: u32,
    hx_layout: bool,
    important: bool,
    char_count: usize,
    parts: Vec<String>,
    part_index: usize,
    part_count: usize,
    part_elapsed_ticks: u64,
    part_duration_ticks: u64,
    voice_part: char,
    voice_file: String,
    voice_path: PathBuf,
    sequence: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ChoiceRow {
    declared_index: u8,
    text_key: String,
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PortraitCacheSlot {
    file: String,
    stem_lower: String,
    last_used: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PortraitState {
    slot: u32,
    file: Option<String>,
}

impl Default for PortraitState {
    fn default() -> Self {
        Self {
            slot: DEFAULT_PORTRAIT_SLOT,
            file: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CharacterWait {
    char_id: String,
    key: String,
    remaining_ticks: Option<u64>,
}

/// Dialogue state machine owned by a game session or script host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialogue {
    dictionary: TextDictionary,
    profiles: ProfileRegistry,
    voice_parts: VoicePartMap,
    timing: TimingModel,
    choice_layout: ChoiceLayout,
    language: String,
    tick: u64,
    line_sequence: u64,
    speaking: bool,
    current: Option<CurrentLine>,
    choice_result: i32,
    choices: Vec<ChoiceRow>,
    menu_active: bool,
    selected_row: Option<usize>,
    selected_choice: Option<u8>,
    hovered_row: Option<usize>,
    message_queue: Vec<String>,
    widescreen: bool,
    player_control: bool,
    frozen: BTreeMap<String, String>,
    portrait_cache: Vec<PortraitCacheSlot>,
    portrait_clock: u64,
    current_portrait: PortraitState,
    pending_controls: BTreeSet<String>,
    active_char_wait: Option<CharacterWait>,
    skip_flag: bool,
    abort_flag: bool,
    warnings: Vec<String>,
    history: Vec<DialogueHistoryEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineStart {
    Started,
    Dropped,
    Blocked,
}

impl Default for Dialogue {
    fn default() -> Self {
        Self::new()
    }
}

impl Dialogue {
    /// Create an empty dialogue state with literal text fallback.
    pub fn new() -> Self {
        Self {
            dictionary: TextDictionary::new(),
            profiles: ProfileRegistry::new(),
            voice_parts: VoicePartMap::new(),
            timing: TimingModel::default(),
            choice_layout: ChoiceLayout::default(),
            language: DEFAULT_VOICE_LANGUAGE.to_owned(),
            tick: 0,
            line_sequence: 0,
            speaking: false,
            current: None,
            choice_result: 0,
            choices: Vec::new(),
            menu_active: false,
            selected_row: None,
            selected_choice: None,
            hovered_row: None,
            message_queue: Vec::new(),
            widescreen: false,
            player_control: true,
            frozen: BTreeMap::new(),
            portrait_cache: Vec::new(),
            portrait_clock: 0,
            current_portrait: PortraitState::default(),
            pending_controls: BTreeSet::new(),
            active_char_wait: None,
            skip_flag: false,
            abort_flag: false,
            warnings: Vec::new(),
            history: Vec::new(),
        }
    }

    /// Create dialogue state with an injected localized-text dictionary.
    pub fn with_dictionary(dictionary: TextDictionary) -> Self {
        Self {
            dictionary,
            ..Self::new()
        }
    }

    /// Builder: replace the profile registry.
    pub fn with_profiles(mut self, profiles: ProfileRegistry) -> Self {
        self.profiles = profiles;
        self
    }

    /// Builder: replace the timing model.
    pub fn with_timing(mut self, timing: TimingModel) -> Self {
        self.timing = timing;
        self
    }

    /// Builder: replace the voice part map.
    pub fn with_voice_parts(mut self, voice_parts: VoicePartMap) -> Self {
        self.voice_parts = voice_parts;
        self
    }

    /// Builder: set the voice language directory name (for expected voice paths).
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        self.language = language.into();
        self
    }

    /// Builder: replace the choice hit-test layout.
    pub fn with_choice_layout(mut self, choice_layout: ChoiceLayout) -> Self {
        self.choice_layout = choice_layout;
        self
    }

    /// Borrow the localized-text dictionary.
    pub fn dictionary(&self) -> &TextDictionary {
        &self.dictionary
    }

    /// Replace the localized-text dictionary.
    pub fn set_dictionary(&mut self, dictionary: TextDictionary) {
        self.dictionary = dictionary;
    }

    /// Borrow the profile registry.
    pub fn profiles(&self) -> &ProfileRegistry {
        &self.profiles
    }

    /// Mutably borrow the profile registry.
    pub fn profiles_mut(&mut self) -> &mut ProfileRegistry {
        &mut self.profiles
    }

    /// Register or replace a profile.
    pub fn register_profile(&mut self, profile: Profile) {
        self.profiles.register_profile(profile);
    }

    /// Map a character ID to a profile ID.
    pub fn register_character(
        &mut self,
        char_id: &str,
        profile_id: &str,
    ) -> Result<(), DialogueError> {
        self.profiles.register_character(char_id, profile_id)
    }

    /// Replace the timing model.
    pub fn set_timing(&mut self, timing: TimingModel) {
        self.timing = timing;
    }

    /// Borrow the timing model.
    pub fn timing(&self) -> &TimingModel {
        &self.timing
    }

    /// Mutably borrow the voice part map.
    pub fn voice_parts_mut(&mut self) -> &mut VoicePartMap {
        &mut self.voice_parts
    }

    /// Borrow the voice part map.
    pub fn voice_parts(&self) -> &VoicePartMap {
        &self.voice_parts
    }

    /// Replace the voice language directory name.
    pub fn set_language(&mut self, language: impl Into<String>) {
        self.language = language.into();
    }

    /// Current voice language directory name.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Replace the choice hit-test layout.
    pub fn set_choice_layout(&mut self, choice_layout: ChoiceLayout) {
        self.choice_layout = choice_layout;
    }

    /// Current choice hit-test layout.
    pub fn choice_layout(&self) -> ChoiceLayout {
        self.choice_layout
    }

    /// Simulated tick count.
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Return true when a dialogue line is active (`SPEAKING`).
    pub fn is_speaking(&self) -> bool {
        self.speaking
    }

    /// Trigger a blocking `Say` line.
    ///
    /// A `Say` call overwrites an active line (`important=1`) and returns
    /// [`CommandOutcome::WaitSpeech`], unless the abort or skip flag is set;
    /// in that case the original line-start path returns without changing any
    /// state and this call returns [`CommandOutcome::Completed`]. The caller
    /// pumps [`Dialogue::tick`] until [`Dialogue::is_speaking`] becomes false.
    pub fn say(
        &mut self,
        line_id: &str,
        portrait: Option<&str>,
    ) -> Result<CommandOutcome, DialogueError> {
        match self.start_line(line_id, portrait, true, "Say")? {
            LineStart::Started => Ok(CommandOutcome::WaitSpeech),
            LineStart::Dropped | LineStart::Blocked => Ok(CommandOutcome::Completed),
        }
    }

    /// Start a `QuickSay` line and return without waiting.
    ///
    /// Overwrites the active line and resets the voice part to `a` unless the
    /// abort or skip flag is set.
    pub fn quick_say(
        &mut self,
        line_id: &str,
        portrait: Option<&str>,
    ) -> Result<CommandOutcome, DialogueError> {
        let _ = self.start_line(line_id, portrait, true, "QuickSay")?;
        Ok(CommandOutcome::Completed)
    }

    /// Start an `UnimportantSay` line unless another line is active.
    ///
    /// When a line is already active, or the abort/skip flag is set, the call
    /// is dropped without changing any state. Otherwise the line starts and the
    /// command returns immediately.
    pub fn unimportant_say(
        &mut self,
        line_id: &str,
        portrait: Option<&str>,
    ) -> Result<CommandOutcome, DialogueError> {
        match self.start_line(line_id, portrait, false, "UnimportantSay")? {
            LineStart::Started => Ok(CommandOutcome::Completed),
            LineStart::Dropped | LineStart::Blocked => Ok(CommandOutcome::Dropped),
        }
    }

    /// Blocking wait for any active speech (`UUSay`).
    pub fn uu_say(&mut self) -> CommandOutcome {
        if self.speaking {
            CommandOutcome::WaitSpeech
        } else {
            CommandOutcome::Completed
        }
    }

    fn start_line(
        &mut self,
        line_id: &str,
        portrait_arg: Option<&str>,
        important: bool,
        command: &str,
    ) -> Result<LineStart, DialogueError> {
        validate_key("line id", line_id)?;
        if let Some(arg) = portrait_arg {
            if arg.trim().is_empty() {
                return Err(DialogueError::InvalidArgument {
                    command: command.to_owned(),
                    message: "portrait argument must not be empty".to_owned(),
                });
            }
        }
        // Line start checks (`FUN_005444ac`): abort first, then skip; both
        // return before any state mutation. Unimportant lines also drop while
        // another line is already speaking.
        if self.abort_flag || self.skip_flag {
            return Ok(LineStart::Blocked);
        }
        if !important && self.speaking {
            return Ok(LineStart::Dropped);
        }

        let text = self.resolve_text(line_id);
        let char_count = text.chars().count();
        let (portrait, speaker) = self.resolve_line_portrait(line_id, portrait_arg);
        let portrait = portrait.filter(|file| !file.trim().is_empty());
        let portrait_slot = self.apply_portrait(portrait.clone());

        // An explicit VoicePartMap entry keeps the injectable even-split test
        // behavior. Otherwise use the original 200-character subtitle chunker,
        // so each displayed chunk corresponds to one voice file part.
        let parts = match self.voice_parts.explicit(line_id) {
            Some(count) => {
                let count = usize::from(count.max(1));
                let chars: Vec<char> = text.chars().collect();
                let mut segments = Vec::with_capacity(count);
                let mut offset = 0usize;
                for index in 0..count {
                    let length = chars_for_part(char_count, count, index);
                    let end = offset.saturating_add(length).min(chars.len());
                    segments.push(chars[offset..end].iter().collect());
                    offset = end;
                }
                segments
            }
            None => split_subtitle_parts(&text),
        };
        let part_count = parts.len().max(1);
        let part_index = 0usize;
        let voice_part = part_letter(part_index).unwrap_or('a');
        let voice_file = voice_file_name(line_id, voice_part);
        let voice_path = voice_file_path(&self.language, line_id, voice_part);
        let part_chars = parts
            .first()
            .map(|part| part.chars().count())
            .unwrap_or(char_count);
        let part_duration_ticks = self.timing.part_duration(part_chars);
        let hx_layout = line_id
            .as_bytes()
            .get(..2)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"hx"));

        self.line_sequence = self.line_sequence.wrapping_add(1);
        let sequence = self.line_sequence;
        self.record_history(line_id, speaker.as_deref(), &text);
        self.speaking = true;
        self.current = Some(CurrentLine {
            id: line_id.to_owned(),
            text_key: line_id.to_owned(),
            text,
            speaker,
            portrait,
            portrait_slot,
            hx_layout,
            important,
            char_count,
            parts,
            part_index,
            part_count,
            part_elapsed_ticks: 0,
            part_duration_ticks,
            voice_part,
            voice_file,
            voice_path,
            sequence,
        });
        Ok(LineStart::Started)
    }

    fn record_history(&mut self, line_id: &str, speaker: Option<&str>, text: &str) {
        self.history.push(DialogueHistoryEntry {
            line_id: line_id.to_owned(),
            speaker: speaker.map(str::to_owned),
            text: text.to_owned(),
        });
        if self.history.len() > DIALOGUE_HISTORY_CAPACITY {
            let excess = self.history.len() - DIALOGUE_HISTORY_CAPACITY;
            self.history.drain(..excess);
        }
    }

    /// Recent dialogue lines in the order they started (oldest first, bounded
    /// by [`DIALOGUE_HISTORY_CAPACITY`]).
    pub fn history(&self) -> &[DialogueHistoryEntry] {
        &self.history
    }

    /// Cloned snapshot of the recent dialogue history.
    pub fn history_snapshot(&self) -> Vec<DialogueHistoryEntry> {
        self.history.clone()
    }

    /// Number of entries currently held in the in-memory history.
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    /// Clear the in-memory dialogue history.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    fn resolve_text(&self, key: &str) -> String {
        self.dictionary
            .lookup(key)
            .map(str::to_owned)
            .unwrap_or_else(|| key.to_owned())
    }

    fn resolve_line_portrait(
        &self,
        line_id: &str,
        portrait_arg: Option<&str>,
    ) -> (Option<String>, Option<String>) {
        if let Some(arg) = portrait_arg {
            if let Some(profile) = self.profiles.profile_for_character(arg) {
                let speaker = profile.speaker.clone().or_else(|| Some(profile.id.clone()));
                return (profile.portrait.clone(), speaker);
            }
            if let Some(portrait) = self.profiles.portrait_for_character(arg) {
                let speaker = self.profiles.speaker_for_character(arg).map(str::to_owned);
                return (Some(portrait.to_owned()), speaker);
            }
            if let Some(profile) = self.profiles.profile_for_code(arg) {
                let speaker = profile.speaker.clone().or_else(|| Some(profile.id.clone()));
                return (profile.portrait.clone(), speaker);
            }
            if arg.contains('.') {
                return (Some(arg.to_owned()), None);
            }
            return (None, None);
        }

        let prefix = line_id.get(..2).unwrap_or(line_id);
        if let Some(profile) = self.profiles.profile_for_code(prefix) {
            let speaker = profile.speaker.clone().or_else(|| Some(profile.id.clone()));
            return (profile.portrait.clone(), speaker);
        }
        (None, None)
    }

    fn apply_portrait(&mut self, file: Option<String>) -> u32 {
        match file {
            Some(file) => {
                let slot = self.cache_portrait_slot(&file);
                self.current_portrait = PortraitState {
                    slot,
                    file: Some(file),
                };
                slot
            }
            None => {
                self.current_portrait = PortraitState::default();
                DEFAULT_PORTRAIT_SLOT
            }
        }
    }

    fn cache_portrait_slot(&mut self, filename: &str) -> u32 {
        let stem_lower = portrait_stem(filename).to_ascii_lowercase();
        self.portrait_clock = self.portrait_clock.wrapping_add(1);
        let clock = self.portrait_clock;

        if let Some(index) = self
            .portrait_cache
            .iter()
            .position(|slot| slot.stem_lower == stem_lower)
        {
            self.portrait_cache[index].last_used = clock;
            self.portrait_cache[index].file = filename.to_owned();
            return PORTRAIT_CACHE_FIRST_SLOT + index as u32;
        }

        if self.portrait_cache.len() < PORTRAIT_CACHE_CAPACITY {
            self.portrait_cache.push(PortraitCacheSlot {
                file: filename.to_owned(),
                stem_lower,
                last_used: clock,
            });
            let index = self.portrait_cache.len() - 1;
            return PORTRAIT_CACHE_FIRST_SLOT + index as u32;
        }

        let index = self
            .portrait_cache
            .iter()
            .enumerate()
            .min_by_key(|(index, slot)| (slot.last_used, *index))
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.portrait_cache[index] = PortraitCacheSlot {
            file: filename.to_owned(),
            stem_lower,
            last_used: clock,
        };
        PORTRAIT_CACHE_FIRST_SLOT + index as u32
    }

    /// Cache a portrait filename and return its material slot (`0x6d..=0x6f`).
    ///
    /// Comparison ignores case and a four-character `.bin`/`.b16` extension.
    /// Existing entries are reused and their use clock is refreshed. When all
    /// three slots are occupied, the least recently used slot is replaced
    /// (lowest slot index breaks ties).
    pub fn cache_portrait(&mut self, filename: &str) -> Result<u32, DialogueError> {
        if filename.trim().is_empty() {
            return Err(DialogueError::InvalidArgument {
                command: "CachePortrait".to_owned(),
                message: "portrait filename must not be empty".to_owned(),
            });
        }
        Ok(self.cache_portrait_slot(filename))
    }

    /// Replace a character/profile portrait filename.
    pub fn change_profile_portrait(
        &mut self,
        char_id: &str,
        filename: &str,
    ) -> Result<(), DialogueError> {
        validate_character_id("ChangeProfilePortrait", char_id)?;
        if filename.trim().is_empty() {
            return Err(DialogueError::InvalidArgument {
                command: "ChangeProfilePortrait".to_owned(),
                message: "portrait filename must not be empty".to_owned(),
            });
        }
        self.profiles.change_profile_portrait(char_id, filename);
        Ok(())
    }

    /// Override the active part's duration from probed voice audio length.
    ///
    /// Windowed play uses the resolved WAV duration (the original engine arms
    /// its part timer from the voice file in `0x4513c4`). Headless dialogue
    /// keeps the deterministic [`TimingModel`] tick duration. Returns `true`
    /// when a line is active.
    pub fn set_active_part_duration_ms(&mut self, duration_ms: u64) -> bool {
        let Some(line) = self.current.as_mut() else {
            return false;
        };
        line.part_duration_ticks = duration_ms.div_ceil(DIALOGUE_TICK_MS).max(1);
        true
    }

    /// Advance the deterministic simulation by one tick.
    pub fn tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);

        let mut completed_wait_key: Option<String> = None;
        let mut clear_wait = false;
        if let Some(wait) = self.active_char_wait.as_mut() {
            if let Some(remaining) = wait.remaining_ticks.as_mut() {
                if *remaining > 0 {
                    *remaining -= 1;
                }
                if *remaining == 0 {
                    completed_wait_key = Some(wait.key.clone());
                    clear_wait = true;
                }
            }
        }
        if let Some(key) = completed_wait_key {
            self.pending_controls.remove(&key);
        }
        if clear_wait {
            self.active_char_wait = None;
        }

        let timing = self.timing;
        let language = self.language.clone();
        let mut finished_line = false;
        if let Some(line) = self.current.as_mut() {
            line.part_elapsed_ticks = line.part_elapsed_ticks.saturating_add(1);
            if line.part_elapsed_ticks >= line.part_duration_ticks {
                if line.part_index + 1 < line.part_count {
                    line.part_index += 1;
                    line.part_elapsed_ticks = 0;
                    if let Some(letter) = part_letter(line.part_index) {
                        line.voice_part = letter;
                        line.voice_file = voice_file_name(&line.id, letter);
                        line.voice_path = voice_file_path(&language, &line.id, letter);
                    }
                    let chars = line
                        .parts
                        .get(line.part_index)
                        .map(|part| part.chars().count())
                        .unwrap_or_else(|| {
                            chars_for_part(line.char_count, line.part_count, line.part_index)
                        });
                    line.part_duration_ticks = timing.part_duration(chars);
                } else {
                    finished_line = true;
                }
            }
        }
        if finished_line {
            self.speaking = false;
            self.current = None;
        }
        self.tick
    }

    /// Advance the deterministic simulation by `ticks` ticks.
    pub fn advance_ticks(&mut self, ticks: u64) -> u64 {
        for _ in 0..ticks {
            self.tick();
        }
        self.tick
    }

    /// True when the global skip flag (`0x0355910c`) is set.
    pub fn skip_flag(&self) -> bool {
        self.skip_flag
    }

    /// True when the global abort flag (`0x02b92004`) is set.
    pub fn abort_flag(&self) -> bool {
        self.abort_flag
    }

    /// Set or clear the global skip flag (`0x0355910c`).
    ///
    /// Setting skip while a choice menu is active forces `Choice = 0` and
    /// closes the menu, matching the `GetChoice` skip/abort result rule.
    pub fn set_skip_flag(&mut self, active: bool) {
        self.skip_flag = active;
        if active && self.menu_active {
            self.cancel_choice();
        }
    }

    /// Set or clear the global abort flag (`0x02b92004`).
    ///
    /// Setting abort clears the speaking flag (`0x0213f46c = 0`) and closes any
    /// active choice menu with result `0`.
    pub fn set_abort_flag(&mut self, active: bool) {
        self.abort_flag = active;
        if active {
            self.speaking = false;
            self.current = None;
            if self.menu_active {
                self.cancel_choice();
            }
        }
    }

    /// Clear both interrupt flags (for example when the dialogue/input mode
    /// returns to `0`).
    pub fn clear_interrupt_flags(&mut self) {
        self.skip_flag = false;
        self.abort_flag = false;
    }

    /// Per-frame interrupt flag update modeled on `0x58d900`.
    ///
    /// - `mode == 0`: clears both the skip flag and the abort flag.
    /// - `mode != 0`: a held skip key sets the skip flag; a held abort key sets
    ///   the abort flag and clears speaking only while no choice menu is
    ///   active. Active choice menus are resolved with result `0` on skip/abort.
    pub fn update_input_flags(&mut self, mode: u8, skip_held: bool, abort_held: bool) {
        if mode == 0 {
            self.clear_interrupt_flags();
            return;
        }
        if skip_held {
            self.skip_flag = true;
        }
        if abort_held && !self.menu_active {
            self.speaking = false;
            self.current = None;
            self.abort_flag = true;
        }
        if self.menu_active && (self.skip_flag || skip_held || abort_held) {
            self.cancel_choice();
        }
    }

    /// Finish the active speech line immediately.
    pub fn skip_speech(&mut self) -> bool {
        let was_speaking = self.speaking;
        self.speaking = false;
        self.current = None;
        was_speaking
    }

    /// Cancel an active choice menu with the skip/abort result `0`.
    ///
    /// Resolving the menu drops its displayed rows while preserving the
    /// `Choice` result and selection snapshot fields.
    pub fn cancel_choice(&mut self) -> bool {
        let was_active = self.menu_active;
        if was_active {
            self.choice_result = 0;
            self.menu_active = false;
            self.selected_row = None;
            self.selected_choice = None;
            self.clear_choices();
        }
        was_active
    }

    /// Apply skip/abort to both speech and an active choice menu.
    pub fn skip(&mut self) {
        self.skip_speech();
        self.cancel_choice();
    }

    /// Set `Choice = -1` (`ResetChoice`).
    pub fn reset_choice(&mut self) {
        self.choice_result = -1;
    }

    /// Set `Choice = 0` (`SetChoiceToExit`).
    pub fn set_choice_to_exit(&mut self) {
        self.choice_result = 0;
    }

    /// Predicate `MENUEXIT`: true iff `Choice == 0`.
    pub fn menu_exit(&self) -> bool {
        self.choice_result == 0
    }

    /// Last `Choice` result used by `SWITCH Choice`.
    pub fn last_choice(&self) -> i32 {
        self.choice_result
    }

    /// Clear the displayed choice list (`ClearChoices`).
    ///
    /// The original `ClearChoices` handler sets the row count to zero. The
    /// dialogue engine also drops rows when a menu resolves so stale choices
    /// cannot leak into later lines or conversations. The `Choice` result and
    /// selection snapshot fields are not modified here.
    pub fn clear_choices(&mut self) {
        self.choices.clear();
        self.hovered_row = None;
    }

    /// Number of choice rows currently stored.
    pub fn choice_count(&self) -> usize {
        self.choices.len()
    }

    /// Add one choice row in display order (`AddChoice <index> <text-id>`).
    pub fn add_choice(&mut self, index: u8, text_key: &str) -> Result<(), DialogueError> {
        validate_key("choice text id", text_key)?;
        if self.choices.len() >= CHOICE_CAPACITY {
            return Err(DialogueError::ChoiceListFull {
                capacity: CHOICE_CAPACITY,
            });
        }
        let text = self.resolve_text(text_key);
        self.choices.push(ChoiceRow {
            declared_index: index,
            text_key: text_key.to_owned(),
            text,
        });
        Ok(())
    }

    /// Enter the blocking choice menu (`GetChoice <char-id> [portrait]`).
    ///
    /// An unknown character ID records the original-style warning, writes
    /// `Choice = 0`, and returns [`CommandOutcome::Completed`]. If the skip or
    /// abort flag is active on entry, `GetChoice` forces `Choice = 0`, clears
    /// the abort flag (cleared on entry to `0x54a8c0`), and returns
    /// [`CommandOutcome::Completed`]. Otherwise the menu becomes active and
    /// returns [`CommandOutcome::WaitChoice`].
    pub fn get_choice(
        &mut self,
        char_id: &str,
        portrait: Option<&str>,
    ) -> Result<CommandOutcome, DialogueError> {
        validate_character_id("GetChoice", char_id)?;
        if let Some(file) = portrait {
            if file.trim().is_empty() {
                return Err(DialogueError::InvalidArgument {
                    command: "GetChoice".to_owned(),
                    message: "portrait argument must not be empty".to_owned(),
                });
            }
        }

        // Abort is cleared on entry to GetChoice/0x54a8c0; an active skip or
        // abort state forces Choice = 0 without waiting.
        let interrupted = self.skip_flag || self.abort_flag;
        self.abort_flag = false;
        if interrupted {
            self.choice_result = 0;
            self.menu_active = false;
            self.selected_row = None;
            self.selected_choice = None;
            self.clear_choices();
            return Ok(CommandOutcome::Completed);
        }

        let known = self.profiles.is_known_character(char_id);
        if known && self.choices.is_empty() {
            return Err(DialogueError::EmptyChoiceList);
        }

        if let Some(file) = portrait {
            let file = file.to_owned();
            let slot = self.cache_portrait_slot(&file);
            self.current_portrait = PortraitState {
                slot,
                file: Some(file),
            };
        } else {
            let file = self
                .profiles
                .portrait_for_character(char_id)
                .unwrap_or(DEFAULT_CHOICE_PORTRAIT)
                .to_owned();
            let slot = self.cache_portrait_slot(&file);
            self.current_portrait = PortraitState {
                slot,
                file: Some(file),
            };
        }

        if !known {
            self.warnings.push(format!(
                "warning, UUChosen() - no player with name {char_id} found."
            ));
            self.choice_result = 0;
            self.menu_active = false;
            self.selected_row = None;
            self.selected_choice = None;
            self.clear_choices();
            return Ok(CommandOutcome::Completed);
        }

        self.menu_active = true;
        self.selected_row = None;
        self.selected_choice = None;
        self.hovered_row = None;
        Ok(CommandOutcome::WaitChoice)
    }

    /// Return true when the choice menu is waiting for a selection.
    pub fn menu_active(&self) -> bool {
        self.menu_active
    }

    /// Return true when a character control completion is pending.
    pub fn has_pending_control(&self, char_id: &str) -> bool {
        self.pending_controls
            .contains(&char_id.to_ascii_lowercase())
    }

    /// Return pending control character keys in deterministic order.
    pub fn pending_control_names(&self) -> Vec<String> {
        self.pending_controls.iter().cloned().collect()
    }

    /// Clear all pending control actions and any active character wait.
    pub fn clear_pending_controls(&mut self) {
        self.pending_controls.clear();
        self.active_char_wait = None;
    }

    /// Mark a character's control action as in progress for `UUComplete`.
    pub fn begin_control_action(&mut self, char_id: &str) -> Result<(), DialogueError> {
        validate_character_id("begin_control_action", char_id)?;
        self.pending_controls.insert(char_id.to_ascii_lowercase());
        Ok(())
    }

    /// Mark a character's control action complete, resolving a pending wait.
    pub fn complete_control_action(&mut self, char_id: &str) -> bool {
        let key = char_id.to_ascii_lowercase();
        let removed = self.pending_controls.remove(&key);
        if self
            .active_char_wait
            .as_ref()
            .is_some_and(|wait| wait.key == key)
        {
            self.active_char_wait = None;
        }
        removed
    }

    /// Blocking completion wait for a character's current control action.
    ///
    /// When no action is pending the command completes immediately. A timeout
    /// in ticks clears the pending action when it expires.
    pub fn uu_complete(
        &mut self,
        char_id: &str,
        timeout_ticks: Option<u64>,
    ) -> Result<CommandOutcome, DialogueError> {
        validate_character_id("UUComplete", char_id)?;
        let key = char_id.to_ascii_lowercase();
        if !self.pending_controls.contains(&key) {
            return Ok(CommandOutcome::Completed);
        }
        if timeout_ticks == Some(0) {
            self.pending_controls.remove(&key);
            if self
                .active_char_wait
                .as_ref()
                .is_some_and(|wait| wait.key == key)
            {
                self.active_char_wait = None;
            }
            return Ok(CommandOutcome::Completed);
        }
        self.active_char_wait = Some(CharacterWait {
            char_id: char_id.to_owned(),
            key,
            remaining_ticks: timeout_ticks,
        });
        Ok(CommandOutcome::WaitCharacter {
            char_id: char_id.to_owned(),
            timeout_ticks,
        })
    }

    /// Bounds `[top, bottom)` of a displayed choice row.
    pub fn choice_row_bounds(&self, row: usize) -> Option<(i32, i32)> {
        if row >= self.choices.len() {
            return None;
        }
        Some(self.unchecked_row_bounds(row))
    }

    fn unchecked_row_bounds(&self, row: usize) -> (i32, i32) {
        let row_i32 = i32::try_from(row).unwrap_or(i32::MAX);
        let top = self
            .choice_layout
            .first_row_top
            .saturating_add(row_i32.saturating_mul(self.choice_layout.row_height));
        let bottom = top.saturating_add(self.choice_layout.row_height);
        (top, bottom)
    }

    /// Hit-test a pointer Y coordinate against the active choice rows.
    pub fn hit_test_choice(&self, pointer_y: i32) -> Option<usize> {
        if !self.menu_active {
            return None;
        }
        for row in 0..self.choices.len() {
            let (top, bottom) = self.unchecked_row_bounds(row);
            if pointer_y >= top && pointer_y < bottom {
                return Some(row);
            }
        }
        None
    }

    /// Update the hovered row from a pointer Y coordinate.
    pub fn hover_choice_at(&mut self, pointer_y: i32) -> Option<usize> {
        let row = self.hit_test_choice(pointer_y);
        self.hovered_row = row;
        row
    }

    /// Select a displayed row, writing its declared index byte into `Choice`.
    ///
    /// The resolved menu rows are cleared after the declared index is captured;
    /// the `Choice` result and selection snapshot fields remain available for
    /// the script's `SWITCH Choice` and view snapshots.
    pub fn select_choice_row(&mut self, row: usize) -> Result<u8, DialogueError> {
        if !self.menu_active {
            return Err(DialogueError::ChoiceMenuNotActive);
        }
        if row >= self.choices.len() {
            return Err(DialogueError::InvalidChoiceRow {
                row,
                count: self.choices.len(),
            });
        }
        let declared = self.choices[row].declared_index;
        self.choice_result = i32::from(declared);
        self.selected_row = Some(row);
        self.selected_choice = Some(declared);
        self.menu_active = false;
        self.clear_choices();
        Ok(declared)
    }

    /// Select the first row whose declared index equals `declared`.
    pub fn select_choice_declared(&mut self, declared: u8) -> Result<usize, DialogueError> {
        if !self.menu_active {
            return Err(DialogueError::ChoiceMenuNotActive);
        }
        let Some(row) = self
            .choices
            .iter()
            .position(|choice| choice.declared_index == declared)
        else {
            return Err(DialogueError::ChoiceNotFound { index: declared });
        };
        self.select_choice_row(row)?;
        Ok(row)
    }

    /// Hit-test a pointer click and select the hit row when one exists.
    pub fn click_choice_at(&mut self, pointer_y: i32) -> Result<Option<u8>, DialogueError> {
        if !self.menu_active {
            return Ok(None);
        }
        match self.hit_test_choice(pointer_y) {
            Some(row) => Ok(Some(self.select_choice_row(row)?)),
            None => {
                self.hovered_row = None;
                Ok(None)
            }
        }
    }

    /// Set the `Widescreen` flag.
    pub fn set_widescreen(&mut self, enabled: bool) {
        self.widescreen = enabled;
    }

    /// Current `Widescreen` flag.
    pub fn widescreen(&self) -> bool {
        self.widescreen
    }

    /// Set the `PlayerControl` flag.
    pub fn set_player_control(&mut self, enabled: bool) {
        self.player_control = enabled;
    }

    /// Current `PlayerControl` flag.
    pub fn player_control(&self) -> bool {
        self.player_control
    }

    /// Freeze a character ID (`FreezeC`).
    pub fn freeze_character(&mut self, char_id: &str) -> Result<(), DialogueError> {
        validate_character_id("FreezeC", char_id)?;
        self.frozen
            .insert(char_id.to_ascii_lowercase(), char_id.to_owned());
        Ok(())
    }

    /// Unfreeze a character ID (`UnFreezeC`).
    pub fn unfreeze_character(&mut self, char_id: &str) -> Result<(), DialogueError> {
        validate_character_id("UnFreezeC", char_id)?;
        self.frozen.remove(&char_id.to_ascii_lowercase());
        Ok(())
    }

    /// Return true when `char_id` is frozen (case-insensitive).
    pub fn is_frozen(&self, char_id: &str) -> bool {
        self.frozen.contains_key(&char_id.to_ascii_lowercase())
    }

    /// Append a topic ID to the 16-slot message queue (`PostMsg`).
    pub fn post_message(&mut self, topic_id: &str) -> Result<(), DialogueError> {
        if topic_id.is_empty()
            || topic_id.len() > MAX_MESSAGE_LENGTH - 1
            || topic_id.as_bytes().contains(&0)
        {
            return Err(DialogueError::InvalidArgument {
                command: "PostMsg".to_owned(),
                message: format!(
                    "topic id must be 1..={} bytes without NUL",
                    MAX_MESSAGE_LENGTH - 1
                ),
            });
        }
        if self.message_queue.len() >= MESSAGE_QUEUE_CAPACITY {
            return Err(DialogueError::MessageQueueFull {
                capacity: MESSAGE_QUEUE_CAPACITY,
            });
        }
        self.message_queue.push(topic_id.to_owned());
        Ok(())
    }

    /// Clear the message queue (`ClearMessageQueue`).
    pub fn clear_message_queue(&mut self) {
        self.message_queue.clear();
    }

    /// Borrow the queued messages in arrival order.
    pub fn message_queue(&self) -> &[String] {
        &self.message_queue
    }

    /// Evaluate the original `MSG-<id>` predicate against the message queue.
    ///
    /// The `MSG-` prefix is stripped when present. A queued message matches
    /// case-insensitively when it equals the remainder or the remainder without
    /// its first character (so `MSG-iASH` matches queued `iASH` or `ASH`).
    pub fn matches_message_condition(&self, atom: &str) -> bool {
        let topic = if atom.len() >= 4
            && atom
                .as_bytes()
                .get(..4)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"MSG-"))
        {
            &atom[4..]
        } else {
            atom
        };
        if topic.is_empty() {
            return false;
        }
        let alternate = topic.get(1..);
        self.message_queue.iter().any(|queued| {
            queued.eq_ignore_ascii_case(topic)
                || alternate
                    .filter(|alt| !alt.is_empty())
                    .is_some_and(|alt| queued.eq_ignore_ascii_case(alt))
        })
    }

    /// Warnings recorded by dialogue commands (unknown `GetChoice` character).
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Take and clear recorded warnings.
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// Produce a read-only snapshot for tests and rendering.
    pub fn view(&self) -> DialogueView {
        let current_line = self.current.as_ref().map(|line| {
            let part_text = line
                .parts
                .get(line.part_index)
                .cloned()
                .unwrap_or_else(|| line.text.clone());
            LineView {
                id: line.id.clone(),
                text_key: line.text_key.clone(),
                text: line.text.clone(),
                speaker: line.speaker.clone(),
                portrait: line.portrait.clone(),
                portrait_slot: line.portrait_slot,
                voice_part: line.voice_part,
                voice_file: line.voice_file.clone(),
                voice_path: line.voice_path.clone(),
                part_index: line.part_index,
                part_count: line.part_count,
                part_elapsed_ticks: line.part_elapsed_ticks,
                part_duration_ticks: line.part_duration_ticks,
                part_text,
                sequence: line.sequence,
                hx_layout: line.hx_layout,
                important: line.important,
            }
        });
        let choices = self
            .choices
            .iter()
            .enumerate()
            .map(|(row, choice)| {
                let (y_top, y_bottom) = self.unchecked_row_bounds(row);
                ChoiceView {
                    row,
                    declared_index: choice.declared_index,
                    text_key: choice.text_key.clone(),
                    text: choice.text.clone(),
                    y_top,
                    y_bottom,
                    hovered: self.hovered_row == Some(row),
                }
            })
            .collect();
        let cached_portraits = self
            .portrait_cache
            .iter()
            .enumerate()
            .map(|(index, slot)| CachedPortraitView {
                slot: PORTRAIT_CACHE_FIRST_SLOT + index as u32,
                file: slot.file.clone(),
            })
            .collect();
        let frozen = self.frozen.values().cloned().collect();

        DialogueView {
            speaking: self.speaking,
            current_text: current_line.as_ref().map(|line| line.part_text.clone()),
            speaker: current_line.as_ref().and_then(|line| line.speaker.clone()),
            hx_layout: current_line.as_ref().is_some_and(|line| line.hx_layout),
            current_line,
            portrait: self.current_portrait.file.clone(),
            portrait_slot: self.current_portrait.slot,
            choices,
            menu_active: self.menu_active,
            selected_row: self.selected_row,
            selected_choice: self.selected_choice,
            last_choice: self.choice_result,
            menu_exit: self.menu_exit(),
            message_queue: self.message_queue.clone(),
            widescreen: self.widescreen,
            player_control: self.player_control,
            frozen,
            cached_portraits,
            skip_flag: self.skip_flag,
            abort_flag: self.abort_flag,
            profile_change_xp: self.profiles.change_xp_values(),
            tick: self.tick,
        }
    }

    /// Alias for [`Dialogue::view`].
    pub fn snapshot(&self) -> DialogueView {
        self.view()
    }

    /// Handle one dialogue script command by canonical command name and string
    /// arguments. Command names and literal values are case-insensitive.
    ///
    /// See the module documentation in `docs/notes/dialogue-implementation.md`
    /// for the argument forms and blocking outcomes.
    pub fn handle_command(
        &mut self,
        name: &str,
        args: &[&str],
    ) -> Result<CommandOutcome, DialogueError> {
        let command = name.to_ascii_lowercase();
        match command.as_str() {
            "say" => {
                expect_args(&command, args, 1, 2, "<line-id> [portrait.bin]")?;
                self.say(args[0], args.get(1).copied())
            }
            "quicksay" => {
                expect_args(&command, args, 1, 2, "<line-id> [portrait.bin]")?;
                self.quick_say(args[0], args.get(1).copied())
            }
            "unimportantsay" => {
                expect_args(&command, args, 1, 2, "<line-id> [portrait.bin]")?;
                self.unimportant_say(args[0], args.get(1).copied())
            }
            "uusay" => {
                expect_args(&command, args, 0, 0, "no arguments")?;
                Ok(self.uu_say())
            }
            "resetchoice" => {
                expect_args(&command, args, 0, 0, "no arguments")?;
                self.reset_choice();
                Ok(CommandOutcome::Completed)
            }
            "setchoicetoexit" => {
                expect_args(&command, args, 0, 0, "no arguments")?;
                self.set_choice_to_exit();
                Ok(CommandOutcome::Completed)
            }
            "clearchoices" => {
                expect_args(&command, args, 0, 0, "no arguments")?;
                self.clear_choices();
                Ok(CommandOutcome::Completed)
            }
            "addchoice" => {
                expect_args(&command, args, 2, 2, "<index> <text-id>")?;
                let parsed =
                    args[0]
                        .parse::<i64>()
                        .map_err(|_| DialogueError::InvalidArgument {
                            command: command.clone(),
                            message: format!("choice index '{}' is not an integer", args[0]),
                        })?;
                if !(0..=255).contains(&parsed) {
                    return Err(DialogueError::InvalidChoiceIndex { index: parsed });
                }
                self.add_choice(parsed as u8, args[1])?;
                Ok(CommandOutcome::Completed)
            }
            "getchoice" => {
                expect_args(&command, args, 1, 2, "<char-id> [portrait.bin]")?;
                self.get_choice(args[0], args.get(1).copied())
            }
            "widescreen" => {
                expect_args(&command, args, 1, 1, "TRUE|FALSE")?;
                let enabled = parse_true_false(&command, args[0])?;
                self.set_widescreen(enabled);
                Ok(CommandOutcome::Completed)
            }
            "playercontrol" => {
                expect_args(&command, args, 1, 1, "On|Off")?;
                let enabled = parse_on_off(&command, args[0])?;
                self.set_player_control(enabled);
                Ok(CommandOutcome::Completed)
            }
            "freezec" => {
                expect_args(&command, args, 1, 1, "<char-id>")?;
                self.freeze_character(args[0])?;
                Ok(CommandOutcome::Completed)
            }
            "unfreezec" => {
                expect_args(&command, args, 1, 1, "<char-id>")?;
                self.unfreeze_character(args[0])?;
                Ok(CommandOutcome::Completed)
            }
            "cacheportrait" => {
                expect_args(&command, args, 1, 1, "<file.bin>")?;
                self.cache_portrait(args[0])?;
                Ok(CommandOutcome::Completed)
            }
            "changeprofileportrait" => {
                expect_args(&command, args, 2, 2, "<char-id> <file.bin>")?;
                self.change_profile_portrait(args[0], args[1])?;
                Ok(CommandOutcome::Completed)
            }
            "postmsg" => {
                expect_args(&command, args, 1, 1, "<topic-id>")?;
                self.post_message(args[0])?;
                Ok(CommandOutcome::Completed)
            }
            "clearmessagequeue" => {
                expect_args(&command, args, 0, 0, "no arguments")?;
                self.clear_message_queue();
                Ok(CommandOutcome::Completed)
            }
            "uucomplete" => {
                expect_args(&command, args, 1, 2, "<char-id> [timeout]")?;
                let timeout =
                    match args.get(1) {
                        Some(token) => Some(token.parse::<u64>().map_err(|_| {
                            DialogueError::InvalidArgument {
                                command: command.clone(),
                                message: format!(
                                    "timeout '{}' is not a non-negative integer",
                                    token
                                ),
                            }
                        })?),
                        None => None,
                    };
                self.uu_complete(args[0], timeout)
            }
            _ => Err(DialogueError::UnknownCommand {
                name: name.to_owned(),
            }),
        }
    }
}

fn expect_args(
    command: &str,
    args: &[&str],
    min: usize,
    max: usize,
    usage: &str,
) -> Result<(), DialogueError> {
    if args.len() < min || args.len() > max {
        Err(DialogueError::InvalidArgument {
            command: command.to_owned(),
            message: format!(
                "expected {usage} ({min}..={max} arguments), got {} argument(s)",
                args.len()
            ),
        })
    } else {
        Ok(())
    }
}

fn parse_true_false(command: &str, value: &str) -> Result<bool, DialogueError> {
    if value.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if value.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(DialogueError::InvalidArgument {
            command: command.to_owned(),
            message: format!("expected TRUE or FALSE, got '{value}'"),
        })
    }
}

fn parse_on_off(command: &str, value: &str) -> Result<bool, DialogueError> {
    if value.eq_ignore_ascii_case("on") {
        Ok(true)
    } else if value.eq_ignore_ascii_case("off") {
        Ok(false)
    } else {
        Err(DialogueError::InvalidArgument {
            command: command.to_owned(),
            message: format!("expected On or Off, got '{value}'"),
        })
    }
}

fn portrait_stem(filename: &str) -> &str {
    let bytes = filename.as_bytes();
    if bytes.len() > 4 && bytes[bytes.len() - 4] == b'.' {
        &filename[..filename.len() - 4]
    } else {
        filename
    }
}
