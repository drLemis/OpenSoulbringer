//! Bink 1 container metadata reader and the cutscene video-source contract.
//!
//! The reader in this module parses the Bink 1 header, audio track tables, and
//! frame index. It does not decode video or audio. Decoder selection and the
//! playback contract live in `docs/notes/bink.md`.
//!
//! Container facts follow FFmpeg's `libavformat/bink.c` and the MultimediaWiki
//! Bink Container description. All multi-byte fields are little-endian.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use super::{DataError, DataResult, FileSummary};

/// Expected first three bytes of a Bink 1 container.
pub const BINK1_SIGNATURE: &[u8; 3] = b"BIK";

/// Size of the fixed part of the Bink 1 header, up to the audio track count.
pub const MAIN_HEADER_LEN: usize = 44;

/// Maximum audio tracks accepted by FFmpeg's Bink demuxer.
pub const MAX_AUDIO_TRACKS: u32 = 256;

/// Maximum video frame count accepted by this reader.
pub const MAX_FRAMES: u32 = 1_000_000;

/// Maximum video width accepted by FFmpeg's Bink probe.
pub const MAX_WIDTH: u32 = 7680;

/// Maximum video height accepted by FFmpeg's Bink probe.
pub const MAX_HEIGHT: u32 = 4800;

/// Bink 1 revision letters accepted by FFmpeg's Bink probe.
pub const SUPPORTED_REVISIONS: &[u8] = b"bfghik";

/// Audio flag: prefer 16-bit PCM output.
pub const AUDIO_FLAG_16BIT: u16 = 0x4000;

/// Audio flag: stereo track. Otherwise the track is mono.
pub const AUDIO_FLAG_STEREO: u16 = 0x2000;

/// Audio flag: Bink Audio DCT. Otherwise the codec is Bink Audio RDFT.
pub const AUDIO_FLAG_DCT: u16 = 0x1000;

/// Video flag: the stream contains an alpha plane.
pub const VIDEO_FLAG_ALPHA: u32 = 0x0010_0000;

/// Video flag: the stream is grayscale.
pub const VIDEO_FLAG_GRAYSCALE: u32 = 0x0002_0000;

/// Bink Audio codec selected by the per-track flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinkAudioCodec {
    /// Bink Audio DCT, selected when `flags & 0x1000` is set.
    Dct,
    /// Bink Audio RDFT, selected when `flags & 0x1000` is clear.
    Rdft,
}

impl BinkAudioCodec {
    /// Return the FFmpeg codec name for this audio codec.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dct => "binkaudio_dct",
            Self::Rdft => "binkaudio_rdft",
        }
    }
}

/// One audio track from the Bink header audio tables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinkAudioTrack {
    /// Maximum decoded PCM size in bytes for one frame.
    pub max_decoded_size: u32,
    /// Sample rate in Hz.
    pub sample_rate: u16,
    /// Raw 16-bit audio flags (`0x4000` 16-bit, `0x2000` stereo, `0x1000` DCT).
    pub flags: u16,
    /// Audio track identifier from the container.
    pub track_id: u32,
}

impl BinkAudioTrack {
    /// Return `true` when the stereo flag is set.
    pub fn is_stereo(&self) -> bool {
        self.flags & AUDIO_FLAG_STEREO != 0
    }

    /// Return `1` for mono tracks and `2` for stereo tracks.
    pub fn channels(&self) -> u16 {
        if self.is_stereo() { 2 } else { 1 }
    }

    /// Return `true` when the 16-bit preference flag is set.
    pub fn prefer_16_bit(&self) -> bool {
        self.flags & AUDIO_FLAG_16BIT != 0
    }

    /// Return the audio codec selected by the DCT flag.
    pub fn codec(&self) -> BinkAudioCodec {
        if self.flags & AUDIO_FLAG_DCT != 0 {
            BinkAudioCodec::Dct
        } else {
            BinkAudioCodec::Rdft
        }
    }

    /// Return the FFmpeg codec name for this track.
    pub fn codec_name(&self) -> &'static str {
        self.codec().name()
    }
}

