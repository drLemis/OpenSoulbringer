//! RIFF/WAVE PCM16 reader.
//!
//! Every shipped sound asset is uncompressed PCM 16-bit little-endian WAV
//! (mono or stereo, mostly 22050 Hz, with 32000/44100 Hz files present). This
//! module validates the RIFF header and `fmt ` / `data` chunks, exposes
//! duration/frame count and interleaved `i16` samples, and provides a
//! header-only probe for large music files.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::error::{AudioError, AudioResult};

/// WAVE format tag for uncompressed PCM.
pub const PCM_FORMAT_TAG: u16 = 1;
/// Required bits per sample for the shipped assets.
pub const PCM16_BITS_PER_SAMPLE: u16 = 16;

/// Header information for one PCM16 WAV file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WavHeader {
    /// WAVE format tag (always `1` for accepted files).
    pub format_tag: u16,
    /// Channel count (`1` mono or `2` stereo).
    pub channels: u16,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Byte rate from the `fmt ` chunk.
    pub byte_rate: u32,
    /// Block alignment in bytes (`channels * 2`).
    pub block_align: u16,
    /// Bits per sample (always `16` for accepted files).
    pub bits_per_sample: u16,
    /// Byte offset of the `data` chunk payload.
    pub data_offset: u64,
    /// Byte length of the `data` chunk payload.
    pub data_size: u32,
    /// Number of sample frames (one frame = one sample per channel).
    pub frames: usize,
    /// Duration in milliseconds, rounded to nearest.
    pub duration_ms: u64,
}

/// Decoded PCM16 WAV file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WavFile {
    /// WAVE format tag (`1` for PCM).
    pub format_tag: u16,
    /// Channel count (`1` or `2`).
    pub channels: u16,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Byte rate from the `fmt ` chunk.
    pub byte_rate: u32,
    /// Block alignment in bytes.
    pub block_align: u16,
    /// Bits per sample (`16`).
    pub bits_per_sample: u16,
    /// Number of sample frames.
    pub frames: usize,
    /// Interleaved signed 16-bit PCM samples in frame order.
    pub samples: Vec<i16>,
    /// Byte offset of the `data` chunk payload.
    pub data_offset: usize,
    /// Byte length of the `data` chunk payload.
    pub data_size: usize,
    /// Duration in milliseconds, rounded to nearest.
    pub duration_ms: u64,
}

