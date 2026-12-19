//! Pure PCM mixing core used by the real Windows sound backend.
//!
//! The mixer has no device dependency. It resamples PCM16 WAV data to the
//! engine output format (32 kHz, 16-bit, stereo, matching the original
//! `FUN_0069a730` format), tracks 64 cached SFX slots, one music stream, and
//! one voice stream, applies bus gains, per-voice fades, and loop wrapping, and
//! writes soft-clipped interleaved `i16` samples into a caller-provided buffer.
//!
//! All methods are deterministic and can be tested without an audio device.

use std::sync::Arc;

use super::events::AudioVolumes;
use super::stream::{PcmStreamQueue, StreamRead};
use super::wav::WavFile;

/// Output sample rate of the real backend in Hz (original engine: 32000).
pub const OUTPUT_SAMPLE_RATE: u32 = 32_000;
/// Output channel count (stereo).
pub const OUTPUT_CHANNELS: usize = 2;
/// Number of cached SFX slots exposed by the original engine.
pub const MIXER_SFX_SLOTS: usize = 64;
/// Default device buffer size in output frames (20 ms at 32 kHz).
pub const DEFAULT_BUFFER_FRAMES: usize = 640;
/// Default number of queued waveOut buffers (double/multi-buffering).
pub const DEFAULT_BUFFER_COUNT: usize = 4;

/// A decoded PCM clip already converted to the output format.
///
/// Samples are interleaved stereo (`L, R`) at [`OUTPUT_SAMPLE_RATE`]. Clips are
/// cheap to clone because the sample buffer is shared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcmClip {
    samples: Arc<[i16]>,
    frames: usize,
}

impl PcmClip {
    /// Create an empty clip.
    pub fn empty() -> Self {
        Self {
            samples: Arc::from([]),
            frames: 0,
        }
    }

    /// Create a clip from interleaved stereo samples already at the output
    /// rate. An odd trailing sample is ignored.
    pub fn from_output_samples(samples: Vec<i16>) -> Self {
        let frames = samples.len() / OUTPUT_CHANNELS;
        let mut samples = samples;
        samples.truncate(frames * OUTPUT_CHANNELS);
        Self {
            samples: Arc::from(samples),
            frames,
        }
    }

    /// Convert arbitrary PCM16 samples (mono or stereo at any rate) to the
    /// output format.
    pub fn from_interleaved(samples: &[i16], sample_rate: u32, channels: u16) -> Self {
        let converted = resample_to_output(samples, sample_rate, channels);
        Self::from_output_samples(converted)
    }

    /// Convert a parsed WAV file to the output format.
    pub fn from_wav(wav: &WavFile) -> Self {
        Self::from_interleaved(&wav.samples, wav.sample_rate, wav.channels)
    }

    /// Number of stereo frames in the clip.
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Number of interleaved `i16` samples (`frames * 2`).
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Return `true` when the clip has no frames.
    pub fn is_empty(&self) -> bool {
        self.frames == 0
    }

    /// Interleaved stereo samples at [`OUTPUT_SAMPLE_RATE`].
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    /// Return the left/right samples for one frame, if in range.
    pub fn frame(&self, index: usize) -> Option<(i16, i16)> {
        if index >= self.frames {
            return None;
        }
        let offset = index * OUTPUT_CHANNELS;
        Some((self.samples[offset], self.samples[offset + 1]))
    }

    /// Duration of the clip in milliseconds, rounded to nearest.
    pub fn duration_ms(&self) -> u64 {
        if self.frames == 0 {
            return 0;
        }
        ((self.frames as u128 * 1000 + u128::from(OUTPUT_SAMPLE_RATE) / 2)
            / u128::from(OUTPUT_SAMPLE_RATE)) as u64
    }
}

