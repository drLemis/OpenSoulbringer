//! Cutscene playback state and optional FFmpeg decode adapters.
//!
//! Phase 1.6 (`data::bink`) parses `intro.bik` metadata and defines the
//! [`VideoSource`] contract. This module provides:
//!
//! - [`CutscenePlayer`]: deterministic timeline, frame presentation events,
//!   EOF handling, and skip-on-any-input.
//! - [`FfmpegVideoSource`]: optional video adapter that decodes Bink video to
//!   raw RGBA8 through an `ffmpeg` subprocess. It fails cleanly when FFmpeg is
//!   unavailable.
//! - [`FfmpegAudioSource`]: optional adapter for the Bink audio track as
//!   interleaved signed 16-bit PCM.
//!
//! Both FFmpeg adapters resolve the executable with
//! [`resolve_ffmpeg_program`]: an explicit `OPENSOULBRINGER_FFMPEG` path, then
//! an `ffmpeg.exe` sibling beside the running executable, then `ffmpeg` on
//! `PATH`.
//!
//! Tests use stub [`CutsceneFrameSource`] implementations; full decode is
//! optional at runtime and documented in `docs/notes/audio-implementation.md`.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};

use crate::data::bink::{BinkMetadata, VideoFrame, VideoSource, read_metadata};
use crate::data::{DataError, DataResult};

use super::assets::AudioAssets;
use super::error::{AudioError, AudioResult};

/// Trait used by [`CutscenePlayer`] for video frames.
///
/// This is the existing `data::bink::VideoSource` contract under a
/// cutscene-facing name.
pub use crate::data::bink::VideoSource as CutsceneFrameSource;

/// Reason a cutscene stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutsceneEndReason {
    /// All frames and the final presentation interval finished.
    Eof,
    /// An input event skipped the movie.
    Skipped,
    /// The frame source returned an error.
    Error,
}

/// One cutscene event emitted by [`CutscenePlayer::tick`] or skip handling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutsceneEvent {
    /// Playback started, before the first frame is presented.
    Started {
        frame_count: u32,
        width: u32,
        height: u32,
        fps_num: u32,
        fps_den: u32,
    },
    /// A frame became current for presentation.
    FramePresented { index: u32, timestamp_ms: u64 },
    /// The frame source failed or returned an invalid frame.
    Error { message: String },
    /// Any-input skip happened.
    Skipped,
    /// Playback ended.
    Finished { reason: CutsceneEndReason },
}

/// Read-only cutscene state for tests, sessions, and the windowed loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutsceneSnapshot {
    /// `true` while playback has started and is not finished.
    pub active: bool,
    /// `true` after the first tick.
    pub started: bool,
    /// `true` after EOF, skip, or decode error.
    pub done: bool,
    /// `true` when input skipped playback.
    pub skipped: bool,
    /// End reason once done.
    pub end_reason: Option<CutsceneEndReason>,
    /// Timeline position in milliseconds.
    pub elapsed_ms: u64,
    /// Movie duration in milliseconds.
    pub duration_ms: u64,
    /// Total frame count from metadata.
    pub frame_count: u32,
    /// Index of the current frame, if a frame is loaded.
    pub current_frame: Option<u32>,
    /// Number of frames presented so far.
    pub frames_presented: u32,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// FPS numerator.
    pub fps_num: u32,
    /// FPS denominator.
    pub fps_den: u32,
    /// Metadata audio track count.
    pub audio_track_count: usize,
    /// Sample rate of audio track 0, if present.
    pub audio_sample_rate: Option<u16>,
    /// Channel count of audio track 0, if present.
    pub audio_channels: Option<u16>,
}

/// Deterministic cutscene player driven by millisecond ticks.
pub struct CutscenePlayer {
    metadata: BinkMetadata,
    source: Box<dyn CutsceneFrameSource>,
    started: bool,
    done: bool,
    skipped: bool,
    end_reason: Option<CutsceneEndReason>,
    elapsed_ms: u64,
    next_index: u32,
    frames_presented: u32,
    current_frame: Option<VideoFrame>,
    events: Vec<CutsceneEvent>,
}

impl CutscenePlayer {
    /// Create a player from a frame source; metadata comes from the source.
    pub fn new(source: Box<dyn CutsceneFrameSource>) -> Self {
        let metadata = source.metadata().clone();
        Self {
            metadata,
            source,
            started: false,
            done: false,
            skipped: false,
            end_reason: None,
            elapsed_ms: 0,
            next_index: 0,
            frames_presented: 0,
            current_frame: None,
            events: Vec::new(),
        }
    }