/// Parsed metadata for one Bink 1 container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinkMetadata {
    /// Fourth signature byte, for example `b'h'` for `BIKh`.
    pub revision: u8,
    /// Raw file size field at offset `0x04` (total file size minus 8).
    pub stored_file_size: u32,
    /// Total file size in bytes (`stored_file_size + 8`).
    pub file_size: u64,
    /// Number of video frames from the header field at offset `0x08`.
    pub frame_count: u32,
    /// Repeated frame count field at offset `0x10`. FFmpeg skips this field.
    pub frame_count_repeat: u32,
    /// Largest frame packet size in bytes.
    pub largest_frame_size: u32,
    /// Coded video width in pixels.
    pub width: u32,
    /// Coded video height in pixels.
    pub height: u32,
    /// Frame rate numerator.
    pub fps_num: u32,
    /// Frame rate denominator.
    pub fps_den: u32,
    /// Raw video flags word at offset `0x24`.
    pub video_flags: u32,
    /// Unknown 32-bit field present in revision `k` files after the audio track count.
    pub revision_k_field: Option<u32>,
    /// Audio tracks in header order.
    pub audio_tracks: Vec<BinkAudioTrack>,
    /// Byte offset of the frame index table.
    pub index_offset: u64,
    /// Number of 32-bit frame index entries (frame count plus one final entry).
    pub index_entry_count: u32,
    /// Byte offset of the first video frame packet.
    pub first_frame_offset: u64,
    /// Number of frame index entries with the keyframe bit set.
    pub keyframe_count: u32,
    /// Movie duration rounded to the nearest millisecond.
    pub duration_millis: u64,
}

impl BinkMetadata {
    /// Return `true` when the alpha plane flag is set.
    pub fn has_alpha(&self) -> bool {
        self.video_flags & VIDEO_FLAG_ALPHA != 0
    }

    /// Return `true` when the grayscale flag is set.
    pub fn is_grayscale(&self) -> bool {
        self.video_flags & VIDEO_FLAG_GRAYSCALE != 0
    }

    /// Return the 4-bit scaling mode from bits 28 to 31 of the video flags.
    pub fn scaling(&self) -> u8 {
        ((self.video_flags >> 28) & 0x0F) as u8
    }

    /// Return stable summary lines for this file. The lines do not include a path.
    pub fn summary_lines(&self) -> FileSummary {
        let mut lines = Vec::new();
        let revision = self.revision as char;
        lines.push(format!("magic: BIK{revision} (Bink 1 revision {revision})"));
        lines.push(format!("file_size: {} bytes", self.file_size));
        lines.push(format!("frame_count: {}", self.frame_count));
        lines.push(format!("frame_count_repeat: {}", self.frame_count_repeat));
        lines.push(format!(
            "largest_frame_size: {} bytes",
            self.largest_frame_size
        ));
        lines.push(format!("dimensions: {}x{}", self.width, self.height));
        lines.push(format!(
            "frame_rate: {}/{} ({:.3} fps)",
            self.fps_num,
            self.fps_den,
            self.fps_num as f64 / self.fps_den as f64
        ));
        lines.push(format!(
            "duration: {}.{:03} s ({} ms)",
            self.duration_millis / 1000,
            self.duration_millis % 1000,
            self.duration_millis
        ));
        lines.push(format!(
            "video_flags: 0x{:08x} (alpha={}, grayscale={}, scaling={})",
            self.video_flags,
            yes_no(self.has_alpha()),
            yes_no(self.is_grayscale()),
            self.scaling()
        ));
        if let Some(value) = self.revision_k_field {
            lines.push(format!("revision_k_field: 0x{value:08x}"));
        }
        lines.push(format!("audio_tracks: {}", self.audio_tracks.len()));
        for (index, track) in self.audio_tracks.iter().enumerate() {
            lines.push(format!(
                "audio_track[{index}]: track_id={}, sample_rate={} Hz, channels={}, stereo={}, codec={}, prefer_16bit={}, flags=0x{:04x}, max_decoded_size={}",
                track.track_id,
                track.sample_rate,
                track.channels(),
                yes_no(track.is_stereo()),
                track.codec_name(),
                yes_no(track.prefer_16_bit()),
                track.flags,
                track.max_decoded_size
            ));
        }
        lines.push(format!("frame_index_offset: {}", self.index_offset));
        lines.push(format!("frame_index_entries: {}", self.index_entry_count));
        lines.push(format!("first_frame_offset: {}", self.first_frame_offset));
        lines.push(format!("keyframes: {}", self.keyframe_count));
        lines
    }
}