impl WavFile {
    /// Parse WAV bytes, including all samples.
    pub fn parse(bytes: &[u8]) -> AudioResult<Self> {
        let layout = scan_bytes(bytes)?;
        let data = &bytes[layout.data_offset..layout.data_offset + layout.data_size];
        let mut samples = Vec::with_capacity(data.len() / 2);
        for pair in data.chunks_exact(2) {
            samples.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        Ok(Self {
            format_tag: layout.fmt.format_tag,
            channels: layout.fmt.channels,
            sample_rate: layout.fmt.sample_rate,
            byte_rate: layout.fmt.byte_rate,
            block_align: layout.fmt.block_align,
            bits_per_sample: layout.fmt.bits_per_sample,
            frames: layout.frames,
            samples,
            data_offset: layout.data_offset,
            data_size: layout.data_size,
            duration_ms: layout.duration_ms,
        })
    }

    /// Return header-only information for this file.
    pub fn header(&self) -> WavHeader {
        WavHeader {
            format_tag: self.format_tag,
            channels: self.channels,
            sample_rate: self.sample_rate,
            byte_rate: self.byte_rate,
            block_align: self.block_align,
            bits_per_sample: self.bits_per_sample,
            data_offset: self.data_offset as u64,
            data_size: self.data_size as u32,
            frames: self.frames,
            duration_ms: self.duration_ms,
        }
    }

    /// Return the raw interleaved samples.
    pub fn raw_samples(&self) -> &[i16] {
        &self.samples
    }

    /// Return the sample for one frame and channel, if in range.
    pub fn sample(&self, frame: usize, channel: usize) -> Option<i16> {
        if frame >= self.frames || channel >= usize::from(self.channels) {
            return None;
        }
        self.samples
            .get(frame * usize::from(self.channels) + channel)
            .copied()
    }
}

/// Parse WAV bytes and return only the header and duration.
pub fn parse_wav_header(bytes: &[u8]) -> AudioResult<WavHeader> {
    let layout = scan_bytes(bytes)?;
    Ok(layout.into_header())
}

/// Read and parse a WAV file, including samples.
pub fn read_wav(path: &Path) -> AudioResult<WavFile> {
    let bytes = std::fs::read(path)
        .map_err(|err| AudioError::with_path(path, format!("read failed: {err}")))?;
    WavFile::parse(&bytes).map_err(|err| AudioError::with_path(path, err.message))
}

/// Probe a WAV file header without loading sample data.
pub fn read_wav_header(path: &Path) -> AudioResult<WavHeader> {
    probe_file(path).map_err(|err| {
        if err.path.is_some() {
            err
        } else {
            AudioError::with_path(path, err.message)
        }
    })
}

fn probe_file(path: &Path) -> AudioResult<WavHeader> {
    let mut file = File::open(path)
        .map_err(|err| AudioError::with_path(path, format!("open failed: {err}")))?;
    let file_len = file
        .metadata()
        .map_err(|err| AudioError::with_path(path, format!("metadata failed: {err}")))?
        .len();
    if file_len < 12 {
        return Err(AudioError::new(format!(
            "truncated WAV file: need at least 12 bytes, file has {file_len}"
        )));
    }
    let mut riff = [0u8; 12];
    file.read_exact(&mut riff)
        .map_err(|err| AudioError::new(format!("failed to read RIFF header: {err}")))?;
    if &riff[0..4] != b"RIFF" {
        return Err(AudioError::new(format!(
            "invalid RIFF signature: expected 'RIFF', found {:?}",
            String::from_utf8_lossy(&riff[0..4])
        )));
    }
    if &riff[8..12] != b"WAVE" {
        return Err(AudioError::new(format!(
            "invalid WAVE form type: expected 'WAVE', found {:?}",
            String::from_utf8_lossy(&riff[8..12])
        )));
    }
    let riff_size = u32::from_le_bytes([riff[4], riff[5], riff[6], riff[7]]) as u64;
    let declared = riff_size
        .checked_add(8)
        .ok_or_else(|| AudioError::new("RIFF size overflows"))?;
    if declared > file_len {
        return Err(AudioError::new(format!(
            "truncated WAV file: RIFF header declares {declared} bytes, file has {file_len} bytes"
        )));
    }

    let mut fmt: Option<FmtChunk> = None;
    let mut data: Option<(u64, u32)> = None;
    let mut pos = 12u64;
    while pos < declared {
        if declared - pos < 8 {
            return Err(AudioError::new(format!(
                "truncated WAV chunk header at offset {pos}: {} byte(s) left",
                declared - pos
            )));
        }
        file.seek(SeekFrom::Start(pos))
            .map_err(|err| AudioError::new(format!("seek failed at offset {pos}: {err}")))?;
        let mut chunk = [0u8; 8];
        file.read_exact(&mut chunk).map_err(|err| {
            AudioError::new(format!("failed to read chunk header at {pos}: {err}"))
        })?;
        let id = [chunk[0], chunk[1], chunk[2], chunk[3]];
        let size = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let data_start = pos + 8;
        let data_end = data_start.checked_add(u64::from(size)).ok_or_else(|| {
            AudioError::new(format!("WAV chunk at offset {pos} overflows file size"))
        })?;
        if data_end > declared {
            return Err(AudioError::new(format!(
                "WAV chunk '{}' at offset {pos} (size {size}) extends past RIFF end {declared}",
                chunk_name(id)
            )));
        }
        if &id == b"fmt " {
            if size < 16 {
                return Err(AudioError::new(format!(
                    "fmt chunk is too short: {size} bytes, need at least 16"
                )));
            }
            let mut fmt_bytes = [0u8; 16];
            file.read_exact(&mut fmt_bytes)
                .map_err(|err| AudioError::new(format!("failed to read fmt chunk: {err}")))?;
            fmt = Some(parse_fmt_chunk(&fmt_bytes)?);
        } else if &id == b"data" && data.is_none() {
            data = Some((data_start, size));
        }
        let padded = data_end + u64::from(size & 1);
        pos = if padded > declared { declared } else { padded };
    }

    let fmt = fmt.ok_or_else(|| AudioError::new("missing fmt chunk"))?;
    let (data_offset, data_size) = data.ok_or_else(|| AudioError::new("missing data chunk"))?;
    validate_data_size(&fmt, u64::from(data_size))?;
    let frames = u64::from(data_size) / u64::from(fmt.block_align);
    Ok(WavHeader {
        format_tag: fmt.format_tag,
        channels: fmt.channels,
        sample_rate: fmt.sample_rate,
        byte_rate: fmt.byte_rate,
        block_align: fmt.block_align,
        bits_per_sample: fmt.bits_per_sample,
        data_offset,
        data_size,
        frames: frames as usize,
        duration_ms: duration_ms(frames, u64::from(fmt.sample_rate)),
    })
}

#[derive(Debug, Clone, Copy)]
struct FmtChunk {
    format_tag: u16,
    channels: u16,
    sample_rate: u32,
    byte_rate: u32,
    block_align: u16,
    bits_per_sample: u16,
}

struct WavLayout {
    fmt: FmtChunk,
    data_offset: usize,
    data_size: usize,
    frames: usize,
    duration_ms: u64,
}

impl WavLayout {
    fn into_header(self) -> WavHeader {
        WavHeader {
            format_tag: self.fmt.format_tag,
            channels: self.fmt.channels,
            sample_rate: self.fmt.sample_rate,
            byte_rate: self.fmt.byte_rate,
            block_align: self.fmt.block_align,
            bits_per_sample: self.fmt.bits_per_sample,
            data_offset: self.data_offset as u64,
            data_size: self.data_size as u32,
            frames: self.frames,
            duration_ms: self.duration_ms,
        }
    }
}

fn scan_bytes(bytes: &[u8]) -> AudioResult<WavLayout> {
    if bytes.len() < 12 {
        return Err(AudioError::new(format!(
            "truncated WAV file: need at least 12 bytes, got {}",
            bytes.len()
        )));
    }
    if &bytes[0..4] != b"RIFF" {
        return Err(AudioError::new(format!(
            "invalid RIFF signature: expected 'RIFF', found {:?}",
            String::from_utf8_lossy(&bytes[0..4])
        )));
    }
    if &bytes[8..12] != b"WAVE" {
        return Err(AudioError::new(format!(
            "invalid WAVE form type: expected 'WAVE', found {:?}",
            String::from_utf8_lossy(&bytes[8..12])
        )));
    }
    let riff_size = le_u32(bytes, 4) as usize;
    let declared = riff_size
        .checked_add(8)
        .ok_or_else(|| AudioError::new("RIFF size overflows"))?;
    if declared > bytes.len() {
        return Err(AudioError::new(format!(
            "truncated WAV file: RIFF header declares {declared} bytes, file has {} bytes",
            bytes.len()
        )));
    }

    let mut fmt: Option<FmtChunk> = None;
    let mut data: Option<(usize, usize)> = None;
    let mut pos = 12usize;
    while pos < declared {
        if declared - pos < 8 {
            return Err(AudioError::new(format!(
                "truncated WAV chunk header at offset {pos}: {} byte(s) left",
                declared - pos
            )));
        }
        let id = [bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]];
        let size = le_u32(bytes, pos + 4) as usize;
        let data_start = pos + 8;
        let data_end = data_start.checked_add(size).ok_or_else(|| {
            AudioError::new(format!("WAV chunk at offset {pos} overflows file size"))
        })?;
        if data_end > declared {
            return Err(AudioError::new(format!(
                "WAV chunk '{}' at offset {pos} (size {size}) extends past RIFF end {declared}",
                chunk_name(id)
            )));
        }
        if &id == b"fmt " {
            if size < 16 {
                return Err(AudioError::new(format!(
                    "fmt chunk is too short: {size} bytes, need at least 16"
                )));
            }
            fmt = Some(parse_fmt_chunk(&bytes[data_start..data_start + 16])?);
        } else if &id == b"data" && data.is_none() {
            data = Some((data_start, size));
        }
        let padded = data_end + (size & 1);
        pos = if padded > declared { declared } else { padded };
    }