    /// Create a player from a concrete source.
    pub fn from_source<S: CutsceneFrameSource + 'static>(source: S) -> Self {
        Self::new(Box::new(source))
    }

    /// Open `intro.bik` metadata and create an FFmpeg-backed player.
    ///
    /// FFmpeg resolves through [`resolve_ffmpeg_program`] (see
    /// `docs/notes/cutscene-playability.md`). An invalid `OPENSOULBRINGER_FFMPEG`
    /// path fails here with a clear error. The FFmpeg child process starts
    /// lazily on the first frame request, so a missing `ffmpeg` on `PATH`
    /// still opens metadata; decoding then reports a clean error event.
    pub fn open_intro(path: &Path) -> AudioResult<Self> {
        let source = FfmpegVideoSource::open(path).map_err(AudioError::from_data)?;
        Ok(Self::new(Box::new(source)))
    }

    /// Open `intro.bik` from a game root folder (the folder with `data/`).
    pub fn open_intro_from_root(game_root: &Path) -> AudioResult<Self> {
        let assets = AudioAssets::new(game_root);
        let path = assets
            .intro_bik_path()
            .ok_or_else(|| AudioError::new("intro.bik was not found under the game root"))?;
        Self::open_intro(&path)
    }

    /// Return the movie metadata.
    pub fn metadata(&self) -> &BinkMetadata {
        &self.metadata
    }

    /// Frame duration in milliseconds (`1000 * fps_den / fps_num`).
    pub fn frame_duration_ms(&self) -> f64 {
        if self.metadata.fps_num == 0 {
            return 0.0;
        }
        1000.0 * f64::from(self.metadata.fps_den) / f64::from(self.metadata.fps_num)
    }

    /// Return the presentation timestamp for a frame index using this movie's
    /// frame rate.
    pub fn timestamp_ms(&self, index: u32) -> u64 {
        timestamp_for(&self.metadata, index)
    }

    /// Return the current frame, if one has been decoded.
    pub fn current_frame(&self) -> Option<&VideoFrame> {
        self.current_frame.as_ref()
    }

    /// Return the current frame's tightly packed RGBA8 pixels for presentation.
    pub fn current_frame_rgba(&self) -> Option<&[u8]> {
        self.current_frame
            .as_ref()
            .map(|frame| frame.rgba8.as_slice())
    }

    /// Return the current frame index and RGBA8 pixels together.
    pub fn current_frame_rgba_indexed(&self) -> Option<(u32, &[u8])> {
        self.current_frame
            .as_ref()
            .map(|frame| (frame.index, frame.rgba8.as_slice()))
    }

    /// Return all events recorded since construction.
    pub fn events(&self) -> &[CutsceneEvent] {
        &self.events
    }

    /// Return the state snapshot.
    pub fn snapshot(&self) -> CutsceneSnapshot {
        let track = self.metadata.audio_tracks.first();
        CutsceneSnapshot {
            active: self.started && !self.done,
            started: self.started,
            done: self.done,
            skipped: self.skipped,
            end_reason: self.end_reason,
            elapsed_ms: self.elapsed_ms,
            duration_ms: self.metadata.duration_millis,
            frame_count: self.metadata.frame_count,
            current_frame: self.current_frame.as_ref().map(|frame| frame.index),
            frames_presented: self.frames_presented,
            width: self.metadata.width,
            height: self.metadata.height,
            fps_num: self.metadata.fps_num,
            fps_den: self.metadata.fps_den,
            audio_track_count: self.metadata.audio_tracks.len(),
            audio_sample_rate: track.map(|track| track.sample_rate),
            audio_channels: track.map(|track| track.channels()),
        }
    }

    /// Return `true` when playback is finished.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Return `true` when input skipped playback.
    pub fn is_skipped(&self) -> bool {
        self.skipped
    }

    /// Advance the movie timeline by `dt_ms` and return newly emitted events.
    pub fn tick(&mut self, dt_ms: u64) -> Vec<CutsceneEvent> {
        let mut out = Vec::new();
        if self.done {
            return out;
        }
        if !self.started {
            self.started = true;
            out.push(CutsceneEvent::Started {
                frame_count: self.metadata.frame_count,
                width: self.metadata.width,
                height: self.metadata.height,
                fps_num: self.metadata.fps_num,
                fps_den: self.metadata.fps_den,
            });
        }
        self.elapsed_ms = self.elapsed_ms.saturating_add(dt_ms);

        while !self.done && self.next_index < self.metadata.frame_count {
            let due = self.timestamp_ms(self.next_index);
            if self.elapsed_ms < due {
                break;
            }
            match self.source.next_frame() {
                Ok(Some(frame)) => {
                    let expected_len = frame_rgba_len(&self.metadata);
                    if frame.index != self.next_index {
                        let message = format!(
                            "frame source returned index {}, expected {}",
                            frame.index, self.next_index
                        );
                        out.push(CutsceneEvent::Error { message });
                        self.finish(CutsceneEndReason::Error, &mut out);
                        break;
                    }
                    if frame.rgba8.len() != expected_len {
                        let message = format!(
                            "frame {} has {} RGBA bytes, expected {expected_len}",
                            frame.index,
                            frame.rgba8.len()
                        );
                        out.push(CutsceneEvent::Error { message });
                        self.finish(CutsceneEndReason::Error, &mut out);
                        break;
                    }
                    out.push(CutsceneEvent::FramePresented {
                        index: frame.index,
                        timestamp_ms: due,
                    });
                    self.current_frame = Some(frame);
                    self.frames_presented = self.frames_presented.saturating_add(1);
                    self.next_index = self.next_index.saturating_add(1);
                }
                Ok(None) => {
                    self.finish(CutsceneEndReason::Eof, &mut out);
                    break;
                }
                Err(err) => {
                    out.push(CutsceneEvent::Error {
                        message: err.message,
                    });
                    self.finish(CutsceneEndReason::Error, &mut out);
                    break;
                }
            }
        }

        if !self.done
            && self.next_index >= self.metadata.frame_count
            && self.elapsed_ms >= self.metadata.duration_millis
        {
            self.finish(CutsceneEndReason::Eof, &mut out);
        }

        self.events.extend(out.iter().cloned());
        out
    }

    /// Alias for [`CutscenePlayer::tick`] used by the engine loop.
    pub fn advance(&mut self, dt_ms: u64) -> Vec<CutsceneEvent> {
        self.tick(dt_ms)
    }

    /// Skip playback because of any input event; returns emitted events.
    pub fn skip(&mut self) -> Vec<CutsceneEvent> {
        let mut out = Vec::new();
        if self.done {
            return out;
        }
        if !self.started {
            self.started = true;
            out.push(CutsceneEvent::Started {
                frame_count: self.metadata.frame_count,
                width: self.metadata.width,
                height: self.metadata.height,
                fps_num: self.metadata.fps_num,
                fps_den: self.metadata.fps_den,
            });
        }
        self.skipped = true;
        out.push(CutsceneEvent::Skipped);
        self.finish(CutsceneEndReason::Skipped, &mut out);
        self.events.extend(out.iter().cloned());
        out
    }

    /// Handle an input event: any input skips the original intro movie.
    pub fn handle_input(&mut self, any_input: bool) -> Vec<CutsceneEvent> {
        if any_input { self.skip() } else { Vec::new() }
    }

    fn finish(&mut self, reason: CutsceneEndReason, out: &mut Vec<CutsceneEvent>) {
        if self.done {
            return;
        }
        self.done = true;
        self.end_reason = Some(reason);
        self.current_frame = None;
        out.push(CutsceneEvent::Finished { reason });
    }
}

