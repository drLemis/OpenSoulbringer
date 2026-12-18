//! Shared audio types, backend trait, and event records.

use std::fmt;

use super::cutscene::{
    CutsceneAudioSource, CutsceneAudioStartRequest, CutsceneAudioStopReason, CutsceneEvent,
};

/// Linear gain settings. All values are clamped to `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioVolumes {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
    pub voice: f32,
}

impl Default for AudioVolumes {
    fn default() -> Self {
        Self {
            master: 1.0,
            music: 1.0,
            sfx: 1.0,
            voice: 1.0,
        }
    }
}

impl AudioVolumes {
    /// Clamp every volume to a finite value in `0.0..=1.0`.
    pub fn sanitized(self) -> Self {
        Self {
            master: clamp_volume(self.master),
            music: clamp_volume(self.music),
            sfx: clamp_volume(self.sfx),
            voice: clamp_volume(self.voice),
        }
    }
}

/// Clamp one linear gain value.
pub fn clamp_volume(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Target for an SFX request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SfxTarget {
    /// Listener/zero position (`PlaySFX`, `PlayLoopSFX`, plain `AttachSFX`).
    Listener,
    /// Named character/person target.
    Person(String),
    /// Named position-ID target.
    Posid(String),
    /// Named area target.
    Area(String),
    /// Named object target.
    Object(String),
    /// Current cell implicit target used by plain `AttachSFX`.
    CurrentCell,
}

impl SfxTarget {
    /// Return `true` when two targets refer to the same thing, comparing named
    /// targets case-insensitively.
    pub fn matches(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Listener, Self::Listener) => true,
            (Self::CurrentCell, Self::CurrentCell) => true,
            (Self::Person(a), Self::Person(b))
            | (Self::Posid(a), Self::Posid(b))
            | (Self::Area(a), Self::Area(b))
            | (Self::Object(a), Self::Object(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }

    /// Return a normalized key used for strict target lookups.
    pub fn normalized_key(&self) -> String {
        match self {
            Self::Listener => "listener".to_owned(),
            Self::Person(name) => format!("person:{}", name.to_ascii_lowercase()),
            Self::Posid(name) => format!("posid:{}", name.to_ascii_lowercase()),
            Self::Area(name) => format!("area:{}", name.to_ascii_lowercase()),
            Self::Object(name) => format!("object:{}", name.to_ascii_lowercase()),
            Self::CurrentCell => "cell".to_owned(),
        }
    }

    /// Return a short kind name.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Listener => "listener",
            Self::Person(_) => "person",
            Self::Posid(_) => "posid",
            Self::Area(_) => "area",
            Self::Object(_) => "object",
            Self::CurrentCell => "cell",
        }
    }
}

impl fmt::Display for SfxTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Listener => f.write_str("listener"),
            Self::Person(name) => write!(f, "person:{name}"),
            Self::Posid(name) => write!(f, "posid:{name}"),
            Self::Area(name) => write!(f, "area:{name}"),
            Self::Object(name) => write!(f, "object:{name}"),
            Self::CurrentCell => f.write_str("cell"),
        }
    }
}

/// Options for one SFX request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfxPlayOptions {
    /// Listener, person, posid, area, object, or cell target.
    pub target: SfxTarget,
    /// Volume percent in `0..=100`; default `100`.
    pub percent: u32,
    /// Loop flag (`PlayLoopSFX*` and `AttachLoopSFX*`).
    pub looped: bool,
}

impl Default for SfxPlayOptions {
    fn default() -> Self {
        Self {
            target: SfxTarget::Listener,
            percent: 100,
            looped: false,
        }
    }
}

impl SfxPlayOptions {
    /// Listener one-shot at 100 percent.
    pub fn listener() -> Self {
        Self::default()
    }

    /// Set the target.
    pub fn with_target(mut self, target: SfxTarget) -> Self {
        self.target = target;
        self
    }

    /// Set the volume percent.
    pub fn with_percent(mut self, percent: u32) -> Self {
        self.percent = percent;
        self
    }

    /// Set the loop flag.
    pub fn with_looped(mut self, looped: bool) -> Self {
        self.looped = looped;
        self
    }
}

/// Reason an active SFX slot stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SfxStopReason {
    /// `StopSFX`.
    StopCommand,
    /// `FadeSFX` completed.
    FadeComplete,
    /// One-shot reached its WAV duration.
    Finished,
    /// All 64 slots were busy and this slot was replaced by a random slot.
    SlotReplaced,
    /// Engine reset or shutdown.
    Reset,
}

