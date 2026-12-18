//! Session-owned audio engine and script audio command routing.

use std::fmt;
use std::fs;
use std::path::Path;

use crate::audio::{
    AudioAssets, AudioEngine, AudioEngineConfig, AudioEvent, AudioSnapshot, CommandError,
    CommandOutcome, NullSoundBackend, SfxPlayOptions, WavTable, WsfxAction, WsfxScheduler,
    WsfxTable, load_flags, resolve_relative_case_insensitive,
};

use super::find_data_file;

const MAX_AUDIO_EVENT_LOG: usize = 512;

/// Audio engine plus the deterministic tables and event log exposed by the
/// session snapshot.
pub(crate) struct SessionAudio {
    engine: AudioEngine<NullSoundBackend>,
    event_log: Vec<AudioEvent>,
    wavs: WavTable,
    wsfx: WsfxTable,
    wsfx_scheduler: WsfxScheduler,
}

impl fmt::Debug for SessionAudio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionAudio")
            .field("clock_ms", &self.engine.clock_ms())
            .field("wav_rows", &self.wavs.len())
            .field("wsfx_records", &self.wsfx.len())
            .field("event_log", &self.event_log.len())
            .finish()
    }
}

impl SessionAudio {
    pub fn load(data_root: &Path, seed: u64) -> Self {
        let mut config = match find_data_file(data_root, "flags.dat") {
            Some(path) => load_flags(&path)
                .map(|flags| AudioEngineConfig::from_flags(&flags))
                .unwrap_or_default(),
            None => AudioEngineConfig::default(),
        };
        config.seed = seed;
        let mut engine = AudioEngine::new(config);

        let wavs = match find_data_file(data_root, "wavs.dat") {
            Some(path) => fs::read(&path)
                .ok()
                .and_then(|bytes| WavTable::parse(&bytes).ok())
                .unwrap_or_else(empty_wav_table),
            None => empty_wav_table(),
        };
        engine.apply_wav_table(&wavs);

        let wsfx = match find_data_file(data_root, "wsfx.dat") {
            Some(path) => fs::read(&path)
                .ok()
                .and_then(|bytes| WsfxTable::parse(&bytes).ok())
                .unwrap_or_else(empty_wsfx_table),
            None => empty_wsfx_table(),
        };

        // Only configure asset resolution when the original `data/wavs`
        // directory exists. Synthetic test fixtures keep the engine's
        // no-asset behavior so audio command routing is observable without
        // shipping WAV files.
        let wavs_dir =
            resolve_relative_case_insensitive(data_root, &Path::new("data").join("wavs"));
        if wavs_dir.is_some() {
            engine.set_assets(AudioAssets::new(data_root));
            let _ = engine.load_voice_language();
        }

        Self {
            engine,
            event_log: Vec::new(),
            wavs,
            wsfx,
            wsfx_scheduler: WsfxScheduler::new(seed),
        }
    }

    pub fn engine(&self) -> &AudioEngine<NullSoundBackend> {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut AudioEngine<NullSoundBackend> {
        &mut self.engine
    }

    pub fn wavs(&self) -> &WavTable {
        &self.wavs
    }

    pub fn wsfx(&self) -> &WsfxTable {
        &self.wsfx
    }

    pub fn events(&self) -> &[AudioEvent] {
        &self.event_log
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        self.engine.snapshot()
    }

    pub fn advance(&mut self, dt_ms: u64) {
        self.engine.advance(dt_ms);
        self.drain();
    }

    pub fn handle(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, CommandError> {
        let result = self.engine.handle_command_tokens(command, args);
        self.drain();
        result
    }

    pub fn drain(&mut self) {
        let events = self.engine.take_events();
        if events.is_empty() {
            return;
        }
        self.event_log.extend(events);
        if self.event_log.len() > MAX_AUDIO_EVENT_LOG {
            let drain = self.event_log.len() - MAX_AUDIO_EVENT_LOG;
            self.event_log.drain(0..drain);
        }
    }

    /// Evaluate `wsfx.dat` ambient/emitter/random scheduling for the current
    /// map, cell, and named trigger areas, and trigger attached entries on
    /// area/cell transitions.
    pub fn sync_wsfx_location(
        &mut self,
        level: &str,
        cell: (i32, i32),
        areas: &[String],
        now_ms: u64,
    ) {
        let frame = self
            .wsfx_scheduler
            .evaluate(level, cell, areas, now_ms, &self.wsfx);
        for area in &frame.entered_areas {
            let _ = self.engine.activate_area(area);
        }
        if frame.cell_changed {
            let _ = self.engine.activate_current_cell();
        }
        for action in frame.actions {
            match action {
                WsfxAction::Play {
                    name,
                    percent,
                    looped,
                    target,
                    ..
                } => {
                    let options = SfxPlayOptions::listener()
                        .with_target(target)
                        .with_percent(percent)
                        .with_looped(looped);
                    let _ = self.engine.play_sfx(&name, options);
                }
                WsfxAction::Stop { name, .. } => {
                    let _ = self.engine.stop_sfx(&name);
                }
            }
        }
        self.drain();
    }
}

fn empty_wav_table() -> WavTable {
    WavTable::parse_str("").unwrap_or_else(|_| {
        // An empty text cannot fail; this fallback keeps the function total.
        WavTable::parse_str("0none none 1.0 0\n").expect("valid synthetic empty wav table")
    })
}

fn empty_wsfx_table() -> WsfxTable {
    WsfxTable::parse_str("0\n").expect("valid empty wsfx table")
}