fn frame_rgba_len(metadata: &BinkMetadata) -> usize {
    (metadata.width as usize)
        .saturating_mul(metadata.height as usize)
        .saturating_mul(4)
}

/// Convert one raw RGBA8 frame buffer into a [`VideoFrame`] and validate its
/// length against the movie metadata.
///
/// This is exposed for tests and custom decoders; [`FfmpegVideoSource`] uses it
/// for every frame read from FFmpeg stdout.
pub fn rgba_frame_from_raw(
    metadata: &BinkMetadata,
    index: u32,
    rgba8: Vec<u8>,
) -> DataResult<VideoFrame> {
    let expected = frame_rgba_len(metadata);
    if rgba8.len() != expected {
        return Err(DataError::new(
            Path::new("<raw-rgba-frame>"),
            format!(
                "frame {index} has {} RGBA bytes, expected {expected}",
                rgba8.len()
            ),
        ));
    }
    Ok(VideoFrame {
        index,
        timestamp_ms: timestamp_for(metadata, index),
        rgba8,
    })
}

/// Read one tightly packed raw RGBA frame from a stream.
///
/// Returns `Ok(None)` on clean EOF before any byte, and an `UnexpectedEof`
/// error when a frame is truncated. Short reads are accumulated across multiple
/// `Read::read` calls.
pub fn read_rgba_frame<R: Read>(
    reader: &mut R,
    frame_bytes: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut rgba = vec![0u8; frame_bytes];
    let mut filled = 0usize;
    while filled < frame_bytes {
        match reader.read(&mut rgba[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    if filled == 0 {
        return Ok(None);
    }
    if filled < frame_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            format!("got {filled} of {frame_bytes} RGBA bytes"),
        ));
    }
    Ok(Some(rgba))
}