/// Convert interleaved PCM16 samples to stereo at [`OUTPUT_SAMPLE_RATE`] using
/// linear interpolation. Mono input is duplicated to both channels. Invalid
/// rate/channel counts and empty input return an empty buffer.
pub fn resample_to_output(samples: &[i16], sample_rate: u32, channels: u16) -> Vec<i16> {
    if sample_rate == 0 || channels == 0 || samples.is_empty() {
        return Vec::new();
    }
    let channels = usize::from(channels);
    let src_frames = samples.len() / channels;
    if src_frames == 0 {
        return Vec::new();
    }
    if sample_rate == OUTPUT_SAMPLE_RATE && channels == OUTPUT_CHANNELS {
        return samples[..src_frames * OUTPUT_CHANNELS].to_vec();
    }
    let out_frames = if sample_rate == OUTPUT_SAMPLE_RATE {
        src_frames
    } else {
        let numerator =
            src_frames as u128 * u128::from(OUTPUT_SAMPLE_RATE) + u128::from(sample_rate) / 2;
        ((numerator / u128::from(sample_rate)) as usize).max(1)
    };
    let mut out = Vec::with_capacity(out_frames * OUTPUT_CHANNELS);
    let src_channel = |frame: usize, channel: usize| -> i16 {
        let c = if channel < channels { channel } else { 0 };
        samples[frame * channels + c]
    };
    let step = f64::from(sample_rate) / f64::from(OUTPUT_SAMPLE_RATE);
    for frame in 0..out_frames {
        let position = frame as f64 * step;
        let base = (position.floor() as usize).min(src_frames - 1);
        let next = (base + 1).min(src_frames - 1);
        let frac = (position - base as f64).clamp(0.0, 1.0) as f32;
        for channel in 0..OUTPUT_CHANNELS {
            let a = f32::from(src_channel(base, channel));
            let b = f32::from(src_channel(next, channel));
            let value = a + (b - a) * frac;
            out.push(value.round().clamp(-32768.0, 32767.0) as i16);
        }
    }
    out
}

/// Soft-clip one mixed sample.
///
/// Values within `[-0.85, 0.85]` pass through unchanged so normal levels stay
/// exact. Above the knee, a smooth `tanh` curve approaches `±1` with unity
/// slope at the knee. Non-finite input becomes zero and extreme values clamp
/// to `±1`.
pub fn soft_clip_sample(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    const KNEE: f32 = 0.85;
    const ROOM: f32 = 1.0 - KNEE;
    let magnitude = value.abs();
    if magnitude <= KNEE {
        return value;
    }
    let compressed = KNEE + ROOM * ((magnitude - KNEE) / ROOM).tanh();
    compressed.copysign(value)
}

/// Convert one normalized sample to signed 16-bit PCM after soft clipping.
pub fn normalize_to_i16(value: f32) -> i16 {
    let clipped = soft_clip_sample(value);
    (clipped * 32767.0).round().clamp(-32768.0, 32767.0) as i16
}

/// Bus a mixed voice belongs to. Each bus has its own gain plus master gain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerBus {
    Sfx,
    Music,
    Voice,
}

/// Snapshot of active voice counts in a [`Mixer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MixerCounts {
    pub sfx: usize,
    pub music: usize,
    pub voice: usize,
}

#[derive(Debug, Clone)]
struct MixVoice {
    clip: Arc<PcmClip>,
    /// Per-voice gain before bus/master gains.
    base_gain: f32,
    /// Next source frame to read.
    position: usize,
    looped: bool,
    active: bool,
    fade_from: f32,
    fade_to: f32,
    fade_total_frames: u64,
    fade_elapsed_frames: u64,
}

impl MixVoice {
    fn new(clip: Arc<PcmClip>, looped: bool, base_gain: f32) -> Self {
        let active = !clip.is_empty();
        Self {
            clip,
            base_gain: if base_gain.is_finite() {
                base_gain.max(0.0)
            } else {
                0.0
            },
            position: 0,
            looped,
            active,
            fade_from: 1.0,
            fade_to: 1.0,
            fade_total_frames: 0,
            fade_elapsed_frames: 0,
        }
    }

    fn current_fade(&self) -> f32 {
        if self.fade_total_frames == 0 || self.fade_elapsed_frames >= self.fade_total_frames {
            return self.fade_to;
        }
        let progress = self.fade_elapsed_frames as f32 / self.fade_total_frames as f32;
        (self.fade_from + (self.fade_to - self.fade_from) * progress).clamp(0.0, 1.0)
    }

