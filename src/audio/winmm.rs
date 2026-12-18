//! Real Windows sound backend using `winmm` (`waveOut*`) through raw FFI.
//!
//! The backend opens the default wave output mapper at 32 kHz, 16-bit, stereo
//! (the original engine output format from `FUN_0069a730`), spawns a background
//! thread that fills a small queue of output buffers from the pure [`Mixer`],
//! and implements [`SoundBackend`]. Missing devices, missing assets, and
//! decoding errors never panic; device open failures return a clear
//! [`AudioError`] and [`SelectedSoundBackend`] falls back to
//! [`NullSoundBackend`].
//!
//! No `waveOut` device is opened unless [`WinmmSoundBackend::open`] or
//! [`SelectedSoundBackend::open`] is called explicitly. Default engine and test
//! paths stay on [`NullSoundBackend`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use super::assets::AudioAssets;
use super::cutscene::{
    CutsceneAudioSource, CutsceneAudioStartRequest, CutsceneAudioStopReason,
};
use super::error::{AudioError, AudioResult};
use super::events::{
    AudioVolumes, BackendEvent, MusicStartRequest, MusicStopReason, NullSoundBackend,
    SfxStartRequest, SfxStopReason, SoundBackend, VoiceStartRequest, VoiceStopReason,
};
use super::mixer::{
    DEFAULT_BUFFER_COUNT, DEFAULT_BUFFER_FRAMES, Mixer, OUTPUT_SAMPLE_RATE, PcmClip,
};
use super::stream::{PcmStreamQueue, StreamingResampler};
use super::wav::read_wav;

/// Maximum number of cached SFX/voice clips held by the backend.
const CLIP_CACHE_LIMIT: usize = 64;

/// Real Windows sound output backend.
pub struct WinmmSoundBackend {
    mixer: Arc<Mutex<Mixer>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    buffers_written: Arc<std::sync::atomic::AtomicU64>,
    volumes: AudioVolumes,
    assets: Option<AudioAssets>,
    voice_language: Option<String>,
    clip_cache: HashMap<String, Arc<PcmClip>>,
    cutscene: Option<CutsceneAudioHandle>,
    cutscene_error: Option<String>,
}

struct CutsceneAudioHandle {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    queue: Arc<PcmStreamQueue>,
    start_offset_ms: u64,
}

/// Decode cutscene PCM on a worker thread, resample it to 32 kHz stereo, and
/// feed the mix queue. Dropping the source kills its FFmpeg child.
fn run_cutscene_decode(
    mut source: Box<dyn CutsceneAudioSource>,
    request: CutsceneAudioStartRequest,
    queue: Arc<PcmStreamQueue>,
    stop: Arc<AtomicBool>,
) {
    let sample_rate = source.sample_rate();
    let channels = source.channels();
    if sample_rate == 0 || channels == 0 {
        queue.set_error("cutscene audio source has invalid sample rate or channels".to_owned());
        return;
    }
    if request.start_offset_ms > 0 {
        let frames = (u128::from(request.start_offset_ms) * u128::from(sample_rate) / 1000) as u64;
        if let Err(error) = source.skip_frames(frames) {
            if !stop.load(Ordering::Relaxed) {
                queue.set_error(error.to_string());
            }
            return;
        }
    }
    let mut resampler = StreamingResampler::new(sample_rate, channels);
    while !stop.load(Ordering::Relaxed) {
        match source.read_samples(2048) {
            Ok(samples) if samples.is_empty() => {
                if !stop.load(Ordering::Relaxed) {
                    let mut tail = Vec::new();
                    resampler.flush(&mut tail);
                    if !tail.is_empty() && !queue.push_stereo(&tail, stop.as_ref()) {
                        return;
                    }
                    queue.finish();
                }
                return;
            }
            Ok(samples) => {
                let mut out = Vec::new();
                resampler.push_samples(&samples, &mut out);
                if !out.is_empty() && !queue.push_stereo(&out, stop.as_ref()) {
                    return;
                }
            }
            Err(error) => {
                if !stop.load(Ordering::Relaxed) {
                    queue.set_error(error.to_string());
                }
                return;
            }
        }
    }
}

