//! Headless audio playback state machine.
//!
//! The engine owns the 64-slot cached SFX table, the single streamed music
//! object, the single voice stream, attached SFX entries, and the cutscene
//! timeline. Hardware output sits behind [`SoundBackend`]; [`NullSoundBackend`]
//! records every start/stop/fade/loop call without making sound.
//!
//! All time advances through deterministic millisecond ticks. No device, timer
//! thread, or process working-directory change is used.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::data::bink::VideoFrame;

use super::assets::{AudioAssets, MissingAssetTracker};
use super::cutscene::{
    CutsceneAudioSource, CutsceneAudioStartRequest, CutsceneAudioStopReason, CutsceneEndReason,
    CutsceneEvent, CutsceneFrameSource, CutscenePlayer, CutsceneSnapshot, FfmpegAudioSource,
};
use super::events::{
    AudioEvent, AudioEventKind, AudioVolumes, MusicStartRequest, MusicStopReason, NullSoundBackend,
    SfxPlayOptions, SfxStartRequest, SfxStopReason, SfxTarget, SoundBackend, VoiceStartRequest,
    VoiceStopReason, clamp_volume,
};
use super::flags::FlagsFile;
use super::tables::WavTable;
use super::wav::read_wav_header;
use super::winmm::{SelectedSoundBackend, WinmmSoundBackend};

/// Number of cached game SFX slots in the original engine.
pub const SFX_SLOT_COUNT: usize = 64;
/// Maximum number of attached SFX entries.
pub const ATTACHED_SFX_CAPACITY: usize = 64;

/// Engine configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioEngineConfig {
    /// `SFX` gate from `flags.dat`.
    pub sfx_enabled: bool,
    /// `MUSIC` gate from `flags.dat`.
    pub music_enabled: bool,
    /// Initial master/music/sfx/voice volumes.
    pub volumes: AudioVolumes,
    /// Linear fade-out duration when switching music tracks.
    pub music_fade_ms: u64,
    /// Linear fade-out duration for `FadeSFX`.
    pub sfx_fade_ms: u64,
    /// Voice duration fallback when no WAV duration is known.
    pub voice_fallback_ms: u64,
    /// Deterministic RNG seed used for slot replacement.
    pub seed: u64,
    /// When set, named targets not registered with `mark_target_known` are
    /// rejected as silent no-ops.
    pub strict_targets: bool,
    /// Voice language directory name; when unset and assets are configured,
    /// `lang.dat` is used on demand.
    pub voice_language: Option<String>,
}

impl Default for AudioEngineConfig {
    fn default() -> Self {
        Self {
            sfx_enabled: true,
            music_enabled: true,
            volumes: AudioVolumes::default(),
            music_fade_ms: 500,
            sfx_fade_ms: 500,
            voice_fallback_ms: 1000,
            seed: 0,
            strict_targets: false,
            voice_language: None,
        }
    }
}

impl AudioEngineConfig {
    /// Build a configuration from the `flags.dat` gates.
    pub fn from_flags(flags: &FlagsFile) -> Self {
        Self {
            sfx_enabled: flags.sfx_enabled(),
            music_enabled: flags.music_enabled(),
            ..Self::default()
        }
    }
}

/// Reason a command or request became a silent no-op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoOpReason {
    /// Both `SFX` and `MUSIC` gates are zero (sound subsystem off).
    AudioDisabled,
    /// `SFX` gate is zero.
    SfxDisabled,
    /// `MUSIC` gate is zero.
    MusicDisabled,
    /// `SamplesOff` is active for new game SFX.
    SamplesOff,
    /// Asset name did not resolve to a file or is in the missing set.
    MissingAsset,
    /// Empty or `none` file name.
    SilentName,
    /// Strict target lookup failed.
    UnknownTarget,
    /// The 64-entry attached table is full.
    AttachTableFull,
    /// `UnimportantSay` arrived while a line is already speaking.
    AlreadySpeaking,
}

impl NoOpReason {
    /// Short stable label for reports and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AudioDisabled => "audio_disabled",
            Self::SfxDisabled => "sfx_disabled",
            Self::MusicDisabled => "music_disabled",
            Self::SamplesOff => "samples_off",
            Self::MissingAsset => "missing_asset",
            Self::SilentName => "silent_name",
            Self::UnknownTarget => "unknown_target",
            Self::AttachTableFull => "attach_table_full",
            Self::AlreadySpeaking => "already_speaking",
        }
    }
}

/// Outcome of an SFX start request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SfxStartOutcome {
    /// A new slot started.
    Started { slot: usize },
    /// An already-active slot with the same name was reused/restarted.
    Reused { slot: usize },
    /// The request was rejected as a silent no-op.
    Rejected(NoOpReason),
}

impl SfxStartOutcome {
    /// Return the slot index when the request started or reused a slot.
    pub fn slot(self) -> Option<usize> {
        match self {
            Self::Started { slot } | Self::Reused { slot } => Some(slot),
            Self::Rejected(_) => None,
        }
    }

    /// Convert to a command outcome.
    pub fn command_outcome(self) -> super::commands::CommandOutcome {
        match self {
            Self::Started { .. } | Self::Reused { .. } => super::commands::CommandOutcome::Done,
            Self::Rejected(reason) => super::commands::CommandOutcome::NoOp(reason),
        }
    }
}

/// Outcome of an attach registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachOutcome {
    Added { index: usize },
    Rejected(NoOpReason),
}

/// Tolerance in milliseconds before the cutscene timeline corrects its
/// frame clock against the mixed cutscene audio position.
pub const CUTSCENE_SYNC_TOLERANCE_MS: u64 = 80;

/// Compute how far to advance the cutscene timeline for a wall-clock tick,
/// using the mixed audio position as clock authority once drift exceeds
/// `tolerance_ms`.
///
/// Within tolerance the wall-clock tick is used unchanged. When audio is
/// behind, the timeline stalls (or advances only to the audio position). When
/// audio is ahead, the timeline advances by the wall tick plus the tolerance
/// so frames catch up gradually.
pub fn sync_cutscene_tick_dt(
    elapsed_ms: u64,
    wall_dt_ms: u64,
    audio_ms: u64,
    tolerance_ms: u64,
) -> u64 {
    if wall_dt_ms == 0 {
        return 0;
    }
    let wall_target = elapsed_ms.saturating_add(wall_dt_ms);
    let tolerance = i128::from(tolerance_ms);
    let diff = i128::from(audio_ms) - i128::from(wall_target);
    if diff.abs() <= tolerance {
        return wall_dt_ms;
    }
    if audio_ms > wall_target.saturating_add(tolerance_ms) {
        return wall_dt_ms.saturating_add(tolerance_ms).max(1);
    }
    audio_ms.saturating_sub(elapsed_ms)
}

/// Generic outcome for actions that only succeed or no-op.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionOutcome {
    Done,
    NoOp(NoOpReason),
}

/// Outcome of a voice hook command (`Say`, `QuickSay`, `UnimportantSay`,
/// `UUSay`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceCommandOutcome {
    /// Voice started or nothing needed waiting.
    Done,
    /// Caller should block until voice finishes.
    WaitForVoice,
    /// Silent no-op.
    NoOp(NoOpReason),
}

/// Snapshot of one active SFX slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SfxSlotSnapshot {
    pub slot: usize,
    pub name: String,
    pub target: SfxTarget,
    pub percent: u32,
    pub looped: bool,
    /// Effective linear volume after percent, wavs.dat scale, fade, and global
    /// volumes.
    pub volume: f32,
    pub elapsed_ms: u64,
    pub duration_ms: Option<u64>,
    pub fading: bool,
    pub fade_factor: f32,
    pub random_position: bool,
}

/// Snapshot of one attached SFX entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedSfxSnapshot {
    pub name: String,
    pub target: SfxTarget,
    pub percent: u32,
    pub looped: bool,
}

/// Snapshot of a pending music track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMusicSnapshot {
    pub name: String,
    pub looped: bool,
}