fn timestamp_for(metadata: &BinkMetadata, index: u32) -> u64 {
    if metadata.fps_num == 0 {
        return 0;
    }
    let numerator =
        u128::from(index) * 1000 * u128::from(metadata.fps_den) + u128::from(metadata.fps_num) / 2;
    (numerator / u128::from(metadata.fps_num)) as u64
}

/// Build FFmpeg arguments for decoding video to raw RGBA8 on stdout.
pub fn ffmpeg_video_args(path: &Path) -> Vec<OsString> {
    vec![
        "-v".into(),
        "error".into(),
        "-nostdin".into(),
        "-i".into(),
        path.as_os_str().to_os_string(),
        "-map".into(),
        "0:v:0".into(),
        "-an".into(),
        "-f".into(),
        "rawvideo".into(),
        "-pix_fmt".into(),
        "rgba".into(),
        "pipe:1".into(),
    ]
}

/// Build FFmpeg arguments for decoding audio track 0 to signed 16-bit PCM on
/// stdout at 44.1 kHz stereo.
pub fn ffmpeg_audio_args(path: &Path) -> Vec<OsString> {
    vec![
        "-v".into(),
        "error".into(),
        "-nostdin".into(),
        "-i".into(),
        path.as_os_str().to_os_string(),
        "-map".into(),
        "0:a:0".into(),
        "-vn".into(),
        "-f".into(),
        "s16le".into(),
        "-acodec".into(),
        "pcm_s16le".into(),
        "-ac".into(),
        "2".into(),
        "-ar".into(),
        "44100".into(),
        "pipe:1".into(),
    ]
}

/// Environment variable that overrides the FFmpeg executable used for cutscene
/// video and audio decoding.
pub const FFMPEG_OVERRIDE_ENV: &str = "OPENSOULBRINGER_FFMPEG";

/// File name of the FFmpeg executable expected beside the running executable.
#[cfg(windows)]
pub const FFMPEG_SIBLING_FILE_NAME: &str = "ffmpeg.exe";
/// File name of the FFmpeg executable expected beside the running executable.
#[cfg(not(windows))]
pub const FFMPEG_SIBLING_FILE_NAME: &str = "ffmpeg";

/// Program name used when no override or sibling executable is present. The
/// process launcher resolves this name through `PATH`.
pub const FFMPEG_PATH_PROGRAM: &str = "ffmpeg";

/// Where the resolved FFmpeg executable came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfmpegProgramSource {
    /// `OPENSOULBRINGER_FFMPEG` environment variable.
    EnvironmentOverride,
    /// `ffmpeg.exe` (`ffmpeg` on non-Windows) beside the running executable.
    SiblingExecutable,
    /// `ffmpeg` resolved through `PATH`.
    PathLookup,
}

impl FfmpegProgramSource {
    /// Short stable label for logs, diagnostics, and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EnvironmentOverride => "environment_override",
            Self::SiblingExecutable => "sibling_executable",
            Self::PathLookup => "path_lookup",
        }
    }
}

/// FFmpeg executable selected by the deterministic discovery order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFfmpegProgram {
    program: OsString,
    source: FfmpegProgramSource,
}

impl ResolvedFfmpegProgram {
    /// Executable path or command name to pass to `std::process::Command::new`.
    pub fn program(&self) -> &OsStr {
        &self.program
    }

    /// Which discovery rule selected this program.
    pub fn source(&self) -> FfmpegProgramSource {
        self.source
    }

    /// Consume the value and return the executable path or command name.
    pub fn into_program(self) -> OsString {
        self.program
    }

    /// Human-readable description for diagnostics.
    pub fn describe(&self) -> String {
        format!(
            "{} ({})",
            Path::new(&self.program).display(),
            self.source.as_str()
        )
    }
}