    let fmt = fmt.ok_or_else(|| AudioError::new("missing fmt chunk"))?;
    let (data_offset, data_size) = data.ok_or_else(|| AudioError::new("missing data chunk"))?;
    validate_data_size(&fmt, data_size as u64)?;
    let frames = data_size / usize::from(fmt.block_align);
    Ok(WavLayout {
        fmt,
        data_offset,
        data_size,
        frames,
        duration_ms: duration_ms(frames as u64, u64::from(fmt.sample_rate)),
    })
}

fn parse_fmt_chunk(bytes: &[u8]) -> AudioResult<FmtChunk> {
    let fmt = FmtChunk {
        format_tag: u16::from_le_bytes([bytes[0], bytes[1]]),
        channels: u16::from_le_bytes([bytes[2], bytes[3]]),
        sample_rate: le_u32(bytes, 4),
        byte_rate: le_u32(bytes, 8),
        block_align: u16::from_le_bytes([bytes[12], bytes[13]]),
        bits_per_sample: u16::from_le_bytes([bytes[14], bytes[15]]),
    };
    if fmt.format_tag != PCM_FORMAT_TAG {
        return Err(AudioError::new(format!(
            "unsupported WAV format tag {}: PCM (1) is required",
            fmt.format_tag
        )));
    }
    if fmt.channels == 0 {
        return Err(AudioError::new(
            "invalid WAV fmt chunk: channel count is zero",
        ));
    }
    if fmt.channels > 2 {
        return Err(AudioError::new(format!(
            "unsupported WAV channel count {}: only mono and stereo are supported",
            fmt.channels
        )));
    }
    if fmt.sample_rate == 0 {
        return Err(AudioError::new(
            "invalid WAV fmt chunk: sample rate is zero",
        ));
    }
    if fmt.bits_per_sample != PCM16_BITS_PER_SAMPLE {
        return Err(AudioError::new(format!(
            "unsupported WAV bits per sample {}: PCM16 is required",
            fmt.bits_per_sample
        )));
    }
    let expected_align = fmt.channels * 2;
    if fmt.block_align != expected_align {
        return Err(AudioError::new(format!(
            "invalid WAV fmt chunk: block align {} does not match {} channel(s) of 16-bit samples (expected {expected_align})",
            fmt.block_align, fmt.channels
        )));
    }
    let expected_rate = fmt
        .sample_rate
        .checked_mul(u32::from(fmt.block_align))
        .ok_or_else(|| AudioError::new("invalid WAV fmt chunk: byte rate overflows"))?;
    if fmt.byte_rate != expected_rate {
        return Err(AudioError::new(format!(
            "invalid WAV fmt chunk: byte rate {} does not match sample rate {} * block align {} (expected {expected_rate})",
            fmt.byte_rate, fmt.sample_rate, fmt.block_align
        )));
    }
    Ok(fmt)
}

fn validate_data_size(fmt: &FmtChunk, data_size: u64) -> AudioResult<()> {
    let align = u64::from(fmt.block_align);
    if data_size % align != 0 {
        return Err(AudioError::new(format!(
            "invalid WAV data chunk: {data_size} bytes is not a multiple of block align {align}"
        )));
    }
    Ok(())
}

fn duration_ms(frames: u64, sample_rate: u64) -> u64 {
    if sample_rate == 0 {
        return 0;
    }
    ((u128::from(frames) * 1000 + u128::from(sample_rate) / 2) / u128::from(sample_rate)) as u64
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn chunk_name(id: [u8; 4]) -> String {
    let text: String = id
        .into_iter()
        .map(|byte| {
            if byte.is_ascii_graphic() {
                byte as char
            } else {
                '?'
            }
        })
        .collect();
    text
}
