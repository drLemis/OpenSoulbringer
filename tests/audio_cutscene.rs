use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::audio::*;
use opensoulbringer::data::bink::BinkAudioTrack;
use opensoulbringer::data::bink::{BinkMetadata, VideoFrame, VideoSource, read_metadata};
use opensoulbringer::data::{DataError, DataResult};

fn synthetic_metadata(width: u32, height: u32, frame_count: u32) -> BinkMetadata {
    let duration_millis = ((u128::from(frame_count) * 1000 + 12) / 25) as u64;
    BinkMetadata {
        revision: b'h',
        stored_file_size: 0,
        file_size: 0,
        frame_count,
        frame_count_repeat: frame_count,
        largest_frame_size: 0,
        width,
        height,
        fps_num: 25,
        fps_den: 1,
        video_flags: 0,
        revision_k_field: None,
        audio_tracks: vec![BinkAudioTrack {
            max_decoded_size: 4096,
            sample_rate: 44_100,
            flags: 0xe000,
            track_id: 0,
        }],
        index_offset: 0,
        index_entry_count: frame_count + 1,
        first_frame_offset: 0,
        keyframe_count: 1,
        duration_millis,
    }
}

fn timestamp_ms(metadata: &BinkMetadata, index: u32) -> u64 {
    let numerator =
        u128::from(index) * 1000 * u128::from(metadata.fps_den) + u128::from(metadata.fps_num) / 2;
    (numerator / u128::from(metadata.fps_num)) as u64
}

struct StubSource {
    metadata: BinkMetadata,
    next: usize,
    available: usize,
    fail_at: Option<usize>,
    bad_len_at: Option<usize>,
    wrong_index_at: Option<usize>,
    seek_calls: Vec<u32>,
}

impl StubSource {
    fn new(metadata: BinkMetadata) -> Self {
        let total = metadata.frame_count as usize;
        Self {
            metadata,
            next: 0,
            available: total,
            fail_at: None,
            bad_len_at: None,
            wrong_index_at: None,
            seek_calls: Vec::new(),
        }
    }

    fn with_available(mut self, available: usize) -> Self {
        self.available = available;
        self
    }

    fn failing_at(mut self, index: usize) -> Self {
        self.fail_at = Some(index);
        self
    }

    fn with_bad_len_at(mut self, index: usize) -> Self {
        self.bad_len_at = Some(index);
        self
    }

    fn with_wrong_index_at(mut self, index: usize) -> Self {
        self.wrong_index_at = Some(index);
        self
    }
}

impl VideoSource for StubSource {
    fn metadata(&self) -> &BinkMetadata {
        &self.metadata
    }

    fn next_frame(&mut self) -> DataResult<Option<VideoFrame>> {
        let index = self.next;
        if self.fail_at == Some(index) {
            return Err(DataError::new(
                PathBuf::from("stub.bik"),
                format!("decode failed at frame {index}"),
            ));
        }
        if index >= self.available || index >= self.metadata.frame_count as usize {
            return Ok(None);
        }
        let frame_bytes = (self.metadata.width as usize) * (self.metadata.height as usize) * 4;
        let mut rgba8 = vec![(index % 251) as u8; frame_bytes];
        if self.bad_len_at == Some(index) {
            rgba8.truncate(frame_bytes.saturating_sub(1));
        }
        let reported_index = if self.wrong_index_at == Some(index) {
            index as u32 + 1
        } else {
            index as u32
        };
        self.next += 1;
        Ok(Some(VideoFrame {
            index: reported_index,
            timestamp_ms: timestamp_ms(&self.metadata, index as u32),
            rgba8,
        }))
    }

    fn seek(&mut self, frame_index: u32) -> DataResult<()> {
        self.seek_calls.push(frame_index);
        self.next = frame_index as usize;
        Ok(())
    }
}