/// Error returned when `OPENSOULBRINGER_FFMPEG` does not name an executable
/// file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfmpegDiscoveryError {
    /// Environment variable that supplied the invalid value.
    pub variable: &'static str,
    /// Path value taken from the environment variable.
    pub path: PathBuf,
}

impl fmt::Display for FfmpegDiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} points to '{}', but that path is missing or is not an executable file; \
             unset it or correct the path",
            self.variable,
            self.path.display()
        )
    }
}

impl std::error::Error for FfmpegDiscoveryError {}

/// Resolve the FFmpeg executable for cutscene decoding using process inputs.
///
/// Discovery order:
/// 1. `OPENSOULBRINGER_FFMPEG`, when non-empty after trimming whitespace and
///    optional surrounding double quotes. A missing or non-executable file
///    returns a clear [`FfmpegDiscoveryError`] instead of falling through.
/// 2. `ffmpeg.exe` (`ffmpeg` on non-Windows) beside the running executable.
/// 3. The `ffmpeg` command on `PATH`.
pub fn resolve_ffmpeg_program() -> Result<ResolvedFfmpegProgram, FfmpegDiscoveryError> {
    let env_override = std::env::var_os(FFMPEG_OVERRIDE_ENV);
    let current_exe = std::env::current_exe().ok();
    resolve_ffmpeg_program_with(
        env_override.as_deref(),
        current_exe.as_deref(),
        is_executable_file,
    )
}

/// Deterministic resolver with injected environment value, running executable
/// path, and executable-file predicate.
///
/// Tests use this to cover the discovery order without changing the process
/// environment or requiring a real FFmpeg binary.
pub fn resolve_ffmpeg_program_with<F>(
    env_override: Option<&OsStr>,
    current_exe: Option<&Path>,
    is_executable_file: F,
) -> Result<ResolvedFfmpegProgram, FfmpegDiscoveryError>
where
    F: Fn(&Path) -> bool,
{
    if let Some(path) = env_override.and_then(normalize_env_override) {
        if is_executable_file(&path) {
            return Ok(ResolvedFfmpegProgram {
                program: path.into_os_string(),
                source: FfmpegProgramSource::EnvironmentOverride,
            });
        }
        return Err(FfmpegDiscoveryError {
            variable: FFMPEG_OVERRIDE_ENV,
            path,
        });
    }

    if let Some(exe) = current_exe {
        if let Some(parent) = exe.parent() {
            let candidate = parent.join(FFMPEG_SIBLING_FILE_NAME);
            if is_executable_file(&candidate) {
                return Ok(ResolvedFfmpegProgram {
                    program: candidate.into_os_string(),
                    source: FfmpegProgramSource::SiblingExecutable,
                });
            }
        }
    }

    Ok(ResolvedFfmpegProgram {
        program: OsString::from(FFMPEG_PATH_PROGRAM),
        source: FfmpegProgramSource::PathLookup,
    })
}

/// Return `true` when `path` is a regular file that can be executed.
///
/// On Unix, the owner, group, or other execute bit must be set. On Windows, a
/// regular file is accepted; the process launcher reports spawn failures.
pub fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    true
}

fn normalize_env_override(value: &OsStr) -> Option<PathBuf> {
    if let Some(text) = value.to_str() {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let unquoted = if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
            &trimmed[1..trimmed.len() - 1]
        } else {
            trimmed
        };
        if unquoted.is_empty() {
            return None;
        }
        Some(PathBuf::from(unquoted))
    } else if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

/// Optional FFmpeg subprocess video source implementing [`VideoSource`].
pub struct FfmpegVideoSource {
    path: std::path::PathBuf,
    program: OsString,
    metadata: BinkMetadata,
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    next_index: u32,
}

impl FfmpegVideoSource {
    /// Open metadata for `path` after resolving the FFmpeg executable with
    /// [`resolve_ffmpeg_program`].
    ///
    /// The decoder child still starts lazily on the first frame request. When
    /// no override or sibling executable exists, discovery falls back to
    /// `ffmpeg` on `PATH` and a missing command reports a clean decode error.
    pub fn open(path: &Path) -> DataResult<Self> {
        let resolved =
            resolve_ffmpeg_program().map_err(|err| DataError::new(path, err.to_string()))?;
        Self::open_with_program(path, resolved.into_program())
    }