/// Snapshot of the active music stream.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicSnapshot {
    pub name: String,
    pub looped: bool,
    pub elapsed_ms: u64,
    pub duration_ms: Option<u64>,
    /// Effective linear volume including fade and global volumes.
    pub volume: f32,
    pub fade: f32,
    pub fading_out: bool,
    pub pending: Option<PendingMusicSnapshot>,
}

/// Snapshot of the active voice stream.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSnapshot {
    pub line_id: String,
    pub part: char,
    pub file_name: String,
    pub elapsed_ms: u64,
    pub duration_ms: u64,
    /// Effective linear volume including global volumes.
    pub volume: f32,
    /// `false` when the resolved voice WAV was missing.
    pub has_audio: bool,
}

/// Read-only audio state for tests, rendering, and session snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioSnapshot {
    pub clock_ms: u64,
    pub rng_state: u64,
    pub sfx_enabled: bool,
    pub music_enabled: bool,
    pub audio_initialized: bool,
    pub samples_off: bool,
    pub volumes: AudioVolumes,
    pub sfx_slots: Vec<SfxSlotSnapshot>,
    pub attached: Vec<AttachedSfxSnapshot>,
    pub music: Option<MusicSnapshot>,
    pub voice: Option<VoiceSnapshot>,
    pub speaking: bool,
    pub next_area_sfx_random: bool,
    pub cutscene: Option<CutsceneSnapshot>,
    pub event_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct SfxSlot {
    name: String,
    target: SfxTarget,
    percent: u32,
    looped: bool,
    base_volume: f32,
    fade_factor: f32,
    fading: bool,
    fade_from: f32,
    fade_elapsed_ms: u64,
    fade_duration_ms: u64,
    elapsed_ms: u64,
    duration_ms: Option<u64>,
    random_position: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AttachedSfx {
    name: String,
    target: SfxTarget,
    percent: u32,
    looped: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct MusicStream {
    name: String,
    looped: bool,
    duration_ms: Option<u64>,
    elapsed_ms: u64,
    fade: f32,
    fading_out: bool,
    fade_from: f32,
    fade_elapsed_ms: u64,
    fade_duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingMusic {
    name: String,
    looped: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct VoiceStream {
    line_id: String,
    part: char,
    file_name: String,
    elapsed_ms: u64,
    duration_ms: u64,
    has_audio: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Headless audio engine parameterized over its output backend.
pub struct AudioEngine<B: SoundBackend = NullSoundBackend> {
    config: AudioEngineConfig,
    backend: B,
    volumes: AudioVolumes,
    samples_off: bool,
    clock_ms: u64,
    rng: SplitMix64,
    sfx_slots: Vec<Option<SfxSlot>>,
    attached: Vec<AttachedSfx>,
    pending_music: Option<PendingMusic>,
    music: Option<MusicStream>,
    voice: Option<VoiceStream>,
    next_area_sfx_random: bool,
    missing_sfx: HashSet<String>,
    missing_music: HashSet<String>,
    asset_volumes: HashMap<String, f32>,
    sfx_durations: HashMap<String, u64>,
    music_durations: HashMap<String, u64>,
    voice_durations: HashMap<String, u64>,
    assets: Option<AudioAssets>,
    voice_language: Option<String>,
    known_targets: HashSet<String>,
    missing_tracker: MissingAssetTracker,
    events: Vec<AudioEvent>,
    cutscene: Option<CutscenePlayer>,
    cutscene_audio_request: Option<CutsceneAudioStartRequest>,
    cutscene_audio_active: bool,
    cutscene_audio_suspended: bool,
    cutscene_audio_error: Option<String>,
}

impl AudioEngine<NullSoundBackend> {
    /// Create a headless engine with a [`NullSoundBackend`].
    pub fn new(config: AudioEngineConfig) -> Self {
        Self::with_backend(config, NullSoundBackend::new())
    }

    /// Opt in to the real Windows `winmm` backend. Returns a clear error when
    /// no output device or format is available; callers can fall back with
    /// [`AudioEngine::with_real_or_null_backend`] or [`SelectedSoundBackend`].
    pub fn with_real_backend(
        config: AudioEngineConfig,
    ) -> super::error::AudioResult<AudioEngine<WinmmSoundBackend>> {
        let mut backend = WinmmSoundBackend::open()?;
        backend.set_volumes(&config.volumes.sanitized());
        Ok(AudioEngine::with_backend(config, backend))
    }

    /// Opt in to real audio with a clean [`NullSoundBackend`] fallback when
    /// the device cannot be opened. The engine type is always
    /// `AudioEngine<SelectedSoundBackend>`; inspect
    /// `engine.backend().is_real()` and `engine.backend().fallback_error()`.
    pub fn with_real_or_null_backend(
        config: AudioEngineConfig,
    ) -> AudioEngine<SelectedSoundBackend> {
        let mut backend = SelectedSoundBackend::open();
        backend.set_volumes(&config.volumes.sanitized());
        AudioEngine::with_backend(config, backend)
    }
}

impl<B: SoundBackend> AudioEngine<B> {
    /// Create an engine with a caller-provided backend.
    pub fn with_backend(config: AudioEngineConfig, mut backend: B) -> Self {
        let volumes = config.volumes.sanitized();
        let rng = SplitMix64::new(config.seed);
        let voice_language = config.voice_language.clone();
        if let Some(language) = &voice_language {
            backend.set_voice_language(language);
        }
        Self {
            config,
            backend,
            volumes,
            samples_off: false,
            clock_ms: 0,
            rng,
            sfx_slots: (0..SFX_SLOT_COUNT).map(|_| None).collect(),
            attached: Vec::new(),
            pending_music: None,
            music: None,
            voice: None,
            next_area_sfx_random: false,
            missing_sfx: HashSet::new(),
            missing_music: HashSet::new(),
            asset_volumes: HashMap::new(),
            sfx_durations: HashMap::new(),
            music_durations: HashMap::new(),
            voice_durations: HashMap::new(),
            assets: None,
            voice_language,
            known_targets: HashSet::new(),
            missing_tracker: MissingAssetTracker::default(),
            events: Vec::new(),
            cutscene: None,
            cutscene_audio_request: None,
            cutscene_audio_active: false,
            cutscene_audio_suspended: false,
            cutscene_audio_error: None,
        }
    }

    /// Access the backend.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Mutably access the backend.
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Return the engine configuration.
    pub fn config(&self) -> &AudioEngineConfig {
        &self.config
    }

    /// Current engine clock in milliseconds.
    pub fn clock_ms(&self) -> u64 {
        self.clock_ms
    }

    /// Return `true` when the SFX gate is enabled.
    pub fn sfx_enabled(&self) -> bool {
        self.config.sfx_enabled
    }

    /// Return `true` when the MUSIC gate is enabled.
    pub fn music_enabled(&self) -> bool {
        self.config.music_enabled
    }

    /// Return `true` when at least one audio gate is enabled.
    pub fn audio_initialized(&self) -> bool {
        self.config.sfx_enabled || self.config.music_enabled
    }

    /// Update the `SFX` and `MUSIC` gates.
    pub fn set_gates(&mut self, sfx_enabled: bool, music_enabled: bool) {
        self.config.sfx_enabled = sfx_enabled;
        self.config.music_enabled = music_enabled;
    }

    /// Return the current volume settings.
    pub fn volumes(&self) -> AudioVolumes {
        self.volumes
    }

    /// Set all four volume controls in one call.
    pub fn set_volumes(&mut self, volumes: AudioVolumes) {
        self.volumes = volumes.sanitized();
        self.backend.set_volumes(&self.volumes);
        self.push_event(AudioEventKind::VolumesChanged(self.volumes));
    }

    /// Set master volume; returns the clamped value.
    pub fn set_master_volume(&mut self, value: f32) -> f32 {
        let mut volumes = self.volumes;
        volumes.master = clamp_volume(value);
        self.set_volumes(volumes);
        self.volumes.master
    }

    /// Set music volume; returns the clamped value.
    pub fn set_music_volume(&mut self, value: f32) -> f32 {
        let mut volumes = self.volumes;
        volumes.music = clamp_volume(value);
        self.set_volumes(volumes);
        self.volumes.music
    }

    /// Set SFX volume; returns the clamped value.
    pub fn set_sfx_volume(&mut self, value: f32) -> f32 {
        let mut volumes = self.volumes;
        volumes.sfx = clamp_volume(value);
        self.set_volumes(volumes);
        self.volumes.sfx
    }

    /// Set voice volume; returns the clamped value.
    pub fn set_voice_volume(&mut self, value: f32) -> f32 {
        let mut volumes = self.volumes;
        volumes.voice = clamp_volume(value);
        self.set_volumes(volumes);
        self.volumes.voice
    }

    /// Configure the asset resolver used to check file presence and probe WAV
    /// durations.
    pub fn set_assets(&mut self, assets: AudioAssets) {
        self.backend.set_assets(&assets);
        self.assets = Some(assets);
    }

    /// Return the configured asset resolver.
    pub fn assets(&self) -> Option<&AudioAssets> {
        self.assets.as_ref()
    }

    /// Set the voice language directory name.
    pub fn set_voice_language(&mut self, language: impl Into<String>) {
        let language = language.into();
        self.backend.set_voice_language(&language);
        self.voice_language = Some(language);
    }

    /// Load `lang.dat` from the configured assets and select its language
    /// directory for voice lookups.
    pub fn load_voice_language(&mut self) -> super::error::AudioResult<Option<String>> {
        let Some(assets) = self.assets.as_ref() else {
            return Ok(self.voice_language.clone());
        };
        let selector = assets.load_language()?;
        self.backend.set_voice_language(&selector.language);
        self.voice_language = Some(selector.language.clone());
        Ok(Some(selector.language))
    }

    /// Copy volume scales from a parsed `wavs.dat` table.
    pub fn apply_wav_table(&mut self, table: &WavTable) {
        for entry in table.entries() {
            if let Some(file) = &entry.wav_file {
                self.asset_volumes
                    .insert(file.to_ascii_lowercase(), entry.volume);
            }
        }
    }

    /// Set a per-file volume scale (for example from `wavs.dat`).
    pub fn set_asset_volume(&mut self, file_name: &str, volume: f32) {
        if volume.is_finite() && volume >= 0.0 {
            self.asset_volumes
                .insert(file_name.trim().to_ascii_lowercase(), volume);
        }
    }

    /// Return the configured per-file volume scale.
    pub fn asset_volume(&self, file_name: &str) -> f32 {
        self.asset_volumes
            .get(&file_name.trim().to_ascii_lowercase())
            .copied()
            .unwrap_or(1.0)
    }

    /// Add a file name to the explicit missing SFX set.
    pub fn add_missing_sfx(&mut self, name: &str) {
        self.missing_sfx.insert(name.trim().to_ascii_lowercase());
    }

    /// Replace the explicit missing SFX set.
    pub fn set_missing_sfx<I, S>(&mut self, names: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.missing_sfx = names
            .into_iter()
            .map(|name| name.as_ref().trim().to_ascii_lowercase())
            .collect();
    }

    /// Add a file name to the explicit missing music set.
    pub fn add_missing_music(&mut self, name: &str) {
        self.missing_music.insert(name.trim().to_ascii_lowercase());
    }

    /// Replace the explicit missing music set.
    pub fn set_missing_music<I, S>(&mut self, names: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.missing_music = names
            .into_iter()
            .map(|name| name.as_ref().trim().to_ascii_lowercase())
            .collect();
    }

    /// Register an explicit SFX duration.
    pub fn set_sfx_duration(&mut self, name: &str, duration_ms: u64) {
        self.sfx_durations
            .insert(name.trim().to_ascii_lowercase(), duration_ms);
    }

    /// Register an explicit music duration.
    pub fn set_music_duration(&mut self, name: &str, duration_ms: u64) {
        self.music_durations
            .insert(name.trim().to_ascii_lowercase(), duration_ms);
    }

    /// Register an explicit voice file duration (`<lineid><letter>.wav`).
    pub fn set_voice_file_duration(&mut self, file_name: &str, duration_ms: u64) {
        self.voice_durations
            .insert(file_name.trim().to_ascii_lowercase(), duration_ms);
    }

    /// Mark a named target as known for strict target lookups.
    pub fn mark_target_known(&mut self, target: &SfxTarget) {
        self.known_targets.insert(target.normalized_key());
    }

    /// Replace the known-target set.
    pub fn set_known_targets<I>(&mut self, targets: I)
    where
        I: IntoIterator<Item = SfxTarget>,
    {
        self.known_targets = targets
            .into_iter()
            .map(|target| target.normalized_key())
            .collect();
    }

    /// Missing-asset names recorded during playback.
    pub fn missing_tracker(&self) -> &MissingAssetTracker {
        &self.missing_tracker
    }

    /// Return all engine events recorded so far.
    pub fn events(&self) -> &[AudioEvent] {
        &self.events
    }

    /// Drain and return engine events.
    pub fn take_events(&mut self) -> Vec<AudioEvent> {
        std::mem::take(&mut self.events)
    }

    /// Alias for [`AudioEngine::take_events`].
    pub fn drain_events(&mut self) -> Vec<AudioEvent> {
        self.take_events()
    }

    /// Return `true` when `SamplesOff` is active.
    pub fn samples_off(&self) -> bool {
        self.samples_off
    }

    /// Enable or disable `SamplesOff`.
    pub fn set_samples_off(&mut self, off: bool) -> ActionOutcome {
        self.samples_off = off;
        self.push_event(AudioEventKind::SamplesChanged { off });
        ActionOutcome::Done
    }

    /// Return `true` when `NextAreaSFXRandom` is armed.
    pub fn next_area_sfx_random(&self) -> bool {
        self.next_area_sfx_random
    }

    /// Arm `NextAreaSFXRandom`.
    pub fn arm_next_area_sfx_random(&mut self) -> ActionOutcome {
        self.next_area_sfx_random = true;
        self.push_event(AudioEventKind::NextAreaSfxRandomSet);
        ActionOutcome::Done
    }

    /// Return `true` when an active slot has this name, case-insensitively.
    pub fn is_sfx_playing(&self, name: &str) -> bool {
        let trimmed = name.trim();
        self.sfx_slots
            .iter()
            .flatten()
            .any(|slot| slot.name.eq_ignore_ascii_case(trimmed))
    }

    /// Start or update a cached game SFX.
    pub fn play_sfx(&mut self, name: &str, options: SfxPlayOptions) -> SfxStartOutcome {
        let name = name.trim();
        if !self.audio_initialized() {
            return SfxStartOutcome::Rejected(NoOpReason::AudioDisabled);
        }
        if !self.config.sfx_enabled {
            return SfxStartOutcome::Rejected(NoOpReason::SfxDisabled);
        }
        if self.samples_off {
            return SfxStartOutcome::Rejected(NoOpReason::SamplesOff);
        }
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return SfxStartOutcome::Rejected(NoOpReason::SilentName);
        }
        if self.is_sfx_missing(name) {
            self.missing_tracker.record_sfx(name);
            return SfxStartOutcome::Rejected(NoOpReason::MissingAsset);
        }
        if self.config.strict_targets
            && !matches!(options.target, SfxTarget::Listener | SfxTarget::CurrentCell)
            && !self
                .known_targets
                .contains(&options.target.normalized_key())
        {
            return SfxStartOutcome::Rejected(NoOpReason::UnknownTarget);
        }

        let random_position =
            if matches!(options.target, SfxTarget::Area(_)) && self.next_area_sfx_random {
                self.next_area_sfx_random = false;
                true
            } else {
                false
            };

        let duration_ms = self.resolve_sfx_duration(name);
        let base_volume = options.percent as f32 * 0.01 * self.asset_volume(name);

        let reused_slot = self.sfx_slots.iter().position(|slot| {
            slot.as_ref()
                .is_some_and(|slot| slot.name.eq_ignore_ascii_case(name))
        });

        let (slot_index, reused) = if let Some(index) = reused_slot {
            (index, true)
        } else if let Some(index) = self.sfx_slots.iter().position(Option::is_none) {
            (index, false)
        } else {
            let index = (self.rng.next_u64() as usize) & (SFX_SLOT_COUNT - 1);
            self.stop_sfx_slot(index, SfxStopReason::SlotReplaced);
            (index, false)
        };

        let slot = SfxSlot {
            name: name.to_owned(),
            target: options.target.clone(),
            percent: options.percent,
            looped: options.looped,
            base_volume,
            fade_factor: 1.0,
            fading: false,
            fade_from: 1.0,
            fade_elapsed_ms: 0,
            fade_duration_ms: 0,
            elapsed_ms: 0,
            duration_ms,
            random_position,
        };
        self.sfx_slots[slot_index] = Some(slot);

        let effective_volume = clamp_volume(base_volume * self.volumes.sfx * self.volumes.master);
        let request = SfxStartRequest {
            slot: slot_index,
            name: name.to_owned(),
            target: options.target.clone(),
            percent: options.percent,
            looped: options.looped,
            volume: effective_volume,
            duration_ms,
            random_position,
            reused,
        };
        self.backend.sfx_start(&request);
        self.push_event(AudioEventKind::SfxStarted {
            slot: slot_index,
            name: name.to_owned(),
            target: options.target,
            percent: options.percent,
            looped: options.looped,
            volume: effective_volume,
            duration_ms,
            reused,
            random_position,
        });

        if reused {
            SfxStartOutcome::Reused { slot: slot_index }
        } else {
            SfxStartOutcome::Started { slot: slot_index }
        }
    }

    /// Stop all active slots matching `name` and detach matching attached
    /// entries. Returns the number of active slots stopped.
    pub fn stop_sfx(&mut self, name: &str) -> usize {
        let trimmed = name.trim();
        let mut to_stop = Vec::new();
        for (index, slot) in self.sfx_slots.iter().enumerate() {
            if slot
                .as_ref()
                .is_some_and(|slot| slot.name.eq_ignore_ascii_case(trimmed))
            {
                to_stop.push(index);
            }
        }
        for index in &to_stop {
            self.stop_sfx_slot(*index, SfxStopReason::StopCommand);
        }
        self.detach_matching(trimmed);
        to_stop.len()
    }

    /// Begin a linear fade-out for active slots matching `name` and detach
    /// matching attached entries. Returns the number of active slots marked.
    pub fn fade_sfx(&mut self, name: &str) -> usize {
        let trimmed = name.trim();
        let duration = self.config.sfx_fade_ms;
        let mut matched = Vec::new();
        for (index, slot) in self.sfx_slots.iter_mut().enumerate() {
            if let Some(slot) = slot {
                if slot.name.eq_ignore_ascii_case(trimmed) {
                    matched.push(index);
                    if !slot.fading {
                        slot.fading = true;
                        slot.fade_from = slot.fade_factor;
                        slot.fade_elapsed_ms = 0;
                        slot.fade_duration_ms = duration;
                    }
                }
            }
        }
        for index in &matched {
            let slot_name = self.sfx_slots[*index]
                .as_ref()
                .map(|slot| slot.name.clone())
                .unwrap_or_default();
            self.backend.sfx_fade(*index, &slot_name, duration);
            self.push_event(AudioEventKind::SfxFadeStarted {
                slot: *index,
                name: slot_name,
                duration_ms: duration,
            });
            if duration == 0 {
                self.stop_sfx_slot(*index, SfxStopReason::FadeComplete);
            }
        }
        self.detach_matching(trimmed);
        matched.len()
    }

    /// Register an attached SFX entry.
    pub fn attach_sfx(
        &mut self,
        name: &str,
        target: SfxTarget,
        percent: u32,
        looped: bool,
    ) -> AttachOutcome {
        let name = name.trim();
        if !self.audio_initialized() {
            return AttachOutcome::Rejected(NoOpReason::AudioDisabled);
        }
        if !self.config.sfx_enabled {
            return AttachOutcome::Rejected(NoOpReason::SfxDisabled);
        }
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return AttachOutcome::Rejected(NoOpReason::SilentName);
        }
        if self.is_sfx_missing(name) {
            self.missing_tracker.record_sfx(name);
            return AttachOutcome::Rejected(NoOpReason::MissingAsset);
        }
        if self.config.strict_targets
            && !matches!(target, SfxTarget::Listener | SfxTarget::CurrentCell)
            && !self.known_targets.contains(&target.normalized_key())
        {
            return AttachOutcome::Rejected(NoOpReason::UnknownTarget);
        }
        if self.attached.len() >= ATTACHED_SFX_CAPACITY {
            return AttachOutcome::Rejected(NoOpReason::AttachTableFull);
        }
        let index = self.attached.len();
        self.attached.push(AttachedSfx {
            name: name.to_owned(),
            target: target.clone(),
            percent,
            looped,
        });
        self.push_event(AudioEventKind::AttachedAdded {
            name: name.to_owned(),
            target,
            percent,
            looped,
        });
        AttachOutcome::Added { index }
    }

    /// Trigger attached entries matching `target`, playing each through the
    /// normal SFX path.
    pub fn trigger_attached(&mut self, target: &SfxTarget) -> Vec<SfxStartOutcome> {
        let matching: Vec<AttachedSfx> = self
            .attached
            .iter()
            .filter(|entry| entry.target.matches(target))
            .cloned()
            .collect();
        let mut outcomes = Vec::with_capacity(matching.len());
        for entry in matching {
            let outcome = self.play_sfx(
                &entry.name,
                SfxPlayOptions {
                    target: entry.target.clone(),
                    percent: entry.percent,
                    looped: entry.looped,
                },
            );
            self.push_event(AudioEventKind::AttachedTriggered {
                name: entry.name,
                target: entry.target,
                slot: outcome.slot(),
            });
            outcomes.push(outcome);
        }
        outcomes
    }

    /// Trigger one attached entry by name and target without replaying other
    /// entries that share the target. Returns `None` when no entry matches.
    pub fn trigger_attached_entry(
        &mut self,
        name: &str,
        target: &SfxTarget,
    ) -> Option<SfxStartOutcome> {
        let entry = self
            .attached
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name) && entry.target.matches(target))
            .cloned()?;
        let outcome = self.play_sfx(
            &entry.name,
            SfxPlayOptions {
                target: entry.target.clone(),
                percent: entry.percent,
                looped: entry.looped,
            },
        );
        self.push_event(AudioEventKind::AttachedTriggered {
            name: entry.name,
            target: entry.target,
            slot: outcome.slot(),
        });
        Some(outcome)
    }

    /// Remove attached entries matching `name` without stopping active slots.
    pub fn remove_attached(&mut self, name: &str) {
        self.detach_matching(name.trim());
    }

    /// Convenience wrapper to trigger attached area entries.
    pub fn activate_area(&mut self, area: &str) -> Vec<SfxStartOutcome> {
        let target = SfxTarget::Area(area.to_owned());
        self.trigger_attached(&target)
    }

    /// Convenience wrapper to trigger plain (`CurrentCell`) attached entries.
    pub fn activate_current_cell(&mut self) -> Vec<SfxStartOutcome> {
        self.trigger_attached(&SfxTarget::CurrentCell)
    }

    /// Return the number of attached entries.
    pub fn attached_len(&self) -> usize {
        self.attached.len()
    }

    /// Return `true` when a music name is a stop sentinel (`STOP!`, `0`,
    /// `None`).
    pub fn is_music_stop_sentinel(name: &str) -> bool {
        let trimmed = name.trim();
        trimmed == "0"
            || trimmed.eq_ignore_ascii_case("stop!")
            || trimmed.eq_ignore_ascii_case("none")
    }

    /// Start or queue a non-looping music track (`PlayMusic`).
    pub fn play_music(&mut self, name: &str) -> ActionOutcome {
        self.play_music_with_loop(name, false)
    }

    /// Start or queue a looping music track (`PlayLoopedMusic`).
    pub fn play_looped_music(&mut self, name: &str) -> ActionOutcome {
        self.play_music_with_loop(name, true)
    }

    /// Start or queue a music track with an explicit loop flag.
    pub fn play_music_with_loop(&mut self, name: &str, looped: bool) -> ActionOutcome {
        let name = name.trim();
        if !self.audio_initialized() {
            return ActionOutcome::NoOp(NoOpReason::AudioDisabled);
        }
        if !self.config.music_enabled {
            return ActionOutcome::NoOp(NoOpReason::MusicDisabled);
        }
        if Self::is_music_stop_sentinel(name) {
            self.pending_music = None;
            if self.music.is_some() {
                self.stop_music_internal(MusicStopReason::StopCommand);
            }
            return ActionOutcome::Done;
        }
        if name.is_empty() {
            return ActionOutcome::NoOp(NoOpReason::SilentName);
        }
        if self.is_music_missing(name) {
            self.missing_tracker.record_music(name);
            self.pending_music = None;
            if self.music.is_some() {
                self.stop_music_internal(MusicStopReason::MissingAsset);
            }
            return ActionOutcome::NoOp(NoOpReason::MissingAsset);
        }

        self.push_event(AudioEventKind::MusicQueued {
            name: name.to_owned(),
            looped,
        });

        if self.music.is_some() {
            self.pending_music = Some(PendingMusic {
                name: name.to_owned(),
                looped,
            });
            if self.config.music_fade_ms == 0 {
                self.stop_music_internal(MusicStopReason::Transition);
                self.finish_pending_music();
            } else {
                let fade_ms = self.config.music_fade_ms;
                let (current_name, fade_from) = {
                    let stream = self.music.as_mut().expect("music stream present");
                    if !stream.fading_out {
                        stream.fading_out = true;
                        stream.fade_from = stream.fade;
                        stream.fade_elapsed_ms = 0;
                        stream.fade_duration_ms = fade_ms;
                    }
                    (stream.name.clone(), stream.fade_from)
                };
                self.backend
                    .music_fade(&current_name, fade_from, 0.0, fade_ms);
                self.push_event(AudioEventKind::MusicFadeStarted {
                    name: current_name,
                    from_volume: fade_from,
                    to_volume: 0.0,
                    duration_ms: fade_ms,
                });
            }
        } else {
            self.start_music_now(name, looped);
        }
        ActionOutcome::Done
    }

    /// Stop the active music stream immediately and clear any pending track.
    pub fn stop_music(&mut self) {
        self.pending_music = None;
        if self.music.is_some() {
            self.stop_music_internal(MusicStopReason::StopCommand);
        }
    }

    /// Apply a music fade state forwarded from the session engine.
    ///
    /// When the runtime engine already started an identical fade from its
    /// own queued transition, this is a no-op. Otherwise the current matching
    /// stream is updated and the backend is notified.
    pub fn forward_music_fade(
        &mut self,
        name: &str,
        from_volume: f32,
        to_volume: f32,
        duration_ms: u64,
    ) {
        let Some(stream) = self.music.as_mut() else {
            return;
        };
        if !stream.name.eq_ignore_ascii_case(name) {
            return;
        }
        let from = clamp_volume(from_volume);
        let to = clamp_volume(to_volume);
        let same = (stream.fade_from - from).abs() < 1.0e-5
            && stream.fade_elapsed_ms == 0
            && stream.fade_duration_ms == duration_ms
            && stream.fading_out == (to <= 0.0);
        if same {
            return;
        }
        stream.fading_out = to <= 0.0;
        stream.fade_from = from;
        stream.fade_elapsed_ms = 0;
        stream.fade_duration_ms = duration_ms;
        stream.fade = from;
        if duration_ms == 0 {
            stream.fade = to;
            if to <= 0.0 {
                stream.fading_out = true;
            }
        }
        self.backend
            .music_fade(&stream.name, from, to, duration_ms);
        let stream_name = stream.name.clone();
        self.push_event(AudioEventKind::MusicFadeStarted {
            name: stream_name,
            from_volume: from,
            to_volume: to,
            duration_ms,
        });
    }

    /// Force the runtime music stream to match a `MusicStarted` event from
    /// the session engine (finishing any pending transition immediately).
    pub fn sync_music_started(&mut self, name: &str, looped: bool) {
        if self.music.as_ref().is_some_and(|stream| {
            stream.name.eq_ignore_ascii_case(name) && self.pending_music.is_none()
        }) {
            if let Some(stream) = self.music.as_mut() {
                stream.looped = looped;
            }
            return;
        }
        if self.music.is_some() {
            self.stop_music_internal(MusicStopReason::Transition);
        }
        let pending_matches = self
            .pending_music
            .as_ref()
            .is_some_and(|pending| pending.name.eq_ignore_ascii_case(name));
        if pending_matches {
            let pending = self.pending_music.take();
            if let Some(pending) = pending {
                self.start_music_now(&pending.name, looped);
                return;
            }
        }
        self.pending_music = None;
        self.start_music_now(name, looped);
    }

    /// Start (or replace) a voice line part using the `Say` hook.
    pub fn say(&mut self, line_id: &str, duration_ms: Option<u64>) -> VoiceCommandOutcome {
        self.start_voice_internal(line_id, 'a', duration_ms, true)
    }

    /// Start a voice line part without waiting (`QuickSay`).
    pub fn quick_say(&mut self, line_id: &str, duration_ms: Option<u64>) -> VoiceCommandOutcome {
        let outcome = self.start_voice_internal(line_id, 'a', duration_ms, false);
        match outcome {
            VoiceCommandOutcome::WaitForVoice => VoiceCommandOutcome::Done,
            other => other,
        }
    }

    /// Start a line only when nothing is speaking (`UnimportantSay`).
    pub fn unimportant_say(
        &mut self,
        line_id: &str,
        duration_ms: Option<u64>,
    ) -> VoiceCommandOutcome {
        if !self.audio_initialized() {
            return VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled);
        }
        if self.is_speaking() {
            return VoiceCommandOutcome::NoOp(NoOpReason::AlreadySpeaking);
        }
        self.start_voice_internal(line_id, 'a', duration_ms, false)
    }

    /// Wait for the active line, if any (`UUSay`).
    pub fn uu_say(&mut self) -> VoiceCommandOutcome {
        if !self.audio_initialized() {
            return VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled);
        }
        if self.is_speaking() {
            VoiceCommandOutcome::WaitForVoice
        } else {
            VoiceCommandOutcome::Done
        }
    }

    /// Start an explicit line part (`a`, `b`, `c`, ...) with the voice hook.
    pub fn start_voice_part(
        &mut self,
        line_id: &str,
        part: char,
        duration_ms: Option<u64>,
    ) -> VoiceCommandOutcome {
        self.start_voice_internal(line_id, part, duration_ms, false)
    }

    /// Stop the active voice stream.
    pub fn stop_voice(&mut self, reason: VoiceStopReason) {
        let Some(voice) = self.voice.take() else {
            return;
        };
        self.backend.voice_stop(&voice.line_id, reason);
        self.push_event(AudioEventKind::VoiceStopped {
            line_id: voice.line_id,
            reason,
        });
    }

    /// Return `true` when a voice line is active.
    pub fn is_speaking(&self) -> bool {
        self.voice.is_some()
    }

    /// Return the active voice line/part, if any.
    pub fn active_voice(&self) -> Option<(&str, char)> {
        self.voice
            .as_ref()
            .map(|voice| (voice.line_id.as_str(), voice.part))
    }

    /// Advance all timelines by `dt_ms` and record events.
    pub fn advance(&mut self, dt_ms: u64) {
        self.clock_ms = self.clock_ms.saturating_add(dt_ms);

        // SFX slots: timers, fades, one-shot completion.
        let mut stops: Vec<(usize, SfxStopReason)> = Vec::new();
        for (index, slot) in self.sfx_slots.iter_mut().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            slot.elapsed_ms = slot.elapsed_ms.saturating_add(dt_ms);
            if slot.fading {
                slot.fade_elapsed_ms = slot.fade_elapsed_ms.saturating_add(dt_ms);
                if slot.fade_duration_ms == 0 || slot.fade_elapsed_ms >= slot.fade_duration_ms {
                    slot.fade_factor = 0.0;
                    stops.push((index, SfxStopReason::FadeComplete));
                } else {
                    let progress = slot.fade_elapsed_ms as f32 / slot.fade_duration_ms as f32;
                    slot.fade_factor = (slot.fade_from * (1.0 - progress)).clamp(0.0, 1.0);
                }
            } else if !slot.looped {
                if let Some(duration) = slot.duration_ms {
                    if slot.elapsed_ms >= duration {
                        stops.push((index, SfxStopReason::Finished));
                    }
                }
            }
        }
        for (index, reason) in stops {
            self.stop_sfx_slot(index, reason);
        }

        // Music stream: fade-out transition, playback duration, loop wrap.
        let mut music_stop: Option<MusicStopReason> = None;
        if let Some(stream) = self.music.as_mut() {
            stream.elapsed_ms = stream.elapsed_ms.saturating_add(dt_ms);
            if stream.fading_out {
                stream.fade_elapsed_ms = stream.fade_elapsed_ms.saturating_add(dt_ms);
                if stream.fade_duration_ms == 0 || stream.fade_elapsed_ms >= stream.fade_duration_ms
                {
                    stream.fade = 0.0;
                    music_stop = Some(MusicStopReason::Transition);
                } else {
                    let progress = stream.fade_elapsed_ms as f32 / stream.fade_duration_ms as f32;
                    stream.fade = (stream.fade_from * (1.0 - progress)).clamp(0.0, 1.0);
                }
            } else if let Some(duration) = stream.duration_ms {
                if stream.looped {
                    if duration > 0 {
                        stream.elapsed_ms %= duration;
                    }
                } else if stream.elapsed_ms >= duration {
                    music_stop = Some(MusicStopReason::Finished);
                }
            }
        }
        if let Some(reason) = music_stop {
            self.stop_music_internal(reason);
            if self.pending_music.is_some() {
                self.finish_pending_music();
            }
        } else if self.music.is_none() && self.pending_music.is_some() {
            self.finish_pending_music();
        }

        // Voice stream: single active line.
        let voice_finished = self
            .voice
            .as_ref()
            .is_some_and(|voice| voice.elapsed_ms.saturating_add(dt_ms) >= voice.duration_ms);
        if voice_finished {
            self.stop_voice(VoiceStopReason::Finished);
        } else if let Some(voice) = self.voice.as_mut() {
            voice.elapsed_ms = voice.elapsed_ms.saturating_add(dt_ms);
        }

        // Cutscene timeline. Use mixed cutscene audio as the clock authority
        // when it drifts beyond the tolerance; otherwise follow wall dt.
        let cutscene_dt = if self.cutscene.as_ref().is_some_and(|player| !player.is_done()) {
            match self.backend.cutscene_audio_position_ms() {
                Some(audio_ms) => {
                    let elapsed = self
                        .cutscene
                        .as_ref()
                        .map(|player| player.snapshot().elapsed_ms)
                        .unwrap_or(0);
                    sync_cutscene_tick_dt(
                        elapsed,
                        dt_ms,
                        audio_ms,
                        CUTSCENE_SYNC_TOLERANCE_MS,
                    )
                }
                None => dt_ms,
            }
        } else {
            dt_ms
        };
        let cutscene_events = self
            .cutscene
            .as_mut()
            .map(|player| player.tick(cutscene_dt))
            .unwrap_or_default();
        let mut cutscene_stop_reason = None;
        for event in cutscene_events {
            match &event {
                CutsceneEvent::Finished { reason } => {
                    cutscene_stop_reason = Some(match reason {
                        CutsceneEndReason::Skipped => CutsceneAudioStopReason::Skipped,
                        CutsceneEndReason::Eof => CutsceneAudioStopReason::Finished,
                        CutsceneEndReason::Error => CutsceneAudioStopReason::Error,
                    });
                }
                CutsceneEvent::Error { .. } => {
                    cutscene_stop_reason.get_or_insert(CutsceneAudioStopReason::Error);
                }
                _ => {}
            }
            self.push_event(AudioEventKind::Cutscene(event));
        }
        if let Some(reason) = cutscene_stop_reason {
            self.stop_cutscene_audio(reason);
        }
    }

    /// Start a cutscene player with the given frame source.
    pub fn start_cutscene(&mut self, source: Box<dyn CutsceneFrameSource>) {
        self.stop_cutscene_audio(CutsceneAudioStopReason::Replaced);
        self.cutscene_audio_suspended = false;
        self.cutscene_audio_request = None;
        self.cutscene = Some(CutscenePlayer::new(source));
    }

    /// Start a cutscene player from a concrete frame source.
    pub fn start_cutscene_source<S: CutsceneFrameSource + 'static>(&mut self, source: S) {
        self.start_cutscene(Box::new(source));
    }

    /// Start a cutscene with deterministic stub audio (tests/embedding).
    pub fn start_cutscene_with_audio_source<S, A>(&mut self, video: S, audio: A)
    where
        S: CutsceneFrameSource + 'static,
        A: CutsceneAudioSource + 'static,
    {
        self.stop_cutscene_audio(CutsceneAudioStopReason::Replaced);
        self.cutscene_audio_suspended = false;
        self.cutscene_audio_error = None;
        let sample_rate = audio.sample_rate();
        let channels = audio.channels();
        let request = CutsceneAudioStartRequest {
            path: None,
            sample_rate,
            channels,
            start_offset_ms: 0,
        };
        self.cutscene = Some(CutscenePlayer::new(Box::new(video)));
        self.cutscene_audio_request = Some(request.clone());
        self.backend
            .cutscene_audio_start(&request, Some(Box::new(audio)));
        self.cutscene_audio_active = true;
    }

    /// Attach a deterministic audio source to an already open cutscene.
    pub fn attach_cutscene_audio_source<A: CutsceneAudioSource + 'static>(
        &mut self,
        audio: A,
    ) -> bool {
        if self.cutscene.is_none() {
            return false;
        }
        self.stop_cutscene_audio(CutsceneAudioStopReason::Replaced);
        self.cutscene_audio_suspended = false;
        self.cutscene_audio_error = None;
        let request = CutsceneAudioStartRequest {
            path: None,
            sample_rate: audio.sample_rate(),
            channels: audio.channels(),
            start_offset_ms: 0,
        };
        self.cutscene_audio_request = Some(request.clone());
        self.backend
            .cutscene_audio_start(&request, Some(Box::new(audio)));
        self.cutscene_audio_active = true;
        true
    }

    /// Open an `intro.bik` cutscene through the FFmpeg adapters.
    ///
    /// The video source starts lazily on the first tick. Audio decode starts
    /// only on backends that can mix a live stream; silent/Null backends only
    /// record the deterministic start/stop lifecycle.
    pub fn open_cutscene(&mut self, path: &Path) -> super::error::AudioResult<()> {
        let player = CutscenePlayer::open_intro(path)?;
        self.begin_cutscene_player(Some(path.to_path_buf()), player);
        Ok(())
    }

    fn begin_cutscene_player(
        &mut self,
        path: Option<std::path::PathBuf>,
        player: CutscenePlayer,
    ) {
        self.stop_cutscene_audio(CutsceneAudioStopReason::Replaced);
        self.cutscene_audio_suspended = false;
        self.cutscene_audio_error = None;
        let request = path.as_ref().and_then(|path| {
            let track = player.metadata().audio_tracks.first()?;
            Some(CutsceneAudioStartRequest {
                path: Some(path.clone()),
                sample_rate: u32::from(track.sample_rate),
                channels: track.channels().into(),
                start_offset_ms: 0,
            })
        });
        self.cutscene_audio_request = request.clone();
        self.cutscene = Some(player);
        if let Some(request) = request {
            self.launch_cutscene_audio(request, None);
        }
    }

    fn launch_cutscene_audio(
        &mut self,
        request: CutsceneAudioStartRequest,
        source_override: Option<Box<dyn CutsceneAudioSource>>,
    ) {
        if let Some(source) = source_override {
            self.cutscene_audio_request = Some(request.clone());
            self.backend
                .cutscene_audio_start(&request, Some(source));
            self.cutscene_audio_active = true;
            self.cutscene_audio_error = None;
            return;
        }
        if !self.backend.supports_cutscene_audio() {
            self.cutscene_audio_request = Some(request.clone());
            self.backend.cutscene_audio_start(&request, None);
            self.cutscene_audio_active = true;
            self.cutscene_audio_error = None;
            return;
        }
        let Some(path) = request.path.clone() else {
            self.cutscene_audio_active = false;
            return;
        };
        match FfmpegAudioSource::open(&path) {
            Ok(source) => {
                let request = CutsceneAudioStartRequest {
                    path: Some(path),
                    sample_rate: source.sample_rate(),
                    channels: source.channels(),
                    start_offset_ms: request.start_offset_ms,
                };
                self.cutscene_audio_request = Some(request.clone());
                self.backend
                    .cutscene_audio_start(&request, Some(Box::new(source)));
                self.cutscene_audio_active = true;
                self.cutscene_audio_error = None;
            }
            Err(error) => {
                self.cutscene_audio_active = false;
                self.cutscene_audio_error = Some(error.to_string());
            }
        }
    }

    fn stop_cutscene_audio(&mut self, reason: CutsceneAudioStopReason) {
        if !self.cutscene_audio_active {
            return;
        }
        self.cutscene_audio_active = false;
        self.backend.cutscene_audio_stop(reason);
    }

    /// Suspend active cutscene audio (window focus loss), stopping the decoder
    /// child and silencing the mixer immediately.
    pub fn suspend_cutscene_audio(&mut self) {
        if self.cutscene_audio_active {
            self.cutscene_audio_suspended = true;
            self.stop_cutscene_audio(CutsceneAudioStopReason::FocusLost);
        }
    }

    /// Resume cutscene audio after focus returns, skipping to the current
    /// cutscene timeline position so audio stays in sync with video.
    pub fn resume_cutscene_audio(&mut self) {
        if !self.cutscene_audio_suspended {
            return;
        }
        self.cutscene_audio_suspended = false;
        if self.cutscene.as_ref().is_none_or(CutscenePlayer::is_done) {
            return;
        }
        let Some(mut request) = self.cutscene_audio_request.clone() else {
            return;
        };
        let elapsed = self
            .cutscene
            .as_ref()
            .map(|player| player.snapshot().elapsed_ms)
            .unwrap_or(0);
        request.start_offset_ms = elapsed;
        if !self.backend.supports_cutscene_audio() {
            self.backend.cutscene_audio_start(&request, None);
            self.cutscene_audio_active = true;
            self.cutscene_audio_error = None;
            return;
        }
        let Some(path) = request.path.clone() else {
            return;
        };
        match FfmpegAudioSource::open(&path) {
            Ok(source) => {
                self.cutscene_audio_request = Some(request.clone());
                self.backend
                    .cutscene_audio_start(&request, Some(Box::new(source)));
                self.cutscene_audio_active = true;
                self.cutscene_audio_error = None;
            }
            Err(error) => {
                self.cutscene_audio_active = false;
                self.cutscene_audio_error = Some(error.to_string());
            }
        }
    }

    /// Return `true` while cutscene audio is streaming on the backend.
    pub fn cutscene_audio_active(&self) -> bool {
        self.cutscene_audio_active
    }

    /// Last cutscene audio startup/suspend error, if any.
    pub fn cutscene_audio_error(&self) -> Option<&str> {
        self.cutscene_audio_error.as_deref()
    }

    /// Skip the active cutscene (any input event).
    pub fn skip_cutscene(&mut self) -> Vec<CutsceneEvent> {
        let events = self
            .cutscene
            .as_mut()
            .map(|player| player.skip())
            .unwrap_or_default();
        let mut stop = false;
        for event in events.clone() {
            if matches!(
                event,
                CutsceneEvent::Skipped
                    | CutsceneEvent::Finished {
                        reason: CutsceneEndReason::Skipped
                    }
            ) {
                stop = true;
            }
            self.push_event(AudioEventKind::Cutscene(event));
        }
        if stop {
            self.stop_cutscene_audio(CutsceneAudioStopReason::Skipped);
        }
        events
    }

    /// Return the active cutscene player, if any.
    pub fn cutscene(&self) -> Option<&CutscenePlayer> {
        self.cutscene.as_ref()
    }

    /// Mutable access to the active cutscene player.
    pub fn cutscene_mut(&mut self) -> Option<&mut CutscenePlayer> {
        self.cutscene.as_mut()
    }

    /// Return `true` when a cutscene is loaded and has not finished.
    pub fn is_cutscene_active(&self) -> bool {
        self.cutscene
            .as_ref()
            .is_some_and(|player| !player.is_done())
    }

    /// Remove the cutscene state and stop any cutscene audio decoder child.
    pub fn clear_cutscene(&mut self) {
        self.stop_cutscene_audio(CutsceneAudioStopReason::Shutdown);
        self.cutscene_audio_suspended = false;
        self.cutscene_audio_request = None;
        self.cutscene = None;
    }

    /// Return the current cutscene frame, if any.
    pub fn current_cutscene_frame(&self) -> Option<&VideoFrame> {
        self.cutscene
            .as_ref()
            .and_then(|player| player.current_frame())
    }

    /// Return the current cutscene frame's RGBA8 pixels for presentation, if a
    /// frame is loaded.
    pub fn current_cutscene_rgba(&self) -> Option<&[u8]> {
        self.current_cutscene_frame()
            .map(|frame| frame.rgba8.as_slice())
    }

    /// Return a read-only snapshot of all audio and cutscene state.
    pub fn snapshot(&self) -> AudioSnapshot {
        let sfx_slots = self
            .sfx_slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let slot = slot.as_ref()?;
                Some(SfxSlotSnapshot {
                    slot: index,
                    name: slot.name.clone(),
                    target: slot.target.clone(),
                    percent: slot.percent,
                    looped: slot.looped,
                    volume: clamp_volume(
                        slot.base_volume
                            * slot.fade_factor
                            * self.volumes.sfx
                            * self.volumes.master,
                    ),
                    elapsed_ms: slot.elapsed_ms,
                    duration_ms: slot.duration_ms,
                    fading: slot.fading,
                    fade_factor: slot.fade_factor,
                    random_position: slot.random_position,
                })
            })
            .collect();
        let attached = self
            .attached
            .iter()
            .map(|entry| AttachedSfxSnapshot {
                name: entry.name.clone(),
                target: entry.target.clone(),
                percent: entry.percent,
                looped: entry.looped,
            })
            .collect();
        let music = self.music.as_ref().map(|stream| MusicSnapshot {
            name: stream.name.clone(),
            looped: stream.looped,
            elapsed_ms: stream.elapsed_ms,
            duration_ms: stream.duration_ms,
            volume: clamp_volume(stream.fade * self.volumes.music * self.volumes.master),
            fade: stream.fade,
            fading_out: stream.fading_out,
            pending: self
                .pending_music
                .as_ref()
                .map(|pending| PendingMusicSnapshot {
                    name: pending.name.clone(),
                    looped: pending.looped,
                }),
        });
        let voice = self.voice.as_ref().map(|voice| VoiceSnapshot {
            line_id: voice.line_id.clone(),
            part: voice.part,
            file_name: voice.file_name.clone(),
            elapsed_ms: voice.elapsed_ms,
            duration_ms: voice.duration_ms,
            volume: clamp_volume(self.volumes.voice * self.volumes.master),
            has_audio: voice.has_audio,
        });
        AudioSnapshot {
            clock_ms: self.clock_ms,
            rng_state: self.rng.state,
            sfx_enabled: self.config.sfx_enabled,
            music_enabled: self.config.music_enabled,
            audio_initialized: self.audio_initialized(),
            samples_off: self.samples_off,
            volumes: self.volumes,
            sfx_slots,
            attached,
            music,
            voice,
            speaking: self.is_speaking(),
            next_area_sfx_random: self.next_area_sfx_random,
            cutscene: self.cutscene.as_ref().map(CutscenePlayer::snapshot),
            event_count: self.events.len(),
        }
    }

    fn push_event(&mut self, kind: AudioEventKind) {
        self.events.push(AudioEvent {
            at_ms: self.clock_ms,
            kind,
        });
    }

    fn is_sfx_missing(&self, name: &str) -> bool {
        let key = name.trim().to_ascii_lowercase();
        if self.missing_sfx.contains(&key) {
            return true;
        }
        if let Some(assets) = &self.assets {
            if assets.resolve_sfx_file(name).is_none() {
                return true;
            }
        }
        false
    }

    fn is_music_missing(&self, name: &str) -> bool {
        let key = name.trim().to_ascii_lowercase();
        if self.missing_music.contains(&key) {
            return true;
        }
        if let Some(assets) = &self.assets {
            if assets.resolve_music_file(name).is_none() {
                return true;
            }
        }
        false
    }

    fn resolve_sfx_duration(&mut self, name: &str) -> Option<u64> {
        let key = name.trim().to_ascii_lowercase();
        if let Some(duration) = self.sfx_durations.get(&key) {
            return Some(*duration);
        }
        let path = self
            .assets
            .as_ref()
            .and_then(|assets| assets.resolve_sfx_file(name))?;
        let duration = read_wav_header(&path).ok()?.duration_ms;
        self.sfx_durations.insert(key, duration);
        Some(duration)
    }

    fn resolve_music_duration(&mut self, name: &str) -> Option<u64> {
        let key = name.trim().to_ascii_lowercase();
        if let Some(duration) = self.music_durations.get(&key) {
            return Some(*duration);
        }
        let path = self
            .assets
            .as_ref()
            .and_then(|assets| assets.resolve_music_file(name))?;
        let duration = read_wav_header(&path).ok()?.duration_ms;
        self.music_durations.insert(key, duration);
        Some(duration)
    }

    /// Probe the resolved voice WAV duration for one line part.
    ///
    /// Returns `None` when assets or language are not configured or the file
    /// does not resolve. Successful probes are cached like the other duration
    /// helpers. Used by windowed dialogue routing to arm part timing from the
    /// actual recording length.
    pub fn voice_part_duration_ms(&mut self, line_id: &str, part: char) -> Option<u64> {
        let file_name = super::assets::voice_file_name(line_id, part);
        let key = file_name.trim().to_ascii_lowercase();
        if let Some(duration) = self.voice_durations.get(&key) {
            return Some(*duration);
        }
        let path = self.resolve_voice_path(line_id, part)?;
        let duration = read_wav_header(&path).ok()?.duration_ms;
        self.voice_durations.insert(key, duration);
        Some(duration)
    }

    fn resolve_voice_path(&self, line_id: &str, part: char) -> Option<std::path::PathBuf> {
        let assets = self.assets.as_ref()?;
        let language = self.voice_language.clone().or_else(|| {
            assets
                .load_language()
                .ok()
                .map(|selector| selector.language)
        })?;
        assets.resolve_voice_file(&language, line_id, part)
    }

    fn resolve_voice_duration(&mut self, file_name: &str, path: Option<&Path>) -> u64 {
        let key = file_name.trim().to_ascii_lowercase();
        if let Some(duration) = self.voice_durations.get(&key) {
            return *duration;
        }
        if let Some(path) = path {
            if let Ok(header) = read_wav_header(path) {
                self.voice_durations.insert(key, header.duration_ms);
                return header.duration_ms;
            }
        }
        self.config.voice_fallback_ms
    }

    fn stop_sfx_slot(&mut self, index: usize, reason: SfxStopReason) {
        let Some(slot) = self.sfx_slots.get_mut(index).and_then(Option::take) else {
            return;
        };
        self.backend.sfx_stop(index, &slot.name, reason);
        self.push_event(AudioEventKind::SfxStopped {
            slot: index,
            name: slot.name,
            reason,
        });
    }

    fn detach_matching(&mut self, name: &str) {
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.attached.len());
        for entry in self.attached.drain(..) {
            if entry.name.eq_ignore_ascii_case(name) {
                removed.push(entry.name);
            } else {
                kept.push(entry);
            }
        }
        self.attached = kept;
        for name in removed {
            self.push_event(AudioEventKind::AttachedRemoved { name });
        }
    }

    fn start_music_now(&mut self, name: &str, looped: bool) {
        let duration_ms = self.resolve_music_duration(name);
        let stream = MusicStream {
            name: name.to_owned(),
            looped,
            duration_ms,
            elapsed_ms: 0,
            fade: 1.0,
            fading_out: false,
            fade_from: 1.0,
            fade_elapsed_ms: 0,
            fade_duration_ms: 0,
        };
        let volume = clamp_volume(self.volumes.music * self.volumes.master);
        let request = MusicStartRequest {
            name: name.to_owned(),
            looped,
            duration_ms,
            volume,
        };
        self.backend.music_start(&request);
        self.push_event(AudioEventKind::MusicStarted {
            name: name.to_owned(),
            looped,
            duration_ms,
        });
        self.music = Some(stream);
    }

    fn stop_music_internal(&mut self, reason: MusicStopReason) {
        let Some(stream) = self.music.take() else {
            return;
        };
        self.backend.music_stop(&stream.name, reason);
        self.push_event(AudioEventKind::MusicStopped {
            name: stream.name,
            reason,
        });
    }

    fn finish_pending_music(&mut self) {
        let Some(pending) = self.pending_music.take() else {
            return;
        };
        self.start_music_now(&pending.name, pending.looped);
    }

    fn start_voice_internal(
        &mut self,
        line_id: &str,
        part: char,
        duration_ms: Option<u64>,
        wait: bool,
    ) -> VoiceCommandOutcome {
        if !self.audio_initialized() {
            return VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled);
        }
        let line_id = line_id.trim();
        if line_id.is_empty() {
            return VoiceCommandOutcome::NoOp(NoOpReason::SilentName);
        }
        if !part.is_ascii_alphabetic() {
            return VoiceCommandOutcome::NoOp(NoOpReason::SilentName);
        }
        let file_name = super::assets::voice_file_name(line_id, part);
        if self.voice.is_some() {
            self.stop_voice(VoiceStopReason::Replaced);
        }

        let (has_audio, path) = match self.assets.as_ref() {
            Some(_) => match self.resolve_voice_path(line_id, part) {
                Some(path) => (true, Some(path)),
                None => (false, None),
            },
            None => (true, None),
        };
        let duration = match duration_ms {
            Some(duration) => duration,
            None => self.resolve_voice_duration(&file_name, path.as_deref()),
        };
        if !has_audio {
            self.push_event(AudioEventKind::VoiceMissing {
                file_name: file_name.clone(),
            });
        }
        let volume = clamp_volume(self.volumes.voice * self.volumes.master);
        let stream = VoiceStream {
            line_id: line_id.to_owned(),
            part,
            file_name: file_name.clone(),
            elapsed_ms: 0,
            duration_ms: duration,
            has_audio,
        };
        self.voice = Some(stream);
        self.push_event(AudioEventKind::VoiceStarted {
            line_id: line_id.to_owned(),
            part,
            file_name: file_name.clone(),
            duration_ms: duration,
            has_audio,
        });
        if has_audio {
            let request = VoiceStartRequest {
                line_id: line_id.to_owned(),
                part,
                file_name,
                duration_ms: duration,
                volume,
            };
            self.backend.voice_start(&request);
        }
        if wait {
            VoiceCommandOutcome::WaitForVoice
        } else {
            VoiceCommandOutcome::Done
        }
    }
}