fn synthetic_bink_bytes() -> Vec<u8> {
    let frame_count = 3u32;
    let width = 4u32;
    let height = 4u32;
    let frame_size = 16usize;
    let audio_tracks = 1usize;
    let index_offset = 44 + 12 * audio_tracks;
    let index_entries = (frame_count as usize + 1) * 4;
    let data_start = index_offset + index_entries;
    let file_size = data_start + frame_count as usize * frame_size;
    let mut bytes = vec![0u8; file_size];

    bytes[0..4].copy_from_slice(b"BIKh");
    put_u32(&mut bytes, 4, (file_size - 8) as u32);
    put_u32(&mut bytes, 8, frame_count);
    put_u32(&mut bytes, 12, frame_size as u32);
    put_u32(&mut bytes, 16, frame_count);
    put_u32(&mut bytes, 20, width);
    put_u32(&mut bytes, 24, height);
    put_u32(&mut bytes, 28, 25);
    put_u32(&mut bytes, 32, 1);
    put_u32(&mut bytes, 36, 0);
    put_u32(&mut bytes, 40, audio_tracks as u32);

    let mut cursor = 44;
    put_u32(&mut bytes, cursor, 4096);
    cursor += 4;
    bytes[cursor..cursor + 2].copy_from_slice(&44_100u16.to_le_bytes());
    bytes[cursor + 2..cursor + 4].copy_from_slice(&0xe000u16.to_le_bytes());
    cursor += 4;
    put_u32(&mut bytes, cursor, 0);
    cursor += 4;
    assert_eq!(cursor, index_offset);

    for index in 0..frame_count as usize {
        let offset = data_start + index * frame_size;
        let raw = offset as u32 | u32::from(index == 0);
        put_u32(&mut bytes, cursor, raw);
        cursor += 4;
    }
    put_u32(&mut bytes, cursor, file_size as u32);
    cursor += 4;
    assert_eq!(cursor, data_start);
    bytes
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-cutscene-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn audio_cutscene_snapshot_metadata_timing_and_eof() {
    let metadata = synthetic_metadata(4, 4, 3);
    let mut player = CutscenePlayer::from_source(StubSource::new(metadata));
    assert_eq!(player.frame_duration_ms(), 40.0);
    assert_eq!(player.timestamp_ms(0), 0);
    assert_eq!(player.timestamp_ms(1), 40);
    assert_eq!(player.timestamp_ms(2), 80);
    assert_eq!(player.timestamp_ms(3), 120);
    assert_eq!(player.metadata().frame_count, 3);

    let snapshot = player.snapshot();
    assert!(!snapshot.active);
    assert!(!snapshot.started);
    assert!(!snapshot.done);
    assert!(!snapshot.skipped);
    assert_eq!(snapshot.end_reason, None);
    assert_eq!(snapshot.frame_count, 3);
    assert_eq!(snapshot.current_frame, None);
    assert_eq!(snapshot.frames_presented, 0);
    assert_eq!((snapshot.width, snapshot.height), (4, 4));
    assert_eq!((snapshot.fps_num, snapshot.fps_den), (25, 1));
    assert_eq!(snapshot.audio_track_count, 1);
    assert_eq!(snapshot.audio_sample_rate, Some(44_100));
    assert_eq!(snapshot.audio_channels, Some(2));
    assert_eq!(snapshot.duration_ms, 120);

    let events = player.tick(0);
    assert_eq!(
        events,
        vec![
            CutsceneEvent::Started {
                frame_count: 3,
                width: 4,
                height: 4,
                fps_num: 25,
                fps_den: 1,
            },
            CutsceneEvent::FramePresented {
                index: 0,
                timestamp_ms: 0,
            },
        ]
    );
    assert_eq!(player.current_frame().expect("frame 0").rgba8.len(), 64);
    let snapshot = player.snapshot();
    assert!(snapshot.active);
    assert!(snapshot.started);
    assert!(!snapshot.done);
    assert_eq!(snapshot.current_frame, Some(0));
    assert_eq!(snapshot.frames_presented, 1);

    assert!(player.tick(39).is_empty());
    assert_eq!(
        player.tick(1),
        vec![CutsceneEvent::FramePresented {
            index: 1,
            timestamp_ms: 40,
        }]
    );
    assert_eq!(
        player.tick(40),
        vec![CutsceneEvent::FramePresented {
            index: 2,
            timestamp_ms: 80,
        }]
    );
    assert_eq!(player.snapshot().frames_presented, 3);
    assert!(player.tick(39).is_empty());
    assert!(!player.is_done());
    assert_eq!(
        player.tick(1),
        vec![CutsceneEvent::Finished {
            reason: CutsceneEndReason::Eof,
        }]
    );
    let snapshot = player.snapshot();
    assert!(!snapshot.active);
    assert!(snapshot.done);
    assert_eq!(snapshot.end_reason, Some(CutsceneEndReason::Eof));
    assert_eq!(snapshot.current_frame, None);
    assert_eq!(snapshot.frames_presented, 3);
    assert!(player.current_frame().is_none());
    assert!(player.tick(1_000).is_empty());
    assert_eq!(player.events().len(), 5);
}

#[test]
fn audio_cutscene_large_tick_presents_all_due_frames() {
    let metadata = synthetic_metadata(4, 4, 3);
    let mut player = CutscenePlayer::from_source(StubSource::new(metadata));
    let events = player.advance(80);
    assert_eq!(events.len(), 4);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert_eq!(
        events[3],
        CutsceneEvent::FramePresented {
            index: 2,
            timestamp_ms: 80,
        }
    );
    assert!(!player.is_done());
    assert_eq!(
        player.advance(40),
        vec![CutsceneEvent::Finished {
            reason: CutsceneEndReason::Eof,
        }]
    );
    assert!(player.is_done());
    assert_eq!(player.events().len(), 5);
}

#[test]
fn audio_cutscene_skip_on_any_input_and_idempotent_end() {
    let metadata = synthetic_metadata(4, 4, 3);
    let mut player = CutscenePlayer::from_source(StubSource::new(metadata));
    player.tick(0);
    assert!(player.handle_input(false).is_empty());
    let events = player.handle_input(true);
    assert_eq!(
        events,
        vec![
            CutsceneEvent::Skipped,
            CutsceneEvent::Finished {
                reason: CutsceneEndReason::Skipped,
            },
        ]
    );
    let snapshot = player.snapshot();
    assert!(snapshot.done);
    assert!(snapshot.skipped);
    assert!(!snapshot.active);
    assert_eq!(snapshot.end_reason, Some(CutsceneEndReason::Skipped));
    assert_eq!(snapshot.current_frame, None);
    assert!(player.is_skipped());
    assert!(player.tick(100).is_empty());
    assert!(player.handle_input(true).is_empty());
    assert!(player.skip().is_empty());

    // Skipping before the first tick records the started event too.
    let metadata = synthetic_metadata(4, 4, 3);
    let mut fresh = CutscenePlayer::from_source(StubSource::new(metadata));
    let events = fresh.skip();
    assert_eq!(events.len(), 3);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert_eq!(events[1], CutsceneEvent::Skipped);
    assert_eq!(
        events[2],
        CutsceneEvent::Finished {
            reason: CutsceneEndReason::Skipped,
        }
    );
    assert!(fresh.snapshot().done);
}

#[test]
fn audio_cutscene_handles_early_eof_and_decode_errors_cleanly() {
    let metadata = synthetic_metadata(4, 4, 3);
    let mut early = CutscenePlayer::from_source(StubSource::new(metadata).with_available(1));
    early.tick(0);
    let events = early.tick(40);
    assert_eq!(
        events,
        vec![CutsceneEvent::Finished {
            reason: CutsceneEndReason::Eof,
        }]
    );
    assert_eq!(early.snapshot().frames_presented, 1);
    assert!(early.is_done());

    let metadata = synthetic_metadata(4, 4, 3);
    let mut failed = CutscenePlayer::from_source(StubSource::new(metadata).failing_at(1));
    failed.tick(0);
    let events = failed.tick(40);
    assert_eq!(events.len(), 2);
    assert!(matches!(
        &events[0],
        CutsceneEvent::Error { message } if message.contains("decode failed at frame 1")
    ));
    assert_eq!(
        events[1],
        CutsceneEvent::Finished {
            reason: CutsceneEndReason::Error,
        }
    );
    let snapshot = failed.snapshot();
    assert!(snapshot.done);
    assert_eq!(snapshot.end_reason, Some(CutsceneEndReason::Error));
    assert!(failed.tick(40).is_empty());

    let metadata = synthetic_metadata(4, 4, 3);
    let mut bad_len = CutscenePlayer::from_source(StubSource::new(metadata).with_bad_len_at(1));
    bad_len.tick(0);
    let events = bad_len.tick(40);
    assert!(matches!(
        &events[0],
        CutsceneEvent::Error { message } if message.contains("RGBA bytes")
    ));
    assert_eq!(
        events[1],
        CutsceneEvent::Finished {
            reason: CutsceneEndReason::Error
        }
    );

    let metadata = synthetic_metadata(4, 4, 3);
    let mut wrong_index =
        CutscenePlayer::from_source(StubSource::new(metadata).with_wrong_index_at(1));
    wrong_index.tick(0);
    let events = wrong_index.tick(40);
    assert!(matches!(
        &events[0],
        CutsceneEvent::Error { message } if message.contains("returned index 2, expected 1")
    ));
    assert_eq!(
        events[1],
        CutsceneEvent::Finished {
            reason: CutsceneEndReason::Error
        }
    );
}

#[test]
fn audio_engine_ticks_cutscene_timeline_and_skip() {
    let mut engine = AudioEngine::new(AudioEngineConfig::default());
    let metadata = synthetic_metadata(4, 4, 3);
    engine.start_cutscene_source(StubSource::new(metadata));
    assert!(engine.snapshot().cutscene.is_some());
    assert_eq!(engine.current_cutscene_frame(), None);

    engine.advance(0);
    assert_eq!(engine.clock_ms(), 0);
    let cutscene_events: Vec<CutsceneEvent> = engine
        .events()
        .iter()
        .filter_map(|event| match &event.kind {
            AudioEventKind::Cutscene(inner) => Some(inner.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(cutscene_events.len(), 2);
    assert!(matches!(cutscene_events[0], CutsceneEvent::Started { .. }));
    assert_eq!(
        cutscene_events[1],
        CutsceneEvent::FramePresented {
            index: 0,
            timestamp_ms: 0,
        }
    );
    let snapshot = engine.snapshot();
    let cutscene = snapshot.cutscene.expect("cutscene snapshot");
    assert!(cutscene.active);
    assert_eq!(cutscene.current_frame, Some(0));
    assert_eq!(
        engine.current_cutscene_frame().expect("frame").rgba8.len(),
        64
    );

    engine.advance(40);
    assert_eq!(engine.clock_ms(), 40);
    assert_eq!(
        engine.snapshot().cutscene.expect("cutscene").current_frame,
        Some(1)
    );
    let skipped = engine.skip_cutscene();
    assert_eq!(
        skipped,
        vec![
            CutsceneEvent::Skipped,
            CutsceneEvent::Finished {
                reason: CutsceneEndReason::Skipped,
            },
        ]
    );
    let snapshot = engine.snapshot();
    let cutscene = snapshot.cutscene.expect("cutscene snapshot");
    assert!(cutscene.done);
    assert!(cutscene.skipped);
    assert!(!cutscene.active);
    assert!(engine.current_cutscene_frame().is_none());
    let event_count = engine.events().len();
    engine.advance(200);
    assert_eq!(engine.events().len(), event_count);
    engine.clear_cutscene();
    assert!(engine.snapshot().cutscene.is_none());
}

#[test]
fn audio_intro_gating_and_paths_handle_missing_or_invalid_files() {
    let frontend = FlagsFile::parse_str("FRONTEND=1\nSFX=1\nMUSIC=1\n");
    assert!(should_play_intro(&frontend, false));
    assert!(!should_play_intro(&frontend, true));
    let disabled = FlagsFile::parse_str("FRONTEND=0\n");
    assert!(!should_play_intro(&disabled, false));

    let dir = TempDir::new("intro");
    let assets = AudioAssets::new(dir.path());
    assert!(assets.intro_bik_path().is_none());
    let err = CutscenePlayer::open_intro_from_root(dir.path())
        .err()
        .expect("missing intro");
    assert!(err.message.contains("intro.bik was not found"));

    fs::create_dir_all(dir.path().join("data")).expect("dirs");
    fs::write(dir.path().join("data/intro.bik"), b"not a bink file").expect("write");
    assert!(assets.intro_bik_path().is_some());
    let err = CutscenePlayer::open_intro_from_root(dir.path())
        .err()
        .expect("invalid intro");
    assert!(err.path.is_some());
    assert_eq!(err.message.contains("not a Bink 1 file"), true);

    let mut engine = AudioEngine::new(AudioEngineConfig::default());
    let err = engine
        .open_cutscene(&dir.path().join("data/intro.bik"))
        .expect_err("invalid intro in engine");
    assert!(err.path.is_some());
    assert!(engine.snapshot().cutscene.is_none());
}

#[test]
fn audio_ffmpeg_argument_builders_match_documented_commands() {
    let path = Path::new("data/intro.bik");
    let video: Vec<String> = ffmpeg_video_args(path)
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        video,
        vec![
            "-v",
            "error",
            "-nostdin",
            "-i",
            "data/intro.bik",
            "-map",
            "0:v:0",
            "-an",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ]
    );
    let audio: Vec<String> = ffmpeg_audio_args(path)
        .into_iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        audio,
        vec![
            "-v",
            "error",
            "-nostdin",
            "-i",
            "data/intro.bik",
            "-map",
            "0:a:0",
            "-vn",
            "-f",
            "s16le",
            "-acodec",
            "pcm_s16le",
            "-ac",
            "2",
            "-ar",
            "44100",
            "pipe:1",
        ]
    );
}

#[test]
fn audio_ffmpeg_adapters_fail_cleanly_when_executable_is_absent() {
    let dir = TempDir::new("ffmpeg-missing");
    let path = dir.path().join("synthetic.bik");
    let bytes = synthetic_bink_bytes();
    fs::write(&path, &bytes).expect("write synthetic bink");
    let metadata = read_metadata(&path).expect("synthetic metadata");
    assert_eq!((metadata.width, metadata.height), (4, 4));
    assert_eq!(metadata.frame_count, 3);

    let missing_program = "opensoulbringer-no-such-ffmpeg-executable";
    let mut source =
        FfmpegVideoSource::open_with_program(&path, missing_program).expect("metadata opens");
    assert_eq!(source.metadata().frame_count, 3);
    let err = source
        .next_frame()
        .expect_err("missing ffmpeg must fail cleanly");
    assert!(
        err.message.contains("failed to start ffmpeg video decoder"),
        "message: {}",
        err.message
    );
    assert!(
        err.message.contains(missing_program),
        "message: {}",
        err.message
    );
    let seek_err = source.seek(10).expect_err("out-of-range seek");
    assert!(seek_err.message.contains("outside 0..3"));

    let player_source =
        FfmpegVideoSource::open_with_program(&path, missing_program).expect("metadata opens");
    let mut player = CutscenePlayer::from_source(player_source);
    let events = player.tick(0);
    assert_eq!(events.len(), 3);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert!(matches!(&events[1], CutsceneEvent::Error { message }
            if message.contains("failed to start ffmpeg video decoder")));
    assert_eq!(
        events[2],
        CutsceneEvent::Finished {
            reason: CutsceneEndReason::Error
        }
    );
    assert_eq!(player.snapshot().end_reason, Some(CutsceneEndReason::Error));

    let err = FfmpegAudioSource::open_with_program(&path, missing_program)
        .err()
        .expect("missing ffmpeg audio must fail cleanly");
    assert!(
        err.message.contains("failed to start ffmpeg audio decoder"),
        "message: {}",
        err.message
    );
}

struct StubAudioSource {
    sample_rate: u32,
    channels: u16,
    chunks: Vec<i16>,
    cursor: usize,
    dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl StubAudioSource {
    fn new(
        sample_rate: u32,
        channels: u16,
        frames: usize,
        dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            sample_rate,
            channels,
            chunks: vec![1_000; frames * usize::from(channels)],
            cursor: 0,
            dropped,
        }
    }
}

impl CutsceneAudioSource for StubAudioSource {
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn read_samples(&mut self, max_frames: usize) -> DataResult<Vec<i16>> {
        let channels = usize::from(self.channels);
        let available = (self.chunks.len() - self.cursor) / channels;
        let take = available.min(max_frames);
        let start = self.cursor;
        self.cursor += take * channels;
        Ok(self.chunks[start..self.cursor].to_vec())
    }
}

impl Drop for StubAudioSource {
    fn drop(&mut self) {
        self.dropped
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

struct RetainingBackend {
    recorded: NullSoundBackend,
    source: Option<Box<dyn CutsceneAudioSource>>,
    stops: Vec<CutsceneAudioStopReason>,
    position: Option<u64>,
}

impl RetainingBackend {
    fn new() -> Self {
        Self {
            recorded: NullSoundBackend::new(),
            source: None,
            stops: Vec::new(),
            position: None,
        }
    }
}

impl SoundBackend for RetainingBackend {
    fn sfx_start(&mut self, request: &SfxStartRequest) {
        self.recorded.sfx_start(request);
    }
    fn sfx_stop(&mut self, slot: usize, name: &str, reason: SfxStopReason) {
        self.recorded.sfx_stop(slot, name, reason);
    }
    fn sfx_fade(&mut self, slot: usize, name: &str, duration_ms: u64) {
        self.recorded.sfx_fade(slot, name, duration_ms);
    }
    fn music_start(&mut self, request: &MusicStartRequest) {
        self.recorded.music_start(request);
    }
    fn music_stop(&mut self, name: &str, reason: MusicStopReason) {
        self.recorded.music_stop(name, reason);
    }
    fn music_fade(&mut self, name: &str, from_volume: f32, to_volume: f32, duration_ms: u64) {
        self.recorded
            .music_fade(name, from_volume, to_volume, duration_ms);
    }
    fn voice_start(&mut self, request: &VoiceStartRequest) {
        self.recorded.voice_start(request);
    }
    fn voice_stop(&mut self, line_id: &str, reason: VoiceStopReason) {
        self.recorded.voice_stop(line_id, reason);
    }
    fn set_volumes(&mut self, volumes: &AudioVolumes) {
        self.recorded.set_volumes(volumes);
    }
    fn supports_cutscene_audio(&self) -> bool {
        true
    }
    fn cutscene_audio_start(
        &mut self,
        request: &CutsceneAudioStartRequest,
        source: Option<Box<dyn CutsceneAudioSource>>,
    ) {
        let _ = self.recorded.cutscene_audio_start(request, None);
        self.source = source;
    }
    fn cutscene_audio_stop(&mut self, reason: CutsceneAudioStopReason) {
        self.stops.push(reason);
        self.source.take();
    }
    fn cutscene_audio_position_ms(&self) -> Option<u64> {
        self.position
    }
}

#[test]
fn audio_cutscene_audio_sync_state_focus_and_cleanup() {
    // Drift corrections use the audio clock only outside the tolerance.
    assert_eq!(sync_cutscene_tick_dt(0, 40, 40, CUTSCENE_SYNC_TOLERANCE_MS), 40);
    assert_eq!(sync_cutscene_tick_dt(1000, 40, 500, CUTSCENE_SYNC_TOLERANCE_MS), 0);
    assert_eq!(sync_cutscene_tick_dt(1000, 40, 1500, CUTSCENE_SYNC_TOLERANCE_MS), 120);
    assert_eq!(sync_cutscene_tick_dt(1000, 0, 5000, CUTSCENE_SYNC_TOLERANCE_MS), 0);

    let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut engine = AudioEngine::with_backend(AudioEngineConfig::default(), RetainingBackend::new());
    engine.start_cutscene_with_audio_source(
        StubSource::new(synthetic_metadata(4, 4, 3)),
        StubAudioSource::new(44_100, 2, 4410, dropped.clone()),
    );
    assert!(engine.cutscene_audio_active());
    assert!(engine.backend().source.is_some());
    engine.advance(0);
    engine.advance(40);
    assert_eq!(
        engine.snapshot().cutscene.expect("cutscene").current_frame,
        Some(1)
    );
    engine.skip_cutscene();
    assert!(!engine.cutscene_audio_active());
    assert_eq!(
        engine.backend().stops,
        vec![CutsceneAudioStopReason::Skipped]
    );
    assert!(engine.backend().source.is_none());
    assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));

    // Deterministic Null lifecycle: open records start, focus suspends with
    // cleanup, resume records the skipped offset, and skip stops audio.
    let dir = TempDir::new("cutscene-audio-null");
    let path = dir.path().join("intro.bik");
    fs::write(&path, synthetic_bink_bytes()).expect("write synthetic bink");
    let mut null_engine = AudioEngine::new(AudioEngineConfig::default());
    null_engine.open_cutscene(&path).expect("open synthetic intro");
    assert!(null_engine.cutscene_audio_active());
    null_engine.advance(40);
    null_engine.suspend_cutscene_audio();
    assert!(!null_engine.cutscene_audio_active());
    null_engine.resume_cutscene_audio();
    assert!(null_engine.cutscene_audio_active());
    null_engine.skip_cutscene();
    assert!(!null_engine.cutscene_audio_active());
    let events = null_engine.backend().events();
    assert!(matches!(
        events.first(),
        Some(BackendEvent::CutsceneAudioStart(request))
            if request.sample_rate == 44_100 && request.channels == 2
    ));
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::CutsceneAudioStop {
            reason: CutsceneAudioStopReason::FocusLost
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::CutsceneAudioStart(request) if request.start_offset_ms == 40
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::CutsceneAudioStop {
            reason: CutsceneAudioStopReason::Skipped
        }
    )));
}