/// Reason a music stream stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicStopReason {
    /// `PlayMusic STOP!`, `0`, or `None`.
    StopCommand,
    /// Fade-out finished before starting the pending track.
    Transition,
    /// Non-looping track reached its duration.
    Finished,
    /// File did not resolve (or was in the missing-music set).
    MissingAsset,
    /// Music gate disabled or subsystem reset.
    Reset,
}

/// Reason a voice stream stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceStopReason {
    /// Another line started.
    Replaced,
    /// Line duration elapsed.
    Finished,
    /// Explicit stop (not a script command; used by session resets).
    StopCommand,
}

/// Backend request for starting an SFX slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SfxStartRequest {
    pub slot: usize,
    pub name: String,
    pub target: SfxTarget,
    pub percent: u32,
    pub looped: bool,
    /// Effective linear volume at the time of the request.
    pub volume: f32,
    pub duration_ms: Option<u64>,
    pub random_position: bool,
    pub reused: bool,
}

/// Backend request for starting a music stream.
#[derive(Debug, Clone, PartialEq)]
pub struct MusicStartRequest {
    pub name: String,
    pub looped: bool,
    pub duration_ms: Option<u64>,
    pub volume: f32,
}

/// Backend request for starting a voice stream.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceStartRequest {
    pub line_id: String,
    pub part: char,
    pub file_name: String,
    pub duration_ms: u64,
    pub volume: f32,
}

/// One call recorded by [`NullSoundBackend`].
#[derive(Debug, Clone, PartialEq)]
pub enum BackendEvent {
    SfxStart(SfxStartRequest),
    SfxStop {
        slot: usize,
        name: String,
        reason: SfxStopReason,
    },
    SfxFade {
        slot: usize,
        name: String,
        duration_ms: u64,
    },
    MusicStart(MusicStartRequest),
    MusicStop {
        name: String,
        reason: MusicStopReason,
    },
    MusicFade {
        name: String,
        from_volume: f32,
        to_volume: f32,
        duration_ms: u64,
    },
    VoiceStart(VoiceStartRequest),
    VoiceStop {
        line_id: String,
        reason: VoiceStopReason,
    },
    VolumesSet(AudioVolumes),
    CutsceneAudioStart(CutsceneAudioStartRequest),
    CutsceneAudioStop {
        reason: CutsceneAudioStopReason,
    },
}

/// Audio output backend contract. Implementations must not block or panic.
pub trait SoundBackend {
    /// Start or restart one cached SFX slot.
    fn sfx_start(&mut self, request: &SfxStartRequest);
    /// Stop one active SFX slot.
    fn sfx_stop(&mut self, slot: usize, name: &str, reason: SfxStopReason);
    /// Begin a linear fade-out of one SFX slot.
    fn sfx_fade(&mut self, slot: usize, name: &str, duration_ms: u64);
    /// Start a music stream.
    fn music_start(&mut self, request: &MusicStartRequest);
    /// Stop the active music stream.
    fn music_stop(&mut self, name: &str, reason: MusicStopReason);
    /// Begin a linear music fade.
    fn music_fade(&mut self, name: &str, from_volume: f32, to_volume: f32, duration_ms: u64);
    /// Start a voice stream.
    fn voice_start(&mut self, request: &VoiceStartRequest);
    /// Stop the active voice stream.
    fn voice_stop(&mut self, line_id: &str, reason: VoiceStopReason);
    /// Update global gain settings.
    fn set_volumes(&mut self, volumes: &AudioVolumes);
    /// Stop all voices and reset playback state. Default is a no-op.
    fn reset(&mut self) {}
    /// Provide the asset resolver used to locate WAV files for real output.
    /// Default is a no-op for recording/headless backends.
    fn set_assets(&mut self, assets: &super::assets::AudioAssets) {
        let _ = assets;
    }
    /// Select the voice language directory used to locate voice WAV files.
    /// Default is a no-op.
    fn set_voice_language(&mut self, language: &str) {
        let _ = language;
    }
    /// Return `true` when this backend can mix a live cutscene audio stream.
    /// Recording/Null backends log the start/stop lifecycle without decoding.
    fn supports_cutscene_audio(&self) -> bool {
        false
    }
    /// Start streaming cutscene audio. `source` is `None` for silent logging
    /// backends and `Some` for real output. Default is a no-op.
    fn cutscene_audio_start(
        &mut self,
        request: &CutsceneAudioStartRequest,
        source: Option<Box<dyn CutsceneAudioSource>>,
    ) {
        let _ = (request, source);
    }
    /// Stop cutscene audio immediately and release any decoder child.
    fn cutscene_audio_stop(&mut self, reason: CutsceneAudioStopReason) {
        let _ = reason;
    }
    /// Milliseconds of cutscene audio mixed since playback started, if active.
    fn cutscene_audio_position_ms(&self) -> Option<u64> {
        None
    }
}

