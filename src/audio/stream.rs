//! Streaming PCM queue and linear resampler for cutscene audio.
//!
//! The decoder worker thread resamples decoded PCM16 to the backend output
//! format and pushes stereo frames into a bounded [`PcmStreamQueue`]. The
//! mixer consumes one frame per output frame using an absolute frame index, so
//! late decoder data after an underrun is dropped instead of shifting audio
//! out of sync with the cutscene clock.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use super::mixer::OUTPUT_SAMPLE_RATE;

/// Result of reading one cutscene audio frame from a stream queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamRead {
    /// One stereo frame in output order.
    Frame(i16, i16),
    /// The queue is temporarily empty before EOF.
    Underrun,
    /// EOF was reached and all queued frames were consumed.
    Eof,
}

/// Streaming converter from arbitrary PCM16 input to 32 kHz stereo output.
#[derive(Debug, Clone)]
pub struct StreamingResampler {
    sample_rate: u32,
    channels: usize,
    pending: VecDeque<[i16; 2]>,
    position: f64,
}

impl StreamingResampler {
    /// Create a resampler for interleaved PCM16 at `sample_rate` and
    /// `channels`. Invalid rates/channels are clamped to safe values.
    pub fn new(sample_rate: u32, channels: u16) -> Self {
        Self {
            sample_rate: sample_rate.max(1),
            channels: usize::from(channels.max(1)),
            pending: VecDeque::new(),
            position: 0.0,
        }
    }

    /// Return the input sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Return the input channel count.
    pub fn channels(&self) -> u16 {
        self.channels.min(u16::MAX as usize) as u16
    }

    fn step(&self) -> f64 {
        f64::from(self.sample_rate) / f64::from(OUTPUT_SAMPLE_RATE)
    }

    /// Feed one interleaved input chunk and append output-rate stereo samples.
    pub fn push_samples(&mut self, samples: &[i16], out: &mut Vec<i16>) {
        if samples.is_empty() {
            return;
        }
        for frame in samples.chunks_exact(self.channels) {
            let left = frame[0];
            let right = if self.channels > 1 {
                frame[1]
            } else {
                frame[0]
            };
            self.pending.push_back([left, right]);
        }
        self.produce(out);
    }

    /// Flush the last pending source frame at EOF.
    pub fn flush(&mut self, out: &mut Vec<i16>) {
        if self.pending.is_empty() {
            return;
        }
        let base = self.position.floor().max(0.0) as usize;
        if let Some(&[left, right]) = self.pending.get(base.min(self.pending.len() - 1)) {
            out.push(left);
            out.push(right);
        }
        self.pending.clear();
        self.position = 0.0;
    }

    fn produce(&mut self, out: &mut Vec<i16>) {
        let step = self.step();
        loop {
            let length = self.pending.len();
            if length < 2 {
                break;
            }
            let max_position = (length - 2) as f64;
            if self.position > max_position + 1.0e-9 {
                break;
            }
            let base = self.position.floor().max(0.0) as usize;
            if base + 1 >= length {
                break;
            }
            let frac = (self.position - base as f64).clamp(0.0, 1.0) as f32;
            let a = self.pending[base];
            let b = self.pending[base + 1];
            let left = a[0] as f32 + (b[0] as f32 - a[0] as f32) * frac;
            let right = a[1] as f32 + (b[1] as f32 - a[1] as f32) * frac;
            out.push(left.round().clamp(-32768.0, 32767.0) as i16);
            out.push(right.round().clamp(-32768.0, 32767.0) as i16);

            self.position += step;
            let drop = self.position.floor().max(0.0) as usize;
            if drop > 0 {
                let drop = drop.min(self.pending.len());
                self.pending.drain(0..drop);
                self.position -= drop as f64;
                if self.position < 0.0 {
                    self.position = 0.0;
                }
            }
        }
    }
}

#[derive(Debug)]
struct QueueState {
    samples: VecDeque<i16>,
    base_frame: u64,
    written_frames: u64,
    capacity_frames: usize,
    eof: bool,
    stopped: bool,
    error: Option<String>,
    underruns: u64,
    late_frames_dropped: u64,
}

/// Bounded queue of output-rate stereo frames shared by decoder and mixer.
#[derive(Debug)]
pub struct PcmStreamQueue {
    state: Mutex<QueueState>,
    space: Condvar,
}

