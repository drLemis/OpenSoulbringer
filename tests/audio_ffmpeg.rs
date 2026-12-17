use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::audio::*;
use opensoulbringer::data::bink::{BinkAudioTrack, BinkMetadata, VideoFrame, VideoSource};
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
            "opensoulbringer-audio-ffmpeg-{tag}-{}-{nanos}",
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

fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

struct RawStreamSource {
    metadata: BinkMetadata,
    raw: Vec<u8>,
    position: usize,
    next_index: u32,
}

impl RawStreamSource {
    fn new(metadata: BinkMetadata, raw: Vec<u8>) -> Self {
        Self {
            metadata,
            raw,
            position: 0,
            next_index: 0,
        }
    }
}

impl VideoSource for RawStreamSource {
    fn metadata(&self) -> &BinkMetadata {
        &self.metadata
    }

    fn next_frame(&mut self) -> DataResult<Option<VideoFrame>> {
        if self.next_index >= self.metadata.frame_count {
            return Ok(None);
        }
        let frame_bytes = self.metadata.width as usize * self.metadata.height as usize * 4;
        let mut cursor = Cursor::new(&self.raw[self.position..]);
        let frame = read_rgba_frame(&mut cursor, frame_bytes)
            .map_err(|err| DataError::new("synthetic-raw.rgba", err.to_string()))?;
        self.position += cursor.position() as usize;
        match frame {
            Some(rgba8) => {
                let index = self.next_index;
                self.next_index += 1;
                Ok(Some(rgba_frame_from_raw(&self.metadata, index, rgba8)?))
            }
            None => Ok(None),
        }
    }

    fn seek(&mut self, frame_index: u32) -> DataResult<()> {
        let frame_bytes = self.metadata.width as usize * self.metadata.height as usize * 4;
        self.position = frame_index as usize * frame_bytes;
        self.next_index = frame_index;
        Ok(())
    }
}

#[test]
fn audio_raw_rgba_stream_frames_convert_and_present_through_cutscene_player() {
    let metadata = synthetic_metadata(4, 4, 3);
    let frame_bytes = 4 * 4 * 4;
    let mut raw = Vec::new();
    for frame in 0..3u8 {
        for pixel in 0..16u8 {
            raw.push(frame * 50 + pixel);
            raw.push(pixel * 3);
            raw.push(255 - pixel);
            raw.push(200 + frame);
        }
    }
    assert_eq!(raw.len(), frame_bytes * 3);

    let mut cursor = Cursor::new(raw.clone());
    let first = read_rgba_frame(&mut cursor, frame_bytes)
        .expect("read first frame")
        .expect("some first frame");
    assert_eq!(first.len(), frame_bytes);
    assert_eq!(first[0], 0);
    assert_eq!(first[4], 1);
    let second = read_rgba_frame(&mut cursor, frame_bytes)
        .expect("read second frame")
        .expect("some second frame");
    assert_eq!(second[0], 50);
    let third = read_rgba_frame(&mut cursor, frame_bytes)
        .expect("read third frame")
        .expect("some third frame");
    assert_eq!(third[0], 100);
    assert_eq!(
        read_rgba_frame(&mut cursor, frame_bytes).expect("clean eof"),
        None
    );

    let mut truncated = Cursor::new(raw[..frame_bytes - 3].to_vec());
    let err = read_rgba_frame(&mut truncated, frame_bytes).expect_err("truncated frame");
    assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);
    assert!(err.to_string().contains("got 61 of 64 RGBA bytes"));

    let frame0 = rgba_frame_from_raw(&metadata, 0, first.clone()).expect("frame 0");
    assert_eq!(frame0.index, 0);
    assert_eq!(frame0.timestamp_ms, 0);
    let frame1 = rgba_frame_from_raw(&metadata, 1, second.clone()).expect("frame 1");
    assert_eq!(frame1.timestamp_ms, 40);
    let bad = rgba_frame_from_raw(&metadata, 2, vec![0u8; frame_bytes - 1])
        .expect_err("wrong raw length");
    assert!(bad.message.contains("RGBA bytes"));

    let source = RawStreamSource::new(metadata.clone(), raw.clone());
    let mut player = CutscenePlayer::from_source(source);
    let events = player.tick(0);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert_eq!(
        events[1],
        CutsceneEvent::FramePresented {
            index: 0,
            timestamp_ms: 0
        }
    );
    assert_eq!(player.current_frame_rgba(), Some(first.as_slice()));
    assert_eq!(
        player.current_frame_rgba_indexed(),
        Some((0, first.as_slice()))
    );
    let events = player.tick(40);
    assert_eq!(
        events,
        vec![CutsceneEvent::FramePresented {
            index: 1,
            timestamp_ms: 40
        }]
    );
    assert_eq!(player.current_frame_rgba(), Some(second.as_slice()));

    let mut engine = AudioEngine::new(AudioEngineConfig::default());
    engine.start_cutscene_source(RawStreamSource::new(metadata, raw));
    engine.advance(0);
    assert_eq!(engine.current_cutscene_rgba(), Some(first.as_slice()));
    engine.advance(40);
    assert_eq!(engine.current_cutscene_rgba(), Some(second.as_slice()));
}