impl WinmmSoundBackend {
    /// Open the default Windows wave output device at 32 kHz, 16-bit, stereo
    /// and start the mixing thread. Returns a clear error when no device or
    /// format is available.
    pub fn open() -> AudioResult<Self> {
        let mixer = Arc::new(Mutex::new(Mixer::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let buffers_written = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let thread = platform::start_audio_thread(
            Arc::clone(&mixer),
            Arc::clone(&stop),
            Arc::clone(&buffers_written),
            DEFAULT_BUFFER_FRAMES,
            DEFAULT_BUFFER_COUNT,
        )?;
        Ok(Self {
            mixer,
            stop,
            thread: Some(thread),
            buffers_written,
            volumes: AudioVolumes::default(),
            assets: None,
            voice_language: None,
            clip_cache: HashMap::new(),
            cutscene: None,
            cutscene_error: None,
        })
    }

    /// Return `true` while the device thread is running.
    pub fn is_device_open(&self) -> bool {
        self.thread.is_some()
    }

    /// Number of buffers successfully handed to `waveOutWrite` since open.
    pub fn buffers_written(&self) -> u64 {
        self.buffers_written
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Pause or resume playback without closing the device. Pausing freezes
    /// the mixer and writes silence; unpausing resumes from the same positions.
    pub fn set_paused(&mut self, paused: bool) {
        self.lock_mixer().set_paused(paused);
    }

    /// Stop the device thread and close the wave output device. Idempotent.
    pub fn close(&mut self) {
        self.stop_cutscene_audio();
        if let Some(handle) = self.thread.take() {
            self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = handle.join();
        }
    }

    /// Return `true` while a cutscene decoder/mixer stream is configured.
    pub fn cutscene_audio_active(&self) -> bool {
        self.cutscene.is_some()
    }

    /// Last cutscene decoder error captured on stop, if any.
    pub fn cutscene_audio_error(&self) -> Option<&str> {
        self.cutscene_error.as_deref()
    }

    fn stop_cutscene_audio(&mut self) {
        let Some(mut handle) = self.cutscene.take() else {
            self.lock_mixer().stop_cutscene_audio();
            return;
        };
        handle.stop.store(true, Ordering::Relaxed);
        handle.queue.stop();
        self.lock_mixer().stop_cutscene_audio();
        if let Some(worker) = handle.worker.take() {
            let _ = worker.join();
        }
        if let Some(error) = handle.queue.take_error() {
            self.cutscene_error = Some(error);
        }
    }

    /// Number of cached clips. Mainly for diagnostics and tests.
    pub fn cached_clip_count(&self) -> usize {
        self.clip_cache.len()
    }

    /// Lock the mixer, recovering from a poisoned mutex without panicking.
    fn lock_mixer(&self) -> MutexGuard<'_, Mixer> {
        self.mixer
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Update the language used for voice clip lookup.
    fn current_voice_language(&mut self) -> Option<String> {
        if let Some(language) = &self.voice_language {
            return Some(language.clone());
        }
        let assets = self.assets.clone()?;
        let selector = assets.load_language().ok()?;
        self.voice_language = Some(selector.language.clone());
        Some(selector.language)
    }

    fn cached_clip(&mut self, path: Option<PathBuf>, use_cache: bool) -> Option<Arc<PcmClip>> {
        let path = path?;
        let key = path.to_string_lossy().to_ascii_lowercase();
        if use_cache {
            if let Some(clip) = self.clip_cache.get(&key) {
                return Some(clip.clone());
            }
        }
        let wav = read_wav(&path).ok()?;
        let clip = Arc::new(PcmClip::from_wav(&wav));
        if clip.is_empty() {
            return None;
        }
        if use_cache {
            if self.clip_cache.len() >= CLIP_CACHE_LIMIT {
                self.clip_cache.clear();
            }
            self.clip_cache.insert(key, clip.clone());
        }
        Some(clip)
    }

    fn bus_factor(&self, bus: f32) -> f32 {
        self.volumes.master * bus
    }

    /// Convert the engine's effective request volume back into a per-voice
    /// base gain so the mixer's live bus/master gains are applied exactly once.
    /// When the bus is muted at request time, fall back to the caller's
    /// un-scaled gain estimate so unmuting later still produces sound.
    fn request_base_gain(effective: f32, bus_factor: f32, fallback: f32) -> f32 {
        let effective = if effective.is_finite() {
            effective.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if bus_factor > 1.0e-6 {
            effective / bus_factor
        } else if fallback.is_finite() {
            fallback.clamp(0.0, 4.0)
        } else {
            0.0
        }
    }
}

impl Drop for WinmmSoundBackend {
    fn drop(&mut self) {
        self.close();
    }
}

impl SoundBackend for WinmmSoundBackend {
    fn sfx_start(&mut self, request: &SfxStartRequest) {
        let path = self
            .assets
            .as_ref()
            .and_then(|assets| assets.resolve_sfx_file(&request.name));
        let Some(clip) = self.cached_clip(path, true) else {
            self.lock_mixer().stop_sfx(request.slot);
            return;
        };
        let bus = self.bus_factor(self.volumes.sfx);
        let fallback = request.percent as f32 * 0.01;
        let gain = Self::request_base_gain(request.volume, bus, fallback);
        self.lock_mixer()
            .start_sfx(request.slot, clip, request.looped, gain);
    }

    fn sfx_stop(&mut self, slot: usize, _name: &str, _reason: SfxStopReason) {
        self.lock_mixer().stop_sfx(slot);
    }

    fn sfx_fade(&mut self, slot: usize, _name: &str, duration_ms: u64) {
        self.lock_mixer().fade_sfx(slot, duration_ms);
    }

    fn music_start(&mut self, request: &MusicStartRequest) {
        let path = self
            .assets
            .as_ref()
            .and_then(|assets| assets.resolve_music_file(&request.name));
        let Some(clip) = self.cached_clip(path, false) else {
            self.lock_mixer().stop_music();
            return;
        };
        let bus = self.bus_factor(self.volumes.music);
        let gain = Self::request_base_gain(request.volume, bus, 1.0);
        self.lock_mixer().start_music(clip, request.looped, gain);
    }

    fn music_stop(&mut self, _name: &str, _reason: MusicStopReason) {
        self.lock_mixer().stop_music();
    }

    fn music_fade(&mut self, _name: &str, from_volume: f32, to_volume: f32, duration_ms: u64) {
        self.lock_mixer()
            .fade_music(from_volume, to_volume, duration_ms);
    }

    fn voice_start(&mut self, request: &VoiceStartRequest) {
        let language = self.current_voice_language();
        let path = match (&self.assets, language) {
            (Some(assets), Some(language)) => {
                assets.resolve_voice_file(&language, &request.line_id, request.part)
            }
            _ => None,
        };
        let Some(clip) = self.cached_clip(path, true) else {
            self.lock_mixer().stop_voice();
            return;
        };
        let bus = self.bus_factor(self.volumes.voice);
        let gain = Self::request_base_gain(request.volume, bus, 1.0);
        self.lock_mixer().start_voice(clip, gain);
    }

    fn voice_stop(&mut self, _line_id: &str, _reason: VoiceStopReason) {
        self.lock_mixer().stop_voice();
    }

    fn set_volumes(&mut self, volumes: &AudioVolumes) {
        self.volumes = volumes.sanitized();
        self.lock_mixer().set_volumes(self.volumes);
    }

    fn reset(&mut self) {
        self.stop_cutscene_audio();
        self.lock_mixer().reset();
    }

    fn set_assets(&mut self, assets: &AudioAssets) {
        self.assets = Some(assets.clone());
        self.clip_cache.clear();
    }

    fn set_voice_language(&mut self, language: &str) {
        self.voice_language = Some(language.to_owned());
    }

    fn supports_cutscene_audio(&self) -> bool {
        true
    }

    fn cutscene_audio_start(
        &mut self,
        request: &CutsceneAudioStartRequest,
        source: Option<Box<dyn CutsceneAudioSource>>,
    ) {
        self.stop_cutscene_audio();
        let Some(source) = source else {
            return;
        };
        let queue = Arc::new(PcmStreamQueue::new(OUTPUT_SAMPLE_RATE as usize * 3));
        let stop = Arc::new(AtomicBool::new(false));
        self.lock_mixer().start_cutscene_audio(Arc::clone(&queue));
        let worker_queue = Arc::clone(&queue);
        let worker_stop = Arc::clone(&stop);
        let worker_request = request.clone();
        let spawn = std::thread::Builder::new()
            .name("opensoulbringer-cutscene-audio".to_owned())
            .spawn(move || run_cutscene_decode(source, worker_request, worker_queue, worker_stop));
        match spawn {
            Ok(worker) => {
                self.cutscene = Some(CutsceneAudioHandle {
                    stop,
                    worker: Some(worker),
                    queue,
                    start_offset_ms: request.start_offset_ms,
                });
            }
            Err(error) => {
                self.cutscene_error = Some(format!(
                    "failed to start cutscene audio worker thread: {error}"
                ));
                self.lock_mixer().stop_cutscene_audio();
            }
        }
    }

    fn cutscene_audio_stop(&mut self, _reason: CutsceneAudioStopReason) {
        self.stop_cutscene_audio();
    }

    fn cutscene_audio_position_ms(&self) -> Option<u64> {
        let handle = self.cutscene.as_ref()?;
        let position = self.lock_mixer().cutscene_position_ms()?;
        Some(handle.start_offset_ms.saturating_add(position))
    }
}

/// Backend selected for a runtime session: the real `winmm` backend when the
/// device opens, otherwise a [`NullSoundBackend`] plus the device error.
///
/// This keeps `AudioEngine<SelectedSoundBackend>` a single concrete type for
/// app/session wiring. Tests can build the fallback variant without touching a
/// device through [`SelectedSoundBackend::from_backend_result`].
pub struct SelectedSoundBackend {
    inner: SelectedInner,
    fallback_error: Option<AudioError>,
}

enum SelectedInner {
    Real(WinmmSoundBackend),
    Null(NullSoundBackend),
}

impl SelectedSoundBackend {
    /// Try to open the real Windows backend; on failure, fall back to
    /// [`NullSoundBackend`] and keep the device error for diagnostics.
    pub fn open() -> Self {
        Self::from_backend_result(WinmmSoundBackend::open())
    }

    /// Build a selected backend from the result of opening the real backend.
    pub fn from_backend_result(result: AudioResult<WinmmSoundBackend>) -> Self {
        match result {
            Ok(backend) => Self {
                inner: SelectedInner::Real(backend),
                fallback_error: None,
            },
            Err(error) => Self {
                inner: SelectedInner::Null(NullSoundBackend::new()),
                fallback_error: Some(error),
            },
        }
    }

    /// Build an explicit null fallback with a diagnostic error.
    pub fn fallback(error: AudioError) -> Self {
        Self {
            inner: SelectedInner::Null(NullSoundBackend::new()),
            fallback_error: Some(error),
        }
    }

    /// Return `true` when the real `winmm` device is active.
    pub fn is_real(&self) -> bool {
        matches!(self.inner, SelectedInner::Real(_))
    }

    /// Return the device open error when the fallback null backend is active.
    pub fn fallback_error(&self) -> Option<&AudioError> {
        self.fallback_error.as_ref()
    }

    /// Access the recording null backend when fallback is active.
    pub fn null_backend(&self) -> Option<&NullSoundBackend> {
        match &self.inner {
            SelectedInner::Null(null) => Some(null),
            SelectedInner::Real(_) => None,
        }
    }

    /// Recorded null-backend events, or an empty slice when the real backend is
    /// active.
    pub fn null_events(&self) -> &[BackendEvent] {
        self.null_backend()
            .map(NullSoundBackend::events)
            .unwrap_or(&[])
    }

    /// Explicitly close the real device thread, if any.
    pub fn close(&mut self) {
        if let SelectedInner::Real(real) = &mut self.inner {
            real.close();
        }
    }

    /// Last cutscene decoder error captured by the real backend, if any.
    pub fn cutscene_audio_error(&self) -> Option<&str> {
        match &self.inner {
            SelectedInner::Real(real) => real.cutscene_audio_error(),
            SelectedInner::Null(_) => None,
        }
    }

    /// Pause or resume the real device mixer. A no-op for null fallback.
    pub fn set_paused(&mut self, paused: bool) {
        if let SelectedInner::Real(real) = &mut self.inner {
            real.set_paused(paused);
        }
    }
}

impl SoundBackend for SelectedSoundBackend {
    fn sfx_start(&mut self, request: &SfxStartRequest) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.sfx_start(request),
            SelectedInner::Null(null) => null.sfx_start(request),
        }
    }

    fn sfx_stop(&mut self, slot: usize, name: &str, reason: SfxStopReason) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.sfx_stop(slot, name, reason),
            SelectedInner::Null(null) => null.sfx_stop(slot, name, reason),
        }
    }