    /// Open metadata for `path` with an explicit FFmpeg executable.
    pub fn open_with_program(path: &Path, program: impl AsRef<OsStr>) -> DataResult<Self> {
        let metadata = read_metadata(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            program: program.as_ref().to_os_string(),
            metadata,
            child: None,
            stdout: None,
            next_index: 0,
        })
    }

    fn ensure_started(&mut self) -> DataResult<()> {
        if self.stdout.is_some() {
            return Ok(());
        }
        if self.child.is_some() {
            let (status, stderr) = self.finish_process();
            return Err(DataError::new(
                &self.path,
                format!(
                    "ffmpeg video decoder is no longer available (status {}, stderr: {})",
                    status_text(status),
                    stderr_text_or_none(&stderr)
                ),
            ));
        }
        let mut command = Command::new(&self.program);
        command
            .args(ffmpeg_video_args(&self.path))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            DataError::new(
                &self.path,
                format!(
                    "failed to start ffmpeg video decoder '{}': {err}",
                    self.program.to_string_lossy()
                ),
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            let _ = child.kill();
            let _ = child.wait();
            DataError::new(&self.path, "ffmpeg video decoder has no stdout pipe")
        })?;
        self.child = Some(child);
        self.stdout = Some(stdout);
        Ok(())
    }

    fn stop_process(&mut self) {
        self.stdout = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn kill_process_with_stderr(&mut self) -> String {
        self.stdout = None;
        let Some(mut child) = self.child.take() else {
            return String::new();
        };
        let _ = child.kill();
        let _ = child.wait();
        let mut text = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).trim().to_owned();
        }
        text
    }

    /// Wait for the decoder process to exit and collect its status/stderr.
    fn finish_process(&mut self) -> (Option<i32>, String) {
        self.stdout = None;
        let Some(mut child) = self.child.take() else {
            return (None, String::new());
        };
        let status = child.wait().ok().and_then(|status| status.code());
        let mut text = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).trim().to_owned();
        }
        (status, text)
    }

    /// Decode a specific frame by seeking (killing and restarting FFmpeg if
    /// needed) and skipping earlier frames, then return that frame.
    pub fn frame_at(&mut self, frame_index: u32) -> DataResult<VideoFrame> {
        self.seek(frame_index)?;
        match self.next_frame()? {
            Some(frame) => Ok(frame),
            None => Err(DataError::new(
                &self.path,
                format!("ffmpeg video ended before frame {frame_index}"),
            )),
        }
    }

    /// Return the number of frames expected from Bink metadata.
    pub fn frame_count(&self) -> u32 {
        self.metadata.frame_count
    }
}

impl VideoSource for FfmpegVideoSource {
    fn metadata(&self) -> &BinkMetadata {
        &self.metadata
    }

    fn next_frame(&mut self) -> DataResult<Option<VideoFrame>> {
        if self.next_index >= self.metadata.frame_count {
            return Ok(None);
        }
        self.ensure_started()?;
        let frame_bytes = frame_rgba_len(&self.metadata);
        let mut rgba = vec![0u8; frame_bytes];
        let (filled, read_error) = {
            let stdout = self.stdout.as_mut().ok_or_else(|| {
                DataError::new(&self.path, "ffmpeg video stdout is not available")
            })?;
            let mut filled = 0usize;
            let mut read_error = None;
            while filled < frame_bytes {
                match stdout.read(&mut rgba[filled..]) {
                    Ok(0) => break,
                    Ok(count) => filled += count,
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(err) => {
                        read_error = Some(err);
                        break;
                    }
                }
            }
            (filled, read_error)
        };
        if let Some(err) = read_error {
            let stderr = self.kill_process_with_stderr();
            return Err(DataError::new(
                &self.path,
                format!(
                    "failed to read ffmpeg video frame {}: {err}{}",
                    self.next_index,
                    stderr_suffix(&stderr)
                ),
            ));
        }
        if filled == 0 {
            let (status, stderr) = self.finish_process();
            return Err(DataError::new(
                &self.path,
                format!(
                    "ffmpeg video decoder ended unexpectedly at frame {} of {} (status {}){}",
                    self.next_index,
                    self.metadata.frame_count,
                    status_text(status),
                    stderr_suffix(&stderr)
                ),
            ));
        }
        if filled < frame_bytes {
            let stderr = self.kill_process_with_stderr();
            return Err(DataError::new(
                &self.path,
                format!(
                    "truncated ffmpeg video frame {}: got {filled} of {frame_bytes} RGBA bytes{}",
                    self.next_index,
                    stderr_suffix(&stderr)
                ),
            ));
        }
        let index = self.next_index;
        let frame = rgba_frame_from_raw(&self.metadata, index, rgba)?;
        self.next_index = self.next_index.saturating_add(1);
        Ok(Some(frame))
    }