    fn start_fade(&mut self, from: f32, to: f32, duration_ms: u64) {
        let from = if from.is_finite() {
            from.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let to = if to.is_finite() {
            to.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let frames = u128::from(duration_ms) * u128::from(OUTPUT_SAMPLE_RATE) / 1000;
        self.fade_from = from;
        self.fade_to = to;
        self.fade_total_frames = frames.min(u128::from(u64::MAX)) as u64;
        self.fade_elapsed_frames = 0;
        if self.fade_total_frames == 0 {
            self.fade_from = to;
            self.fade_to = to;
            if to <= 0.0 {
                self.active = false;
            }
        }
    }

    /// Read the next stereo sample multiplied by per-voice gain and fade.
    fn next_sample(&mut self) -> Option<(f32, f32)> {
        if !self.active {
            return None;
        }
        let frames = self.clip.frames();
        if frames == 0 {
            self.active = false;
            return None;
        }
        if self.position >= frames {
            if self.looped {
                self.position %= frames;
            } else {
                self.active = false;
                return None;
            }
        }
        let offset = self.position * OUTPUT_CHANNELS;
        let left = f32::from(self.clip.samples[offset]) / 32768.0;
        let right = f32::from(self.clip.samples[offset + 1]) / 32768.0;
        let fade = self.current_fade();
        let gain = self.base_gain * fade;
        self.position += 1;
        if self.position >= frames && !self.looped {
            // The voice is finished after this sample if no fade keeps it
            // alive; mark inactive now so the next call returns None.
            self.active = false;
        }
        if self.fade_total_frames > 0 && self.fade_elapsed_frames < self.fade_total_frames {
            self.fade_elapsed_frames += 1;
            if self.fade_elapsed_frames >= self.fade_total_frames && self.fade_to <= 0.0 {
                self.active = false;
            }
        }
        Some((left * gain, right * gain))
    }
}

/// Pure software mixer for 64 SFX slots, one music stream, one voice, and an
/// optional streamed cutscene audio track.
#[derive(Debug, Clone)]
pub struct Mixer {
    volumes: AudioVolumes,
    paused: bool,
    sfx_slots: Vec<Option<MixVoice>>,
    music: Option<MixVoice>,
    voice: Option<MixVoice>,
    cutscene: Option<CutsceneMixVoice>,
}

#[derive(Debug, Clone)]
struct CutsceneMixVoice {
    queue: Arc<PcmStreamQueue>,
    next_frame: u64,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

impl Mixer {
    /// Create a silent mixer with default unity volumes.
    pub fn new() -> Self {
        Self {
            volumes: AudioVolumes::default(),
            paused: false,
            sfx_slots: (0..MIXER_SFX_SLOTS).map(|_| None).collect(),
            music: None,
            voice: None,
            cutscene: None,
        }
    }

    /// Current bus and master gains.
    pub fn volumes(&self) -> AudioVolumes {
        self.volumes
    }

    /// Set bus and master gains. Values are clamped to `0.0..=1.0`; master `0`
    /// mutes output without advancing or skipping voices.
    pub fn set_volumes(&mut self, volumes: AudioVolumes) {
        self.volumes = volumes.sanitized();
    }

    /// Return `true` while the mixer is paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Freeze output and voice positions when `paused` is true. Unpausing
    /// resumes from the same positions.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Start or replace an SFX slot. Returns `false` for an out-of-range slot
    /// or an empty clip.
    pub fn start_sfx(
        &mut self,
        slot: usize,
        clip: Arc<PcmClip>,
        looped: bool,
        base_gain: f32,
    ) -> bool {
        let Some(entry) = self.sfx_slots.get_mut(slot) else {
            return false;
        };
        if clip.is_empty() {
            *entry = None;
            return false;
        }
        *entry = Some(MixVoice::new(clip, looped, base_gain));
        true
    }

    /// Stop one SFX slot.
    pub fn stop_sfx(&mut self, slot: usize) {
        if let Some(entry) = self.sfx_slots.get_mut(slot) {
            *entry = None;
        }
    }

    /// Start a linear fade-out for one SFX slot over `duration_ms`.
    pub fn fade_sfx(&mut self, slot: usize, duration_ms: u64) {
        let Some(Some(voice)) = self.sfx_slots.get_mut(slot) else {
            return;
        };
        let from = voice.current_fade();
        voice.start_fade(from, 0.0, duration_ms);
    }

    /// Start (and replace) the music stream.
    pub fn start_music(&mut self, clip: Arc<PcmClip>, looped: bool, base_gain: f32) -> bool {
        if clip.is_empty() {
            self.music = None;
            return false;
        }
        self.music = Some(MixVoice::new(clip, looped, base_gain));
        true
    }

    /// Stop the music stream.
    pub fn stop_music(&mut self) {
        self.music = None;
    }

    /// Start a music fade from `from_volume` to `to_volume` over `duration_ms`.
    pub fn fade_music(&mut self, from_volume: f32, to_volume: f32, duration_ms: u64) {
        let Some(voice) = self.music.as_mut() else {
            return;
        };
        voice.start_fade(from_volume, to_volume, duration_ms);
    }

    /// Start (and replace) the voice stream.
    pub fn start_voice(&mut self, clip: Arc<PcmClip>, base_gain: f32) -> bool {
        if clip.is_empty() {
            self.voice = None;
            return false;
        }
        self.voice = Some(MixVoice::new(clip, false, base_gain));
        true
    }

    /// Stop the voice stream.
    pub fn stop_voice(&mut self) {
        self.voice = None;
    }

    /// Start or replace the streamed cutscene audio track.
    pub fn start_cutscene_audio(&mut self, queue: Arc<PcmStreamQueue>) {
        self.cutscene = Some(CutsceneMixVoice {
            queue,
            next_frame: 0,
        });
    }

    /// Stop the cutscene audio track immediately.
    pub fn stop_cutscene_audio(&mut self) {
        self.cutscene = None;
    }

    /// Return `true` while a cutscene audio stream is active in the mixer.
    pub fn cutscene_active(&self) -> bool {
        self.cutscene.is_some()
    }

    /// Output frames mixed from the cutscene stream since it started.
    pub fn cutscene_played_frames(&self) -> Option<u64> {
        self.cutscene.as_ref().map(|voice| voice.next_frame)
    }

    /// Output milliseconds of cutscene audio mixed since it started.
    pub fn cutscene_position_ms(&self) -> Option<u64> {
        self.cutscene
            .as_ref()
            .map(|voice| (voice.next_frame as u128 * 1000 / u128::from(OUTPUT_SAMPLE_RATE)) as u64)
    }

    /// Stop every voice and reset positions and fades. Volumes are kept.
    pub fn reset(&mut self) {
        for slot in &mut self.sfx_slots {
            *slot = None;
        }
        self.music = None;
        self.voice = None;
        self.cutscene = None;
    }

    /// Return `true` when the SFX slot has an active voice.
    pub fn sfx_active(&self, slot: usize) -> bool {
        self.sfx_slots
            .get(slot)
            .is_some_and(|voice| voice.as_ref().is_some_and(|voice| voice.active))
    }

    /// Return `true` when the music stream has an active voice.
    pub fn music_active(&self) -> bool {
        self.music.as_ref().is_some_and(|voice| voice.active)
    }

    /// Return `true` when the voice stream has an active voice.
    pub fn voice_active(&self) -> bool {
        self.voice.as_ref().is_some_and(|voice| voice.active)
    }

    /// Count active voices per group.
    pub fn active_counts(&self) -> MixerCounts {
        MixerCounts {
            sfx: self
                .sfx_slots
                .iter()
                .flatten()
                .filter(|voice| voice.active)
                .count(),
            music: usize::from(self.music_active()),
            voice: usize::from(self.voice_active()),
        }
    }

    /// Fill `out` with interleaved stereo `i16` samples at
    /// [`OUTPUT_SAMPLE_RATE`].
    ///
    /// `out.len()` must be even; an odd trailing sample is left untouched. If
    /// the mixer is paused, silence is written and voice positions do not
    /// advance. Returns the number of stereo frames written.
    pub fn mix_into(&mut self, out: &mut [i16]) -> usize {
        let frames = out.len() / OUTPUT_CHANNELS;
        if frames == 0 {
            return 0;
        }
        if self.paused {
            out[..frames * OUTPUT_CHANNELS].fill(0);
            return frames;
        }
        let volumes = self.volumes;
        let sfx_gain = volumes.master * volumes.sfx;
        let music_gain = volumes.master * volumes.music;
        let voice_gain = volumes.master * volumes.voice;
        let cutscene_gain = volumes.master;

        for frame_index in 0..frames {
            let mut left = 0.0f32;
            let mut right = 0.0f32;
            for slot in &mut self.sfx_slots {
                let Some(voice) = slot.as_mut() else {
                    continue;
                };
                if let Some((l, r)) = voice.next_sample() {
                    left += l * sfx_gain;
                    right += r * sfx_gain;
                }
                let done = !voice.active;
                if done {
                    *slot = None;
                }
            }
            if let Some(voice) = self.music.as_mut() {
                if let Some((l, r)) = voice.next_sample() {
                    left += l * music_gain;
                    right += r * music_gain;
                }
                if !voice.active {
                    self.music = None;
                }
            }
            if let Some(voice) = self.voice.as_mut() {
                if let Some((l, r)) = voice.next_sample() {
                    left += l * voice_gain;
                    right += r * voice_gain;
                }
                if !voice.active {
                    self.voice = None;
                }
            }
            if let Some(cutscene) = self.cutscene.as_mut() {
                match cutscene.queue.pop_for_frame(cutscene.next_frame) {
                    StreamRead::Frame(l, r) => {
                        left += (f32::from(l) / 32768.0) * cutscene_gain;
                        right += (f32::from(r) / 32768.0) * cutscene_gain;
                        cutscene.next_frame = cutscene.next_frame.saturating_add(1);
                    }
                    StreamRead::Underrun => {
                        cutscene.next_frame = cutscene.next_frame.saturating_add(1);
                    }
                    StreamRead::Eof => {
                        self.cutscene = None;
                    }
                }
            }
            out[frame_index * OUTPUT_CHANNELS] = normalize_to_i16(left);
            out[frame_index * OUTPUT_CHANNELS + 1] = normalize_to_i16(right);
        }
        frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant_clip(value: i16, frames: usize) -> Arc<PcmClip> {
        let samples = vec![value; frames * OUTPUT_CHANNELS];
        Arc::new(PcmClip::from_output_samples(samples))
    }

    #[test]
    fn resampling_handles_fast_path_mono_and_rates() {
        let stereo = vec![1i16, 2, 3, 4];
        assert_eq!(resample_to_output(&stereo, 32_000, 2), stereo);
        assert_eq!(
            resample_to_output(&[10, 20], 32_000, 1),
            vec![10, 10, 20, 20]
        );
        let upsampled = resample_to_output(&[0, 100], 16_000, 1);
        assert_eq!(upsampled.len(), 8);
        assert_eq!(&upsampled[0..2], &[0, 0]);
        assert_eq!(&upsampled[2..4], &[50, 50]);
        assert_eq!(&upsampled[6..8], &[100, 100]);
        assert!(resample_to_output(&[1, 2], 0, 1).is_empty());
        assert!(resample_to_output(&[1, 2], 32_000, 0).is_empty());
        assert!(resample_to_output(&[], 32_000, 2).is_empty());
    }

    #[test]
    fn soft_clip_is_bounded_and_unity_near_zero() {
        assert_eq!(soft_clip_sample(0.0), 0.0);
        assert_eq!(soft_clip_sample(f32::NAN), 0.0);
        assert_eq!(soft_clip_sample(100.0), 1.0);
        assert_eq!(soft_clip_sample(-100.0), -1.0);
        assert_eq!(soft_clip_sample(0.5), 0.5);
        assert_eq!(soft_clip_sample(-0.85), -0.85);
        assert!((soft_clip_sample(0.001) - 0.001).abs() < 1.0e-6);
        assert!(soft_clip_sample(1.5) > 0.99 && soft_clip_sample(1.5) < 1.0);
        assert!(soft_clip_sample(-1.5) < -0.99);
        let mut last = -1.0f32;
        for step in 0..=200 {
            let x = -2.0 + step as f32 * 0.02;
            let y = soft_clip_sample(x);
            assert!((-1.0..=1.0).contains(&y));
            assert!(y >= last, "soft clip must be monotonic");
            last = y;
        }
    }

    #[test]
    fn mixer_silence_and_volume_zero_mute() {
        let mut mixer = Mixer::new();
        let mut out = vec![123i16; 8];
        assert_eq!(mixer.mix_into(&mut out), 4);
        assert_eq!(out, vec![0i16; 8]);

        mixer.start_sfx(0, constant_clip(16_384, 100), false, 1.0);
        mixer.set_volumes(AudioVolumes {
            master: 0.0,
            ..AudioVolumes::default()
        });
        let mut muted = vec![0i16; 8];
        mixer.mix_into(&mut muted);
        assert!(muted.iter().all(|&s| s == 0));
        assert!(mixer.sfx_active(0), "mute keeps the voice timeline running");
    }

    #[test]
    fn mixer_plays_one_shot_and_finishes() {
        let mut mixer = Mixer::new();
        let clip = Arc::new(PcmClip::from_output_samples(vec![1000, -1000, 2000, -2000]));
        assert!(mixer.start_sfx(3, clip, false, 1.0));
        let mut out = vec![0i16; 8];
        assert_eq!(mixer.mix_into(&mut out), 4);
        assert_eq!(out, vec![1000, -1000, 2000, -2000, 0, 0, 0, 0]);
        assert!(!mixer.sfx_active(3));
        assert_eq!(mixer.active_counts(), MixerCounts::default());
    }

    #[test]
    fn mixer_loops_sfx_and_fades_music_and_voice() {
        let mut mixer = Mixer::new();
        let loop_clip = Arc::new(PcmClip::from_output_samples(vec![100, 100, 200, 200]));
        assert!(mixer.start_sfx(0, loop_clip, true, 1.0));
        let mut out = vec![0i16; 12];
        mixer.mix_into(&mut out);
        assert_eq!(
            out,
            vec![100, 100, 200, 200, 100, 100, 200, 200, 100, 100, 200, 200]
        );
        assert!(mixer.sfx_active(0));
        mixer.fade_sfx(0, 0);
        mixer.mix_into(&mut out);
        assert_eq!(out, vec![0i16; 12]);
        assert!(!mixer.sfx_active(0));
        mixer.stop_sfx(0);
    }

    #[test]
    fn mixer_applies_bus_and_master_gains() {
        let mut mixer = Mixer::new();
        mixer.start_sfx(0, constant_clip(10_000, 16), false, 0.5);
        mixer.start_music(constant_clip(10_000, 16), true, 0.5);
        mixer.start_voice(constant_clip(10_000, 16), 0.5);
        mixer.set_volumes(AudioVolumes {
            master: 0.5,
            music: 0.25,
            sfx: 0.5,
            voice: 0.75,
        });
        let mut out = vec![0i16; 4];
        mixer.mix_into(&mut out);
        let expected_left: f32 = 10_000.0 * (0.5 * 0.5 + 0.5 * 0.25 + 0.5 * 0.75) * 0.5;
        let expected = expected_left.round() as i16;
        assert!((out[0] as i32 - expected as i32).abs() <= 1);
        assert!((out[1] as i32 - expected as i32).abs() <= 1);
    }

    #[test]
    fn mixer_fades_linearly_and_handles_loop_wrap_and_pause() {
        let mut mixer = Mixer::new();
        let clip = Arc::new(PcmClip::from_output_samples(vec![10_000; 32 * 2]));
        assert!(mixer.start_music(clip.clone(), true, 1.0));
        mixer.fade_music(1.0, 0.0, 1);
        let mut out = vec![0i16; 64 * 2];
        mixer.mix_into(&mut out);
        assert_eq!(out[0], 10_000);
        assert!(out[20].abs() < 10_000);
        assert_eq!(*out.last().unwrap(), 0);
        assert!(!mixer.music_active());

        let mut paused = Mixer::new();
        paused.start_voice(Arc::new(PcmClip::from_output_samples(vec![100, 200])), 1.0);
        paused.set_paused(true);
        let mut out = vec![9i16; 4];
        paused.mix_into(&mut out);
        assert_eq!(out, vec![0; 4]);
        assert!(paused.voice_active());
        paused.set_paused(false);
        paused.mix_into(&mut out);
        assert_eq!(out, vec![100, 200, 0, 0]);
        assert!(!paused.voice_active());
    }

    #[test]
    fn mixer_soft_clips_summed_voices() {
        let mut mixer = Mixer::new();
        for slot in 0..4 {
            mixer.start_sfx(slot, constant_clip(30_000, 4), false, 1.0);
        }
        let mut out = vec![0i16; 4];
        mixer.mix_into(&mut out);
        assert!(out.iter().all(|&sample| sample > 30_000));
    }

    #[test]
    fn mixer_rejects_invalid_slots_and_empty_clips() {
        let mut mixer = Mixer::new();
        assert!(!mixer.start_sfx(64, constant_clip(1, 4), false, 1.0));
        assert!(!mixer.start_sfx(0, Arc::new(PcmClip::empty()), false, 1.0));
        mixer.stop_sfx(64);
        mixer.fade_sfx(64, 10);
        assert_eq!(mixer.mix_into(&mut []), 0);
    }
}