    fn sfx_fade(&mut self, slot: usize, name: &str, duration_ms: u64) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.sfx_fade(slot, name, duration_ms),
            SelectedInner::Null(null) => null.sfx_fade(slot, name, duration_ms),
        }
    }

    fn music_start(&mut self, request: &MusicStartRequest) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.music_start(request),
            SelectedInner::Null(null) => null.music_start(request),
        }
    }

    fn music_stop(&mut self, name: &str, reason: MusicStopReason) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.music_stop(name, reason),
            SelectedInner::Null(null) => null.music_stop(name, reason),
        }
    }

    fn music_fade(&mut self, name: &str, from_volume: f32, to_volume: f32, duration_ms: u64) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.music_fade(name, from_volume, to_volume, duration_ms),
            SelectedInner::Null(null) => null.music_fade(name, from_volume, to_volume, duration_ms),
        }
    }

    fn voice_start(&mut self, request: &VoiceStartRequest) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.voice_start(request),
            SelectedInner::Null(null) => null.voice_start(request),
        }
    }

    fn voice_stop(&mut self, line_id: &str, reason: VoiceStopReason) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.voice_stop(line_id, reason),
            SelectedInner::Null(null) => null.voice_stop(line_id, reason),
        }
    }

    fn set_volumes(&mut self, volumes: &AudioVolumes) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.set_volumes(volumes),
            SelectedInner::Null(null) => null.set_volumes(volumes),
        }
    }

    fn reset(&mut self) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.reset(),
            SelectedInner::Null(null) => null.reset(),
        }
    }

    fn set_assets(&mut self, assets: &AudioAssets) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.set_assets(assets),
            SelectedInner::Null(null) => null.set_assets(assets),
        }
    }

    fn set_voice_language(&mut self, language: &str) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.set_voice_language(language),
            SelectedInner::Null(null) => null.set_voice_language(language),
        }
    }

    fn supports_cutscene_audio(&self) -> bool {
        match &self.inner {
            SelectedInner::Real(real) => real.supports_cutscene_audio(),
            SelectedInner::Null(_) => false,
        }
    }

    fn cutscene_audio_start(
        &mut self,
        request: &CutsceneAudioStartRequest,
        source: Option<Box<dyn CutsceneAudioSource>>,
    ) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.cutscene_audio_start(request, source),
            SelectedInner::Null(null) => null.cutscene_audio_start(request, source),
        }
    }

    fn cutscene_audio_stop(&mut self, reason: CutsceneAudioStopReason) {
        match &mut self.inner {
            SelectedInner::Real(real) => real.cutscene_audio_stop(reason),
            SelectedInner::Null(null) => null.cutscene_audio_stop(reason),
        }
    }

    fn cutscene_audio_position_ms(&self) -> Option<u64> {
        match &self.inner {
            SelectedInner::Real(real) => real.cutscene_audio_position_ms(),
            SelectedInner::Null(_) => None,
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use super::AudioError;
    use super::Mixer;

    type HWAVEOUT = *mut c_void;

    const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
    const CALLBACK_NULL: usize = 0;
    const WAVE_FORMAT_PCM: u16 = 1;
    const WHDR_DONE: u32 = 0x0000_0001;
    const MMSYSERR_NOERROR: u32 = 0;
    const WAVERR_STILLPLAYING: u32 = 33;

    #[repr(C)]
    struct WaveFormatEx {
        format_tag: u16,
        channels: u16,
        samples_per_sec: u32,
        avg_bytes_per_sec: u32,
        block_align: u16,
        bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutOpen(
            phwo: *mut HWAVEOUT,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveOutPrepareHeader(hwo: HWAVEOUT, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutWrite(hwo: HWAVEOUT, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutReset(hwo: HWAVEOUT) -> u32;
        fn waveOutUnprepareHeader(hwo: HWAVEOUT, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveOutClose(hwo: HWAVEOUT) -> u32;
    }

    struct WinmmDevice {
        handle: HWAVEOUT,
    }

    // The waveOut handle is only used by the audio thread after open.
    unsafe impl Send for WinmmDevice {}

    impl WinmmDevice {
        fn open() -> Result<Self, AudioError> {
            let format = WaveFormatEx {
                format_tag: WAVE_FORMAT_PCM,
                channels: super::super::mixer::OUTPUT_CHANNELS as u16,
                samples_per_sec: super::super::mixer::OUTPUT_SAMPLE_RATE,
                avg_bytes_per_sec: super::super::mixer::OUTPUT_SAMPLE_RATE
                    * super::super::mixer::OUTPUT_CHANNELS as u32
                    * 2,
                block_align: (super::super::mixer::OUTPUT_CHANNELS as u16) * 2,
                bits_per_sample: 16,
                cb_size: 0,
            };
            let mut handle: HWAVEOUT = ptr::null_mut();
            let result = unsafe {
                waveOutOpen(
                    &mut handle,
                    WAVE_MAPPER,
                    &format,
                    0,
                    CALLBACK_NULL as usize,
                    0,
                )
            };
            if result != MMSYSERR_NOERROR {
                return Err(AudioError::new(format!(
                    "winmm: waveOutOpen failed for 32000 Hz 16-bit stereo (MMRESULT {result}: {})",
                    mmresult_text(result)
                )));
            }
            Ok(Self { handle })
        }

        fn close(self) {
            let mut result = MMSYSERR_NOERROR;
            for _ in 0..100 {
                result = unsafe { waveOutClose(self.handle) };
                if result != WAVERR_STILLPLAYING {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            let _ = result;
        }
    }

    fn mmresult_text(code: u32) -> &'static str {
        match code {
            2 => "MMSYSERR_BADDEVICEID",
            4 => "MMSYSERR_ALLOCATED",
            6 => "MMSYSERR_NODRIVER",
            7 => "MMSYSERR_NOMEM",
            8 => "MMSYSERR_NOTSUPPORTED",
            11 => "MMSYSERR_INVALPARAM",
            32 => "WAVERR_BADFORMAT",
            33 => "WAVERR_STILLPLAYING",
            34 => "WAVERR_UNPREPARED",
            35 => "WAVERR_SYNC",
            _ => "unknown waveOut error",
        }
    }

    struct OutputBuffer {
        samples: Vec<i16>,
        header: Box<WaveHdr>,
        prepared: bool,
        queued: bool,
    }

    impl OutputBuffer {
        fn new(frames: usize) -> Self {
            Self {
                samples: vec![0i16; frames * 2],
                header: Box::new(WaveHdr {
                    lp_data: ptr::null_mut(),
                    dw_buffer_length: 0,
                    dw_bytes_recorded: 0,
                    dw_user: 0,
                    dw_flags: 0,
                    dw_loops: 0,
                    lp_next: ptr::null_mut(),
                    reserved: 0,
                }),
                prepared: false,
                queued: false,
            }
        }

        fn header_size() -> u32 {
            std::mem::size_of::<WaveHdr>() as u32
        }

        fn is_done(&self) -> bool {
            if !self.queued {
                return true;
            }
            let flags = unsafe { ptr::read_volatile(&self.header.dw_flags) };
            flags & WHDR_DONE != 0
        }
    }

    pub(super) fn start_audio_thread(
        mixer: Arc<Mutex<Mixer>>,
        stop: Arc<AtomicBool>,
        buffers_written: Arc<AtomicU64>,
        buffer_frames: usize,
        buffer_count: usize,
    ) -> Result<JoinHandle<()>, AudioError> {
        let device = WinmmDevice::open()?;
        let buffer_frames = buffer_frames.max(1);
        let buffer_count = buffer_count.max(1);
        let spawn = thread::Builder::new()
            .name("opensoulbringer-winmm".to_owned())
            .spawn(move || {
                run_audio_thread(
                    device,
                    mixer,
                    stop,
                    buffers_written,
                    buffer_frames,
                    buffer_count,
                )
            });
        match spawn {
            Ok(handle) => Ok(handle),
            Err(err) => Err(AudioError::new(format!(
                "winmm: failed to start audio mixing thread: {err}"
            ))),
        }
    }

    fn run_audio_thread(
        device: WinmmDevice,
        mixer: Arc<Mutex<Mixer>>,
        stop: Arc<AtomicBool>,
        buffers_written: Arc<AtomicU64>,
        buffer_frames: usize,
        buffer_count: usize,
    ) {
        let handle = device.handle;
        let mut buffers: Vec<OutputBuffer> = (0..buffer_count)
            .map(|_| OutputBuffer::new(buffer_frames))
            .collect();

        while !stop.load(Ordering::Relaxed) {
            for buffer in buffers.iter_mut() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if !buffer.is_done() {
                    continue;
                }
                if buffer.prepared {
                    let result = unsafe {
                        waveOutUnprepareHeader(
                            handle,
                            buffer.header.as_mut(),
                            OutputBuffer::header_size(),
                        )
                    };
                    if result == WAVERR_STILLPLAYING {
                        continue;
                    }
                    buffer.prepared = false;
                    buffer.queued = false;
                }
                if buffer.queued {
                    buffer.queued = false;
                }
                {
                    let mut mixer = mixer.lock().unwrap_or_else(|poison| poison.into_inner());
                    mixer.mix_into(&mut buffer.samples);
                }
                buffer.header.lp_data = buffer.samples.as_mut_ptr() as *mut u8;
                buffer.header.dw_buffer_length = (buffer.samples.len() * 2) as u32;
                buffer.header.dw_bytes_recorded = 0;
                buffer.header.dw_flags = 0;
                buffer.header.dw_loops = 0;
                buffer.header.lp_next = ptr::null_mut();
                buffer.header.reserved = 0;
                let prepare = unsafe {
                    waveOutPrepareHeader(
                        handle,
                        buffer.header.as_mut(),
                        OutputBuffer::header_size(),
                    )
                };
                if prepare != MMSYSERR_NOERROR {
                    continue;
                }
                buffer.prepared = true;
                let write = unsafe {
                    waveOutWrite(handle, buffer.header.as_mut(), OutputBuffer::header_size())
                };
                if write == MMSYSERR_NOERROR {
                    buffer.queued = true;
                    buffers_written.fetch_add(1, Ordering::Relaxed);
                } else {
                    let _ = unsafe {
                        waveOutUnprepareHeader(
                            handle,
                            buffer.header.as_mut(),
                            OutputBuffer::header_size(),
                        )
                    };
                    buffer.prepared = false;
                }
            }
            thread::sleep(Duration::from_millis(2));
        }

        unsafe {
            waveOutReset(handle);
        }
        for buffer in buffers.iter_mut() {
            if buffer.prepared {
                for _ in 0..100 {
                    let result = unsafe {
                        waveOutUnprepareHeader(
                            handle,
                            buffer.header.as_mut(),
                            OutputBuffer::header_size(),
                        )
                    };
                    if result != WAVERR_STILLPLAYING {
                        break;
                    }
                    thread::sleep(Duration::from_millis(1));
                }
                buffer.prepared = false;
                buffer.queued = false;
            }
        }
        device.close();
    }
}

#[cfg(not(windows))]
mod platform {
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    use super::{AudioError, Mixer};

    pub(super) fn start_audio_thread(
        _mixer: Arc<Mutex<Mixer>>,
        _stop: Arc<AtomicBool>,
        _buffers_written: Arc<AtomicU64>,
        _buffer_frames: usize,
        _buffer_count: usize,
    ) -> Result<JoinHandle<()>, AudioError> {
        Err(AudioError::new(
            "winmm sound backend is only supported on Windows",
        ))
    }
}