/// One decoded video frame in presentation order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    /// Zero-based frame index in presentation order.
    pub index: u32,
    /// Presentation time in milliseconds from the start of the movie.
    pub timestamp_ms: u64,
    /// Tightly packed RGBA8 pixels (R, G, B, A), top-down and row-major.
    /// The length is `width * height * 4`.
    pub rgba8: Vec<u8>,
}

/// Playback backend contract for Phase 5.3 cutscenes.
///
/// An implementation wraps the chosen Bink decoder, such as an FFmpeg process
/// or a linked decoder library. The cutscene code uses only metadata and RGBA8
/// frames through this trait. Container metadata parsing stays in this module.
pub trait VideoSource {
    /// Return metadata for the open movie.
    fn metadata(&self) -> &BinkMetadata;

    /// Decode the next video frame in presentation order.
    ///
    /// Return `Ok(None)` after the final frame.
    fn next_frame(&mut self) -> DataResult<Option<VideoFrame>>;

    /// Restart decoding at the nearest keyframe at or before `frame_index`.
    fn seek(&mut self, frame_index: u32) -> DataResult<()>;
}

/// Inspect one Bink 1 file and return stable summary lines without a path.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    let metadata = read_metadata(path)?;
    Ok(metadata.summary_lines())
}

/// Open a Bink 1 file and parse its container metadata.
///
/// The reader checks the signature, revision, file size, header ranges, audio
/// track table, and frame index offsets. It does not read frame payloads.
pub fn read_metadata(path: &Path) -> DataResult<BinkMetadata> {
    let mut file = File::open(path)
        .map_err(|err| DataError::new(path, format!("failed to open Bink file: {err}")))?;
    let file_len = file
        .metadata()
        .map_err(|err| DataError::new(path, format!("failed to get Bink file size: {err}")))?
        .len();
    parse_reader(&mut file, file_len, path)
}