#[test]
fn audio_ffmpeg_video_and_audio_missing_program_errors_are_clear() {
    let dir = TempDir::new("missing");
    let path = dir.path().join("synthetic.bik");
    fs::write(&path, synthetic_bink_bytes()).expect("write synthetic bink");
    let missing = "opensoulbringer-no-such-ffmpeg-program";

    let mut video =
        FfmpegVideoSource::open_with_program(&path, missing).expect("metadata opens lazily");
    assert_eq!(video.frame_count(), 3);
    let err = video.next_frame().expect_err("missing program");
    assert!(
        err.message.contains("failed to start ffmpeg video decoder"),
        "message: {}",
        err.message
    );
    assert!(err.message.contains(missing), "message: {}", err.message);
    let frame_err = video.frame_at(1).expect_err("missing program frame_at");
    assert!(
        frame_err
            .message
            .contains("failed to start ffmpeg video decoder"),
        "message: {}",
        frame_err.message
    );
    let seek_err = video.seek(3).expect_err("seek out of range");
    assert!(seek_err.message.contains("outside 0..3"));

    let err = FfmpegAudioSource::open_with_program(&path, missing)
        .err()
        .expect("missing audio program fails at spawn");
    assert!(
        err.message.contains("failed to start ffmpeg audio decoder"),
        "message: {}",
        err.message
    );
    assert!(err.message.contains(missing), "message: {}", err.message);

    // A program path that does not exist on disk also reports the program name.
    let bogus = dir.path().join("no-such-ffmpeg.exe");
    let err = FfmpegAudioSource::open_with_program(&path, &bogus)
        .err()
        .expect("missing path program");
    assert!(err.message.contains("failed to start ffmpeg audio decoder"));
}

#[test]
fn audio_ffmpeg_decoder_exit_reports_status_and_stderr() {
    let dir = TempDir::new("exit-error");
    let path = dir.path().join("synthetic.bik");
    fs::write(&path, synthetic_bink_bytes()).expect("write synthetic bink");

    // Use a real executable that produces no stdout and exits non-zero.
    #[cfg(windows)]
    let exit_program = "where.exe";
    #[cfg(not(windows))]
    let exit_program = "/bin/false";

    let mut video =
        FfmpegVideoSource::open_with_program(&path, exit_program).expect("metadata opens lazily");
    let err = video
        .next_frame()
        .expect_err("non-zero decoder exit must not look like clean EOF");
    assert!(
        err.message
            .contains("ffmpeg video decoder ended unexpectedly"),
        "message: {}",
        err.message
    );
    assert!(
        err.message.contains("frame 0 of 3"),
        "message: {}",
        err.message
    );
    assert!(
        err.message.contains("status exit code"),
        "message: {}",
        err.message
    );
    #[cfg(windows)]
    assert!(
        err.message.contains("ERROR"),
        "decoder stderr should be included when available: {}",
        err.message
    );
    assert!(err.path.ends_with("synthetic.bik"));

    let mut audio =
        FfmpegAudioSource::open_with_program(&path, exit_program).expect("audio metadata opens");
    let err = audio
        .read_samples(4)
        .expect_err("non-zero audio decoder exit must be reported");
    assert!(
        err.message
            .contains("ffmpeg audio decoder exited with status"),
        "message: {}",
        err.message
    );
    assert!(
        err.message.contains("exit code") || err.message.contains("status"),
        "message: {}",
        err.message
    );
}

#[test]
fn audio_ffmpeg_decodes_tiny_synthetic_bink_frames_when_ffmpeg_is_installed() {
    if !ffmpeg_available() {
        eprintln!("skipped: ffmpeg is not available on PATH");
        return;
    }
    let dir = TempDir::new("synthetic-decode");
    let path = dir.path().join("synthetic.bik");
    fs::write(&path, synthetic_bink_bytes()).expect("write synthetic bink");

    let mut source = FfmpegVideoSource::open(&path).expect("open metadata");
    let mut decoded = Vec::new();
    while let Some(frame) = source.next_frame().expect("decode synthetic frame") {
        decoded.push(frame);
    }
    // FFmpeg may reject or emit frames depending on the synthetic payload;
    // if it decodes, indices/timestamps/lengths must follow Bink metadata.
    if !decoded.is_empty() {
        assert_eq!(decoded.len(), 3);
        for (position, frame) in decoded.iter().enumerate() {
            assert_eq!(frame.index, position as u32);
            assert_eq!(frame.timestamp_ms, position as u64 * 40);
            assert_eq!(frame.rgba8.len(), 4 * 4 * 4);
        }
    } else {
        eprintln!("ffmpeg produced no frames for the synthetic Bink payload");
    }

    // Seeking restarts the pipe and resumes at the requested frame.
    source.seek(1).expect("seek synthetic frame 1");
    let frame = source
        .next_frame()
        .expect("decode after seek")
        .expect("frame 1 decoded");
    assert_eq!(frame.index, 1);
    assert_eq!(frame.timestamp_ms, 40);
    assert_eq!(frame.rgba8.len(), 4 * 4 * 4);
}

#[test]
fn audio_ffmpeg_video_source_drop_and_seek_lifecycle_are_safe_without_ffmpeg() {
    let dir = TempDir::new("lifecycle");
    let path = dir.path().join("synthetic.bik");
    fs::write(&path, synthetic_bink_bytes()).expect("write synthetic bink");
    let missing = "opensoulbringer-no-such-ffmpeg-program";
    let mut source = FfmpegVideoSource::open_with_program(&path, missing).expect("metadata opens");
    assert!(source.seek(0).is_ok());
    assert!(source.next_frame().is_err());
    drop(source);

    let metadata = source_metadata(&path);
    assert_eq!(metadata.frame_count, 3);
}

fn source_metadata(path: &Path) -> BinkMetadata {
    open_bink_metadata(path).expect("metadata")
}

fn open_bink_metadata(path: &Path) -> DataResult<BinkMetadata> {
    let probe = FfmpegVideoSource::open_with_program(path, "unused")?;
    Ok(probe.metadata().clone())
}