    fn seek(&mut self, frame_index: u32) -> DataResult<()> {
        if frame_index >= self.metadata.frame_count {
            return Err(DataError::new(
                &self.path,
                format!(
                    "frame index {frame_index} is outside 0..{}",
                    self.metadata.frame_count
                ),
            ));
        }
        self.stop_process();
        self.next_index = 0;
        while self.next_index < frame_index {
            match self.next_frame()? {
                Some(_) => {}
                None => {
                    return Err(DataError::new(
                        &self.path,
                        format!("ffmpeg video ended before frame {frame_index}"),
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Drop for FfmpegVideoSource {
    fn drop(&mut self) {
        self.stop_process();
    }
}

fn status_text(status: Option<i32>) -> String {
    match status {
        Some(code) => format!("exit code {code}"),
        None => "unknown status".to_owned(),
    }
}

fn stderr_text_or_none(stderr: &str) -> &str {
    if stderr.is_empty() { "none" } else { stderr }
}

fn stderr_suffix(stderr: &str) -> String {
    if stderr.is_empty() {
        String::new()
    } else {
        format!(": {stderr}")
    }
}

/// Optional FFmpeg subprocess audio source for a Bink movie audio track.
pub struct FfmpegAudioSource {
    path: std::path::PathBuf,
    child: Option<Child>,
    stdout: Option<ChildStdout>,
    sample_rate: u32,
    channels: u16,
}

/// Readable PCM stream used as a cutscene audio track.
///
/// Implementations return interleaved signed 16-bit samples for the source's
/// own sample rate and channel count. An empty vector means EOF. The real
/// backend resamples and buffers the stream on a worker thread; tests inject
/// deterministic stub sources without spawning FFmpeg.
pub trait CutsceneAudioSource: Send {
    /// Source sample rate in Hz.
    fn sample_rate(&self) -> u32;
    /// Source channel count (mono or stereo).
    fn channels(&self) -> u16;
    /// Read up to `max_frames` interleaved frames of PCM16 samples.
    fn read_samples(&mut self, max_frames: usize) -> DataResult<Vec<i16>>;
    /// Decode and discard `frames` source frames to resume at an offset.
    fn skip_frames(&mut self, mut frames: u64) -> DataResult<()> {
        let channels = usize::from(self.channels().max(1));
        while frames > 0 {
            let request = frames.min(4096) as usize;
            let chunk = self.read_samples(request)?;
            if chunk.is_empty() {
                break;
            }
            let got = (chunk.len() / channels) as u64;
            if got == 0 {
                break;
            }
            frames = frames.saturating_sub(got);
        }
        Ok(())
    }
}

/// Request metadata for starting cutscene audio playback on a backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutsceneAudioStartRequest {
    /// Source movie path used to reopen the decoder after focus loss.
    pub path: Option<PathBuf>,
    /// Decoded PCM sample rate in Hz.
    pub sample_rate: u32,
    /// Decoded PCM channel count.
    pub channels: u16,
    /// Timeline offset in milliseconds to skip before mixing.
    pub start_offset_ms: u64,
}

/// Reason cutscene audio stopped on a backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutsceneAudioStopReason {
    /// Any-input skip ended the cutscene.
    Skipped,
    /// Playback reached the end of the movie.
    Finished,
    /// The frame source failed.
    Error,
    /// The window lost focus and cutscene audio was suspended.
    FocusLost,
    /// Another cutscene replaced the active one.
    Replaced,
    /// Cutscene state was cleared or the app is shutting down.
    Shutdown,
}

impl CutsceneAudioStopReason {
    /// Short stable label for diagnostics and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skipped => "skipped",
            Self::Finished => "finished",
            Self::Error => "error",
            Self::FocusLost => "focus_lost",
            Self::Replaced => "replaced",
            Self::Shutdown => "shutdown",
        }
    }
}

impl FfmpegAudioSource {
    /// Start decoding audio track 0 of `path` after resolving the FFmpeg
    /// executable with [`resolve_ffmpeg_program`].
    pub fn open(path: &Path) -> DataResult<Self> {
        let resolved =
            resolve_ffmpeg_program().map_err(|err| DataError::new(path, err.to_string()))?;
        Self::open_with_program(path, resolved.into_program())
    }

    /// Start decoding audio track 0 with an explicit FFmpeg executable.
    pub fn open_with_program(path: &Path, program: impl AsRef<OsStr>) -> DataResult<Self> {
        let metadata = read_metadata(path)?;
        let track = metadata
            .audio_tracks
            .first()
            .ok_or_else(|| DataError::new(path, "Bink movie has no audio track to decode"))?;
        if track.sample_rate == 0 {
            return Err(DataError::new(path, "Bink audio track has sample rate 0"));
        }
        let program = program.as_ref().to_os_string();
        let mut command = Command::new(&program);
        command
            .args(ffmpeg_audio_args(path))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            DataError::new(
                path,
                format!(
                    "failed to start ffmpeg audio decoder '{}': {err}",
                    program.to_string_lossy()
                ),
            )
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            let _ = child.kill();
            let _ = child.wait();
            DataError::new(path, "ffmpeg audio decoder has no stdout pipe")
        })?;
        Ok(Self {
            path: path.to_path_buf(),
            child: Some(child),
            stdout: Some(stdout),
            sample_rate: 44_100,
            channels: 2,
        })
    }

    /// Output sample rate of the decoded PCM stream.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Output channel count of the decoded PCM stream.
    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Read up to `max_frames` stereo frames as interleaved signed 16-bit
    /// samples. Returns an empty vector at EOF. A decoder exit error or a
    /// failed read returns a clear `DataError` with FFmpeg stderr.
    pub fn read_samples(&mut self, max_frames: usize) -> DataResult<Vec<i16>> {
        let max_bytes = max_frames
            .saturating_mul(usize::from(self.channels))
            .saturating_mul(2);
        if max_bytes == 0 {
            return Ok(Vec::new());
        }
        if self.child.is_none() {
            return Ok(Vec::new());
        }
        let mut bytes = vec![0u8; max_bytes];
        let (filled, read_error) = {
            let stdout = self.stdout.as_mut().ok_or_else(|| {
                DataError::new(&self.path, "ffmpeg audio stdout is not available")
            })?;
            let mut filled = 0usize;
            let mut read_error = None;
            while filled < max_bytes {
                match stdout.read(&mut bytes[filled..]) {
                    Ok(0) => break,
                    Ok(count) => filled += count,
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(err) => {
                        read_error = Some(err);
                        break;
                    }
                }
            }
            (filled, read_error)
        };
        if let Some(err) = read_error {
            let stderr = self.kill_process_with_stderr();
            return Err(DataError::new(
                &self.path,
                format!(
                    "failed to read ffmpeg audio PCM: {err}{}",
                    stderr_suffix(&stderr)
                ),
            ));
        }
        if filled == 0 {
            let (status, stderr) = self.finish_process();
            if let Some(code) = status {
                if code != 0 {
                    return Err(DataError::new(
                        &self.path,
                        format!(
                            "ffmpeg audio decoder exited with status {code}{}",
                            stderr_suffix(&stderr)
                        ),
                    ));
                }
            }
            return Ok(Vec::new());
        }
        if filled % 2 != 0 {
            let stderr = self.kill_process_with_stderr();
            return Err(DataError::new(
                &self.path,
                format!(
                    "ffmpeg audio PCM returned an odd byte count ({filled}){}",
                    stderr_suffix(&stderr)
                ),
            ));
        }
        let mut samples = Vec::with_capacity(filled / 2);
        for pair in bytes[..filled].chunks_exact(2) {
            samples.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        Ok(samples)
    }

    fn kill_process_with_stderr(&mut self) -> String {
        self.stdout = None;
        let Some(mut child) = self.child.take() else {
            return String::new();
        };
        let _ = child.kill();
        let _ = child.wait();
        let mut text = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).trim().to_owned();
        }
        text
    }

    fn finish_process(&mut self) -> (Option<i32>, String) {
        self.stdout = None;
        let Some(mut child) = self.child.take() else {
            return (None, String::new());
        };
        let status = child.wait().ok().and_then(|status| status.code());
        let mut text = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            let mut bytes = Vec::new();
            let _ = stderr.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).trim().to_owned();
        }
        (status, text)
    }
}

impl Drop for FfmpegAudioSource {
    fn drop(&mut self) {
        self.stdout = None;
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl CutsceneAudioSource for FfmpegAudioSource {
    fn sample_rate(&self) -> u32 {
        FfmpegAudioSource::sample_rate(self)
    }

    fn channels(&self) -> u16 {
        FfmpegAudioSource::channels(self)
    }

    fn read_samples(&mut self, max_frames: usize) -> DataResult<Vec<i16>> {
        FfmpegAudioSource::read_samples(self, max_frames)
    }
}