impl PcmStreamQueue {
    /// Create an empty queue holding at most `capacity_frames` stereo frames.
    pub fn new(capacity_frames: usize) -> Self {
        Self {
            state: Mutex::new(QueueState {
                samples: VecDeque::new(),
                base_frame: 0,
                written_frames: 0,
                capacity_frames: capacity_frames.max(1),
                eof: false,
                stopped: false,
                error: None,
                underruns: 0,
                late_frames_dropped: 0,
            }),
            space: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Push interleaved stereo samples, waiting for queue space with a short
    /// timeout while checking `stop`. Returns `false` when stopped.
    pub fn push_stereo(&self, samples: &[i16], stop: &AtomicBool) -> bool {
        let frames = samples.len() / 2;
        if frames == 0 {
            return true;
        }
        let mut state = self.lock();
        while !state.stopped
            && !stop.load(Ordering::Relaxed)
            && state.samples.len() / 2 >= state.capacity_frames
        {
            let (guard, _) = self
                .space
                .wait_timeout(state, Duration::from_millis(2))
                .unwrap_or_else(|poison| poison.into_inner());
            state = guard;
        }
        if state.stopped || stop.load(Ordering::Relaxed) {
            return false;
        }
        state
            .samples
            .extend(samples.iter().copied().take(frames * 2));
        state.written_frames = state.written_frames.saturating_add(frames as u64);
        self.space.notify_all();
        true
    }

    /// Read the frame at absolute output index `desired_frame`.
    pub fn pop_for_frame(&self, desired_frame: u64) -> StreamRead {
        let mut state = self.lock();
        if state.base_frame < desired_frame {
            let available = state.samples.len() / 2;
            let late = (desired_frame - state.base_frame).min(available as u64) as usize;
            if late > 0 {
                state.samples.drain(..late * 2);
                state.base_frame = state.base_frame.saturating_add(late as u64);
                state.late_frames_dropped = state.late_frames_dropped.saturating_add(late as u64);
                self.space.notify_all();
            }
        }
        if state.samples.len() >= 2 {
            let left = state.samples.pop_front().unwrap_or(0);
            let right = state.samples.pop_front().unwrap_or(0);
            state.base_frame = state.base_frame.saturating_add(1);
            self.space.notify_all();
            return StreamRead::Frame(left, right);
        }
        if state.stopped || state.eof {
            return StreamRead::Eof;
        }
        state.underruns = state.underruns.saturating_add(1);
        StreamRead::Underrun
    }

    /// Mark clean EOF after all decoded frames were pushed.
    pub fn finish(&self) {
        let mut state = self.lock();
        state.eof = true;
        self.space.notify_all();
    }

    /// Record a decoder error and mark EOF.
    pub fn set_error(&self, message: String) {
        let mut state = self.lock();
        state.error = Some(message);
        state.eof = true;
        self.space.notify_all();
    }

    /// Stop accepting or returning frames and unblock a waiting producer.
    pub fn stop(&self) {
        let mut state = self.lock();
        state.stopped = true;
        state.eof = true;
        state.samples.clear();
        self.space.notify_all();
    }

    /// Return the first recorded decoder error, if any.
    pub fn take_error(&self) -> Option<String> {
        self.lock().error.take()
    }

    /// Number of frames currently buffered.
    pub fn queued_frames(&self) -> usize {
        self.lock().samples.len() / 2
    }

    /// Number of output frames written by the producer.
    pub fn written_frames(&self) -> u64 {
        self.lock().written_frames
    }

    /// Number of underrun output ticks observed by the mixer.
    pub fn underruns(&self) -> u64 {
        self.lock().underruns
    }

    /// Number of late source frames dropped to preserve timeline sync.
    pub fn late_frames_dropped(&self) -> u64 {
        self.lock().late_frames_dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streaming_resampler_keeps_stereo_and_output_rate_length() {
        let mut resampler = StreamingResampler::new(44_100, 2);
        let mut out = Vec::new();
        for _ in 0..10 {
            let chunk: Vec<i16> = (0..441).flat_map(|i| [i as i16, -(i as i16)]).collect();
            resampler.push_samples(&chunk, &mut out);
        }
        resampler.flush(&mut out);
        let frames = out.len() / 2;
        assert!(
            (3150..=3250).contains(&frames),
            "expected about 3200 output frames, got {frames}"
        );
        assert!(out.iter().any(|&sample| sample != 0));
    }

    #[test]
    fn streaming_resampler_duplicates_mono_to_stereo() {
        let mut resampler = StreamingResampler::new(32_000, 1);
        let mut out = Vec::new();
        resampler.push_samples(&[100, 200, 300, 400], &mut out);
        resampler.flush(&mut out);
        assert_eq!(out, vec![100, 100, 200, 200, 300, 300, 400, 400]);
    }

    #[test]
    fn stream_queue_returns_frames_then_eof_and_drops_late_data() {
        let queue = PcmStreamQueue::new(16);
        let stop = AtomicBool::new(false);
        assert!(queue.push_stereo(&[1, 2, 3, 4], &stop));
        queue.finish();
        assert_eq!(queue.pop_for_frame(0), StreamRead::Frame(1, 2));
        assert_eq!(queue.pop_for_frame(1), StreamRead::Frame(3, 4));
        assert_eq!(queue.pop_for_frame(2), StreamRead::Eof);

        let late = PcmStreamQueue::new(16);
        assert!(late.push_stereo(&[10, 10, 20, 20], &stop));
        late.finish();
        // Output index 1 drops frame 0 and returns frame 1.
        assert_eq!(late.pop_for_frame(1), StreamRead::Frame(20, 20));
        assert_eq!(late.late_frames_dropped(), 1);

        let underrun = PcmStreamQueue::new(4);
        assert_eq!(underrun.pop_for_frame(0), StreamRead::Underrun);
        assert_eq!(underrun.underruns(), 1);
        assert!(underrun.push_stereo(&[5, 6, 7, 8], &stop));
        // The late frame at output index 0 is dropped for output index 1.
        assert_eq!(underrun.pop_for_frame(1), StreamRead::Frame(7, 8));
    }
}