fn parse_reader<R: Read>(reader: &mut R, file_len: u64, path: &Path) -> DataResult<BinkMetadata> {
    let mut magic = [0u8; 4];
    read_exact(reader, &mut magic, path, "header signature")?;

    if &magic[..3] == b"KB2" {
        return Err(DataError::new(
            path,
            "unsupported Bink 2 file (KB2 signature): this reader parses Bink 1 (BIK) containers only",
        ));
    }
    if &magic[..3] != BINK1_SIGNATURE {
        return Err(DataError::new(
            path,
            format!(
                "not a Bink 1 file: expected BIK signature at offset 0, found {:02x} {:02x} {:02x}",
                magic[0], magic[1], magic[2]
            ),
        ));
    }

    let revision = magic[3];
    if !SUPPORTED_REVISIONS.contains(&revision) {
        return Err(DataError::new(
            path,
            format!(
                "unsupported Bink revision {:02x}: supported Bink 1 revisions are b, f, g, h, i, k",
                revision
            ),
        ));
    }

    let mut header = [0u8; MAIN_HEADER_LEN];
    header[..4].copy_from_slice(&magic);
    read_exact(reader, &mut header[4..], path, "44-byte main header")?;

    let stored_file_size = le_u32(&header, 4);
    let frame_count = le_u32(&header, 8);
    let largest_frame_size = le_u32(&header, 12);
    let frame_count_repeat = le_u32(&header, 16);
    let width = le_u32(&header, 20);
    let height = le_u32(&header, 24);
    let fps_num = le_u32(&header, 28);
    let fps_den = le_u32(&header, 32);
    let video_flags = le_u32(&header, 36);
    let audio_track_count = le_u32(&header, 40);

    let declared_file_size = u64::from(stored_file_size) + 8;
    if declared_file_size != file_len {
        let message = if declared_file_size > file_len {
            format!(
                "truncated Bink file: header declares {declared_file_size} bytes, file has {file_len} bytes"
            )
        } else {
            format!(
                "invalid Bink file size: header declares {declared_file_size} bytes, file has {file_len} bytes"
            )
        };
        return Err(DataError::new(path, message));
    }

    if frame_count == 0 {
        return Err(DataError::new(
            path,
            "invalid Bink header: frame count is zero",
        ));
    }
    if frame_count > MAX_FRAMES {
        return Err(DataError::new(
            path,
            format!("invalid Bink header: frame count {frame_count} exceeds maximum {MAX_FRAMES}"),
        ));
    }
    if largest_frame_size == 0 {
        return Err(DataError::new(
            path,
            "invalid Bink header: largest frame size is zero",
        ));
    }
    if u64::from(largest_frame_size) > declared_file_size {
        return Err(DataError::new(
            path,
            format!(
                "invalid Bink header: largest frame size {largest_frame_size} exceeds file size {declared_file_size}"
            ),
        ));
    }
    if width == 0 || width > MAX_WIDTH {
        return Err(DataError::new(
            path,
            format!("invalid Bink header: width {width} is outside 1..={MAX_WIDTH}"),
        ));
    }
    if height == 0 || height > MAX_HEIGHT {
        return Err(DataError::new(
            path,
            format!("invalid Bink header: height {height} is outside 1..={MAX_HEIGHT}"),
        ));
    }
    if fps_num == 0 || fps_den == 0 {
        return Err(DataError::new(
            path,
            format!(
                "invalid Bink header: frame rate {fps_num}/{fps_den} must have a non-zero numerator and denominator"
            ),
        ));
    }
    if audio_track_count > MAX_AUDIO_TRACKS {
        return Err(DataError::new(
            path,
            format!(
                "invalid Bink header: audio track count {audio_track_count} exceeds maximum {MAX_AUDIO_TRACKS}"
            ),
        ));
    }

    let mut index_offset = MAIN_HEADER_LEN as u64;
    let revision_k_field = if revision == b'k' {
        let mut field = [0u8; 4];
        read_exact(reader, &mut field, path, "revision k header field")?;
        index_offset += 4;
        Some(u32::from_le_bytes(field))
    } else {
        None
    };

    let track_count = audio_track_count as usize;
    let mut audio_tracks = Vec::with_capacity(track_count);
    if track_count > 0 {
        let mut max_sizes = vec![0u32; track_count];
        for value in &mut max_sizes {
            let mut field = [0u8; 4];
            read_exact(
                reader,
                &mut field,
                path,
                "audio track max decoded size table",
            )?;
            *value = u32::from_le_bytes(field);
        }

        let mut rate_and_flags = vec![(0u16, 1u16); track_count];
        for (index, value) in rate_and_flags.iter_mut().enumerate() {
            let mut field = [0u8; 4];
            read_exact(reader, &mut field, path, "audio track rate and flags table")?;
            let sample_rate = u16::from_le_bytes([field[0], field[1]]);
            let flags = u16::from_le_bytes([field[2], field[3]]);
            if sample_rate == 0 {
                return Err(DataError::new(
                    path,
                    format!("invalid Bink header: audio track {index} has sample rate 0"),
                ));
            }
            *value = (sample_rate, flags);
        }

        let mut track_ids = vec![0u32; track_count];
        for value in &mut track_ids {
            let mut field = [0u8; 4];
            read_exact(reader, &mut field, path, "audio track ID table")?;
            *value = u32::from_le_bytes(field);
        }

        audio_tracks.reserve(track_count);
        for index in 0..track_count {
            audio_tracks.push(BinkAudioTrack {
                max_decoded_size: max_sizes[index],
                sample_rate: rate_and_flags[index].0,
                flags: rate_and_flags[index].1,
                track_id: track_ids[index],
            });
        }
        index_offset += 12 * track_count as u64;
    }

    let index_entry_count = frame_count + 1;
    let index_bytes = u64::from(index_entry_count) * 4;
    let index_end = index_offset
        .checked_add(index_bytes)
        .ok_or_else(|| DataError::new(path, "invalid Bink frame index offset overflow"))?;
    if index_end > declared_file_size {
        return Err(DataError::new(
            path,
            format!(
                "truncated Bink frame index: need {index_bytes} bytes at offset {index_offset}, file size is {declared_file_size} bytes"
            ),
        ));
    }

    let mut raw_index = vec![0u8; index_bytes as usize];
    read_exact(reader, &mut raw_index, path, "frame index table")?;

    let first_frame_offset = u64::from(le_u32(&raw_index, 0) & !1);
    let mut keyframe_count = 0u32;
    let mut previous_offset: Option<u64> = None;
    for index in 0..frame_count as usize {
        let raw = le_u32(&raw_index, index * 4);
        let offset = u64::from(raw & !1);
        let is_keyframe = raw & 1 != 0;
        if is_keyframe {
            keyframe_count += 1;
        }
        if offset < index_end {
            return Err(DataError::new(
                path,
                format!(
                    "invalid Bink frame index: frame {index} offset {offset} overlaps the header and index (data starts at {index_end})"
                ),
            ));
        }
        if offset >= declared_file_size {
            return Err(DataError::new(
                path,
                format!(
                    "invalid Bink frame index: frame {index} offset {offset} is outside the {declared_file_size}-byte file"
                ),
            ));
        }
        if let Some(previous) = previous_offset {
            if offset <= previous {
                return Err(DataError::new(
                    path,
                    format!(
                        "invalid Bink frame index: frame {index} offset {offset} does not follow previous offset {previous}"
                    ),
                ));
            }
        }
        previous_offset = Some(offset);
    }

    let sentinel_raw = u64::from(le_u32(&raw_index, frame_count as usize * 4));
    let sentinel_offset = sentinel_raw & !1;
    if sentinel_raw != declared_file_size && sentinel_offset != declared_file_size {
        return Err(DataError::new(
            path,
            format!(
                "invalid Bink frame index: final offset {sentinel_raw} does not match file size {declared_file_size}"
            ),
        ));
    }

    let duration_millis = ((u128::from(frame_count) * 1000 * u128::from(fps_den)
        + u128::from(fps_num) / 2)
        / u128::from(fps_num)) as u64;

    Ok(BinkMetadata {
        revision,
        stored_file_size,
        file_size: declared_file_size,
        frame_count,
        frame_count_repeat,
        largest_frame_size,
        width,
        height,
        fps_num,
        fps_den,
        video_flags,
        revision_k_field,
        audio_tracks,
        index_offset,
        index_entry_count,
        first_frame_offset,
        keyframe_count,
        duration_millis,
    })
}