/// Headless backend that records calls and produces no sound.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NullSoundBackend {
    events: Vec<BackendEvent>,
}

impl NullSoundBackend {
    /// Create an empty recording backend.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return all recorded backend calls.
    pub fn events(&self) -> &[BackendEvent] {
        &self.events
    }

    /// Drain and return all recorded backend calls.
    pub fn take_events(&mut self) -> Vec<BackendEvent> {
        std::mem::take(&mut self.events)
    }
}

impl SoundBackend for NullSoundBackend {
    fn sfx_start(&mut self, request: &SfxStartRequest) {
        self.events.push(BackendEvent::SfxStart(request.clone()));
    }

    fn sfx_stop(&mut self, slot: usize, name: &str, reason: SfxStopReason) {
        self.events.push(BackendEvent::SfxStop {
            slot,
            name: name.to_owned(),
            reason,
        });
    }

    fn sfx_fade(&mut self, slot: usize, name: &str, duration_ms: u64) {
        self.events.push(BackendEvent::SfxFade {
            slot,
            name: name.to_owned(),
            duration_ms,
        });
    }

    fn music_start(&mut self, request: &MusicStartRequest) {
        self.events.push(BackendEvent::MusicStart(request.clone()));
    }

    fn music_stop(&mut self, name: &str, reason: MusicStopReason) {
        self.events.push(BackendEvent::MusicStop {
            name: name.to_owned(),
            reason,
        });
    }

    fn music_fade(&mut self, name: &str, from_volume: f32, to_volume: f32, duration_ms: u64) {
        self.events.push(BackendEvent::MusicFade {
            name: name.to_owned(),
            from_volume,
            to_volume,
            duration_ms,
        });
    }

    fn voice_start(&mut self, request: &VoiceStartRequest) {
        self.events.push(BackendEvent::VoiceStart(request.clone()));
    }

    fn voice_stop(&mut self, line_id: &str, reason: VoiceStopReason) {
        self.events.push(BackendEvent::VoiceStop {
            line_id: line_id.to_owned(),
            reason,
        });
    }

    fn set_volumes(&mut self, volumes: &AudioVolumes) {
        self.events.push(BackendEvent::VolumesSet(*volumes));
    }

    fn cutscene_audio_start(
        &mut self,
        request: &CutsceneAudioStartRequest,
        _source: Option<Box<dyn CutsceneAudioSource>>,
    ) {
        self.events
            .push(BackendEvent::CutsceneAudioStart(request.clone()));
    }

    fn cutscene_audio_stop(&mut self, reason: CutsceneAudioStopReason) {
        self.events.push(BackendEvent::CutsceneAudioStop { reason });
    }
}

/// One engine-level audio event with its deterministic timestamp.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioEvent {
    /// Engine clock in milliseconds when the event occurred.
    pub at_ms: u64,
    /// Event payload.
    pub kind: AudioEventKind,
}

/// Engine-level audio event payloads.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioEventKind {
    SfxStarted {
        slot: usize,
        name: String,
        target: SfxTarget,
        percent: u32,
        looped: bool,
        volume: f32,
        duration_ms: Option<u64>,
        reused: bool,
        random_position: bool,
    },
    SfxStopped {
        slot: usize,
        name: String,
        reason: SfxStopReason,
    },
    SfxFadeStarted {
        slot: usize,
        name: String,
        duration_ms: u64,
    },
    AttachedAdded {
        name: String,
        target: SfxTarget,
        percent: u32,
        looped: bool,
    },
    AttachedRemoved {
        name: String,
    },
    AttachedTriggered {
        name: String,
        target: SfxTarget,
        slot: Option<usize>,
    },
    MusicQueued {
        name: String,
        looped: bool,
    },
    MusicStarted {
        name: String,
        looped: bool,
        duration_ms: Option<u64>,
    },
    MusicStopped {
        name: String,
        reason: MusicStopReason,
    },
    MusicFadeStarted {
        name: String,
        from_volume: f32,
        to_volume: f32,
        duration_ms: u64,
    },
    VoiceStarted {
        line_id: String,
        part: char,
        file_name: String,
        duration_ms: u64,
        has_audio: bool,
    },
    VoiceMissing {
        file_name: String,
    },
    VoiceStopped {
        line_id: String,
        reason: VoiceStopReason,
    },
    SamplesChanged {
        off: bool,
    },
    NextAreaSfxRandomSet,
    VolumesChanged(AudioVolumes),
    Cutscene(CutsceneEvent),
}