#[test]
#[ignore = "manual real-device and real-data cutscene audio check"]
fn audio_cutscene_intro_real_device_manual_check() {
    let root = match std::env::var_os("SOULBRINGER_GAME_DIR") {
        Some(value) if !value.is_empty() => std::path::PathBuf::from(value),
        _ => {
            eprintln!("skipped: set SOULBRINGER_GAME_DIR to the original game root");
            return;
        }
    };
    let intro_path = AudioAssets::new(&root)
        .intro_bik_path()
        .expect("find intro.bik under SOULBRINGER_GAME_DIR");
    let mut engine = match AudioEngine::with_real_backend(AudioEngineConfig::default()) {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("skipped: real winmm device unavailable: {error}");
            return;
        }
    };
    engine
        .open_cutscene(&intro_path)
        .expect("open intro with real cutscene audio");
    assert!(engine.cutscene_audio_active());
    engine.advance(0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let buffers = engine.backend().buffers_written();
    let position = engine.backend().cutscene_audio_position_ms();
    assert!(buffers > 0, "winmm device did not consume buffers");
    assert!(
        position.is_some_and(|ms| ms > 0),
        "cutscene audio position did not advance: {position:?}"
    );
    engine.skip_cutscene();
    assert!(!engine.cutscene_audio_active());
    assert!(!engine.backend().cutscene_audio_active());
    eprintln!(
        "real-device cutscene audio smoke: buffers_queued={buffers} position_ms={position:?}"
    );
}