fn read_exact<R: Read>(
    reader: &mut R,
    buffer: &mut [u8],
    path: &Path,
    what: &str,
) -> DataResult<()> {
    reader.read_exact(buffer).map_err(|err| {
        if err.kind() == io::ErrorKind::UnexpectedEof {
            DataError::new(
                path,
                format!("truncated Bink file: unexpected end of file while reading {what}"),
            )
        } else {
            DataError::new(path, format!("failed to read {what}: {err}"))
        }
    })
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[derive(Clone)]
    struct SyntheticAudio {
        max_decoded_size: u32,
        sample_rate: u16,
        flags: u16,
        track_id: u32,
    }

    impl Default for SyntheticAudio {
        fn default() -> Self {
            Self {
                max_decoded_size: 1024,
                sample_rate: 44_100,
                flags: 0xe000,
                track_id: 0,
            }
        }
    }

    struct SyntheticSpec {
        revision: u8,
        frame_count: u32,
        width: u32,
        height: u32,
        fps_num: u32,
        fps_den: u32,
        video_flags: u32,
        audio_tracks: Vec<SyntheticAudio>,
        frame_size: usize,
        keyframes: Vec<bool>,
    }

    impl Default for SyntheticSpec {
        fn default() -> Self {
            Self {
                revision: b'h',
                frame_count: 3,
                width: 320,
                height: 240,
                fps_num: 25,
                fps_den: 1,
                video_flags: 0,
                audio_tracks: vec![SyntheticAudio::default()],
                frame_size: 16,
                keyframes: vec![true, false, false],
            }
        }
    }

    impl SyntheticSpec {
        fn build(&self) -> Vec<u8> {
            let header_extra = if self.revision == b'k' { 4 } else { 0 };
            let audio_bytes = 12 * self.audio_tracks.len();
            let index_offset = MAIN_HEADER_LEN + header_extra + audio_bytes;
            let index_entries = (self.frame_count as usize + 1) * 4;
            let data_start = index_offset + index_entries;
            let file_size = data_start + self.frame_count as usize * self.frame_size;

            let mut bytes = vec![0u8; file_size];
            bytes[..4].copy_from_slice(&[b'B', b'I', b'K', self.revision]);
            put_u32(&mut bytes, 4, (file_size - 8) as u32);
            put_u32(&mut bytes, 8, self.frame_count);
            put_u32(&mut bytes, 12, self.frame_size as u32);
            put_u32(&mut bytes, 16, self.frame_count);
            put_u32(&mut bytes, 20, self.width);
            put_u32(&mut bytes, 24, self.height);
            put_u32(&mut bytes, 28, self.fps_num);
            put_u32(&mut bytes, 32, self.fps_den);
            put_u32(&mut bytes, 36, self.video_flags);
            put_u32(&mut bytes, 40, self.audio_tracks.len() as u32);

            let mut cursor = MAIN_HEADER_LEN;
            if self.revision == b'k' {
                put_u32(&mut bytes, cursor, 0x1234_5678);
                cursor += 4;
            }
            if !self.audio_tracks.is_empty() {
                for track in &self.audio_tracks {
                    put_u32(&mut bytes, cursor, track.max_decoded_size);
                    cursor += 4;
                }
                for track in &self.audio_tracks {
                    put_u16(&mut bytes, cursor, track.sample_rate);
                    put_u16(&mut bytes, cursor + 2, track.flags);
                    cursor += 4;
                }
                for track in &self.audio_tracks {
                    put_u32(&mut bytes, cursor, track.track_id);
                    cursor += 4;
                }
            }
            assert_eq!(cursor, index_offset);

            for index in 0..self.frame_count as usize {
                let offset = data_start + index * self.frame_size;
                let keyframe = self.keyframes.get(index).copied().unwrap_or(false);
                let raw = offset as u32 | u32::from(keyframe);
                put_u32(&mut bytes, cursor, raw);
                cursor += 4;
            }
            put_u32(&mut bytes, cursor, file_size as u32);
            cursor += 4;
            assert_eq!(cursor, data_start);
            bytes
        }
    }

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn parse(bytes: &[u8]) -> DataResult<BinkMetadata> {
        let mut cursor = Cursor::new(bytes);
        parse_reader(&mut cursor, bytes.len() as u64, Path::new("synthetic.bik"))
    }

    fn parse_error(bytes: &[u8]) -> String {
        parse(bytes).expect_err("parse must fail").message
    }

    #[test]
    fn parses_synthetic_header_and_summary() {
        let bytes = SyntheticSpec::default().build();
        let metadata = parse(&bytes).expect("parse valid synthetic file");
        assert_eq!(metadata.revision, b'h');
        assert_eq!(metadata.stored_file_size, (bytes.len() - 8) as u32);
        assert_eq!(metadata.file_size, bytes.len() as u64);
        assert_eq!(metadata.frame_count, 3);
        assert_eq!(metadata.frame_count_repeat, 3);
        assert_eq!(metadata.largest_frame_size, 16);
        assert_eq!((metadata.width, metadata.height), (320, 240));
        assert_eq!((metadata.fps_num, metadata.fps_den), (25, 1));
        assert_eq!(metadata.duration_millis, 120);
        assert_eq!(metadata.index_offset, 56);
        assert_eq!(metadata.index_entry_count, 4);
        assert_eq!(metadata.first_frame_offset, 72);
        assert_eq!(metadata.keyframe_count, 1);
        assert_eq!(metadata.audio_tracks.len(), 1);
        let track = &metadata.audio_tracks[0];
        assert_eq!(track.max_decoded_size, 1024);
        assert_eq!(track.sample_rate, 44_100);
        assert_eq!(track.flags, 0xe000);
        assert_eq!(track.track_id, 0);
        assert_eq!(track.codec(), BinkAudioCodec::Rdft);
        assert_eq!(track.channels(), 2);
        assert!(track.is_stereo());
        assert!(track.prefer_16_bit());
        assert!(!metadata.has_alpha());
        assert!(!metadata.is_grayscale());
        assert_eq!(metadata.scaling(), 0);

        assert_eq!(
            metadata.summary_lines(),
            vec![
                "magic: BIKh (Bink 1 revision h)".to_owned(),
                "file_size: 120 bytes".to_owned(),
                "frame_count: 3".to_owned(),
                "frame_count_repeat: 3".to_owned(),
                "largest_frame_size: 16 bytes".to_owned(),
                "dimensions: 320x240".to_owned(),
                "frame_rate: 25/1 (25.000 fps)".to_owned(),
                "duration: 0.120 s (120 ms)".to_owned(),
                "video_flags: 0x00000000 (alpha=no, grayscale=no, scaling=0)".to_owned(),
                "audio_tracks: 1".to_owned(),
                "audio_track[0]: track_id=0, sample_rate=44100 Hz, channels=2, stereo=yes, codec=binkaudio_rdft, prefer_16bit=yes, flags=0xe000, max_decoded_size=1024".to_owned(),
                "frame_index_offset: 56".to_owned(),
                "frame_index_entries: 4".to_owned(),
                "first_frame_offset: 72".to_owned(),
                "keyframes: 1".to_owned(),
            ]
        );
    }

    #[test]
    fn parses_revision_k_extra_field() {
        let spec = SyntheticSpec {
            revision: b'k',
            ..SyntheticSpec::default()
        };
        let bytes = spec.build();
        let metadata = parse(&bytes).expect("parse revision k");
        assert_eq!(metadata.revision, b'k');
        assert_eq!(metadata.revision_k_field, Some(0x1234_5678));
        assert_eq!(metadata.index_offset, 60);
        assert_eq!(metadata.first_frame_offset, 76);
        assert!(
            metadata
                .summary_lines()
                .contains(&"revision_k_field: 0x12345678".to_owned())
        );
    }

    #[test]
    fn parses_no_audio_track_file() {
        let spec = SyntheticSpec {
            audio_tracks: Vec::new(),
            keyframes: vec![true, true, false],
            frame_count: 3,
            ..SyntheticSpec::default()
        };
        let bytes = spec.build();
        let metadata = parse(&bytes).expect("parse file without audio");
        assert!(metadata.audio_tracks.is_empty());
        assert_eq!(metadata.index_offset, 44);
        assert_eq!(metadata.first_frame_offset, 60);
        assert_eq!(metadata.keyframe_count, 2);
        let lines = metadata.summary_lines();
        assert!(lines.contains(&"audio_tracks: 0".to_owned()));
        assert!(!lines.iter().any(|line| line.starts_with("audio_track[")));
    }

    #[test]
    fn reports_dct_mono_audio_flags() {
        let spec = SyntheticSpec {
            audio_tracks: vec![SyntheticAudio {
                max_decoded_size: 2048,
                sample_rate: 22_050,
                flags: AUDIO_FLAG_DCT,
                track_id: 7,
            }],
            ..SyntheticSpec::default()
        };
        let bytes = spec.build();
        let metadata = parse(&bytes).expect("parse DCT mono track");
        let track = &metadata.audio_tracks[0];
        assert_eq!(track.codec(), BinkAudioCodec::Dct);
        assert_eq!(track.codec_name(), "binkaudio_dct");
        assert_eq!(track.channels(), 1);
        assert!(!track.is_stereo());
        assert!(!track.prefer_16_bit());
        assert_eq!(track.track_id, 7);
    }

    #[test]
    fn reports_video_flags() {
        let spec = SyntheticSpec {
            video_flags: VIDEO_FLAG_ALPHA | VIDEO_FLAG_GRAYSCALE | (3 << 28),
            ..SyntheticSpec::default()
        };
        let bytes = spec.build();
        let metadata = parse(&bytes).expect("parse file with video flags");
        assert!(metadata.has_alpha());
        assert!(metadata.is_grayscale());
        assert_eq!(metadata.scaling(), 3);
        assert!(
            metadata.summary_lines().contains(
                &"video_flags: 0x30120000 (alpha=yes, grayscale=yes, scaling=3)".to_owned()
            )
        );
    }

    #[test]
    fn rejects_non_bink_signature() {
        let mut bytes = SyntheticSpec::default().build();
        bytes[..4].copy_from_slice(b"FORM");
        let message = parse_error(&bytes);
        assert!(message.contains("not a Bink 1 file"), "message: {message}");
        assert!(message.contains("BIK"), "message: {message}");
    }

    #[test]
    fn rejects_bink_2_signature() {
        let mut bytes = SyntheticSpec::default().build();
        bytes[..4].copy_from_slice(b"KB2i");
        let message = parse_error(&bytes);
        assert!(message.contains("Bink 2"), "message: {message}");
    }

    #[test]
    fn rejects_unsupported_revision() {
        let mut bytes = SyntheticSpec::default().build();
        bytes[3] = b'z';
        let message = parse_error(&bytes);
        assert!(
            message.contains("unsupported Bink revision"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_empty_and_short_header() {
        let empty = parse_error(&[]);
        assert!(empty.contains("truncated Bink file"), "message: {empty}");

        let bytes = SyntheticSpec::default().build();
        let short = parse_error(&bytes[..20]);
        assert!(short.contains("truncated Bink file"), "message: {short}");
    }

    #[test]
    fn rejects_truncated_body_with_declared_size() {
        let bytes = SyntheticSpec::default().build();
        let message = parse_error(&bytes[..44]);
        assert!(
            message.contains("truncated Bink file"),
            "message: {message}"
        );
        assert!(
            message.contains("header declares 120 bytes"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_trailing_bytes_after_declared_size() {
        let mut bytes = SyntheticSpec::default().build();
        bytes.push(0);
        let message = parse_error(&bytes);
        assert!(
            message.contains("invalid Bink file size"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_zero_and_oversized_frame_count() {
        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 8, 0);
        let message = parse_error(&bytes);
        assert!(
            message.contains("frame count is zero"),
            "message: {message}"
        );

        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 8, MAX_FRAMES + 1);
        let message = parse_error(&bytes);
        assert!(message.contains("exceeds maximum"), "message: {message}");
    }

    #[test]
    fn rejects_invalid_dimensions_and_frame_rate() {
        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 20, 0);
        let message = parse_error(&bytes);
        assert!(message.contains("width 0"), "message: {message}");

        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 24, MAX_HEIGHT + 1);
        let message = parse_error(&bytes);
        assert!(message.contains("height"), "message: {message}");

        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 32, 0);
        let message = parse_error(&bytes);
        assert!(message.contains("frame rate 25/0"), "message: {message}");
    }

    #[test]
    fn rejects_oversized_largest_frame_and_audio_count() {
        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 12, 100_000);
        let message = parse_error(&bytes);
        assert!(message.contains("largest frame size"), "message: {message}");

        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 40, MAX_AUDIO_TRACKS + 1);
        let message = parse_error(&bytes);
        assert!(message.contains("audio track count"), "message: {message}");
    }

    #[test]
    fn rejects_truncated_audio_table_with_matching_size_field() {
        let mut bytes = SyntheticSpec::default().build();
        bytes.truncate(44);
        let truncated_len = bytes.len();
        put_u32(&mut bytes, 4, (truncated_len - 8) as u32);
        let message = parse_error(&bytes);
        assert!(
            message.contains("truncated Bink file"),
            "message: {message}"
        );
        assert!(message.contains("audio track"), "message: {message}");
    }

    #[test]
    fn rejects_zero_audio_sample_rate() {
        let spec = SyntheticSpec {
            audio_tracks: vec![SyntheticAudio {
                sample_rate: 0,
                ..SyntheticAudio::default()
            }],
            ..SyntheticSpec::default()
        };
        let message = parse_error(&spec.build());
        assert!(message.contains("sample rate 0"), "message: {message}");
    }

    #[test]
    fn rejects_truncated_frame_index() {
        let spec = SyntheticSpec {
            audio_tracks: Vec::new(),
            ..SyntheticSpec::default()
        };
        let mut bytes = spec.build();
        let header_only = MAIN_HEADER_LEN;
        bytes.truncate(header_only);
        put_u32(&mut bytes, 4, (header_only - 8) as u32);
        let message = parse_error(&bytes);
        assert!(
            message.contains("truncated Bink frame index"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_frame_offset_inside_header() {
        let mut bytes = SyntheticSpec::default().build();
        put_u32(&mut bytes, 56, 40);
        let message = parse_error(&bytes);
        assert!(
            message.contains("overlaps the header and index"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_frame_offset_outside_file() {
        let mut bytes = SyntheticSpec::default().build();
        let last_entry = 56 + 2 * 4;
        put_u32(&mut bytes, last_entry, 1000);
        let message = parse_error(&bytes);
        assert!(
            message.contains("outside the 120-byte file"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_non_monotonic_frame_offsets() {
        let mut bytes = SyntheticSpec::default().build();
        let second_entry = 56 + 4;
        put_u32(&mut bytes, second_entry, 72 | 1);
        let message = parse_error(&bytes);
        assert!(
            message.contains("does not follow previous offset"),
            "message: {message}"
        );
    }

    #[test]
    fn rejects_sentinel_mismatch() {
        let mut bytes = SyntheticSpec::default().build();
        let sentinel_offset = 56 + 3 * 4;
        put_u32(&mut bytes, sentinel_offset, 240);
        let message = parse_error(&bytes);
        assert!(
            message.contains("final offset 240 does not match file size 120"),
            "message: {message}"
        );
    }

    #[test]
    fn missing_file_reports_open_error() {
        let path = Path::new("opensoulbringer-bink-test-file-that-does-not-exist.bik");
        let error = readonly_metadata_error(path);
        assert!(
            error.contains("failed to open Bink file"),
            "message: {error}"
        );
    }

    fn readonly_metadata_error(path: &Path) -> String {
        read_metadata(path)
            .expect_err("missing path must fail")
            .message
    }
}
