//! `wavs.dat` and `wsfx.dat` sound tables.
//!
//! `wavs.dat` maps numeric/symbolic sound IDs to WAV basenames with a volume
//! scale and a second legacy integer. `wsfx.dat` lists world sound effects by
//! area and level with a random frequency, a mode, and a volume percent.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use super::error::{AudioError, AudioResult};

/// Shipped `wavs.dat` row count (indices `0..782`).
pub const WAVS_DAT_ROW_COUNT: usize = 783;
/// Shipped `wsfx.dat` record count.
pub const WSFX_DAT_RECORD_COUNT: usize = 378;
/// Shipped `wavs.dat` non-`none` files absent from `data/wavs/`.
pub const KNOWN_MISSING_WAV_FILES: &[&str] = &["ig_106.wav", "m-f-ex1.wav", "scaree.wav"];
/// Shipped script-referenced music files absent from `data/wavs/music/`.
pub const KNOWN_MISSING_MUSIC_FILES: &[&str] =
    &["rpg13.wav", "rpg25.wav", "rpg29.wav", "rpg32.wav"];
/// World sound effect playback mode from `wsfx.dat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsfxMode {
    /// Mode `0`: triggers on cell/area entry.
    Emitter,
    /// Mode `1`: waits a random delay in `0..freq*1000` ms, then plays.
    Random,
    /// Mode `2`: ambient loop/retrigger with a 5 s cooldown.
    Ambient,
}

impl WsfxMode {
    /// Parse a mode integer (`0`, `1`, or `2`).
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Emitter),
            1 => Some(Self::Random),
            2 => Some(Self::Ambient),
            _ => None,
        }
    }

    /// Return the integer code used in `wsfx.dat`.
    pub fn code(self) -> i32 {
        match self {
            Self::Emitter => 0,
            Self::Random => 1,
            Self::Ambient => 2,
        }
    }

    /// Return a short stable name for reports and tests.
    pub fn name(self) -> &'static str {
        match self {
            Self::Emitter => "emitter",
            Self::Random => "random",
            Self::Ambient => "ambient",
        }
    }
}

/// One row of `wavs.dat`.
#[derive(Debug, Clone, PartialEq)]
pub struct WavEntry {
    /// Zero-based row order in the file.
    pub row: usize,
    /// Leading decimal index from the first token, when present.
    pub index: Option<u32>,
    /// Symbolic sound ID (for example `WAV_DOORLOCKED` or `UI_DROP_TO_WORLD`).
    pub id: String,
    /// WAV basename under `data/wavs/`, or `None` when the row says `none`.
    pub wav_file: Option<String>,
    /// Volume scale stored as a float.
    pub volume: f32,
    /// Legacy second numeric column stored as an integer.
    pub second: i32,
    /// One-based source line number.
    pub line: usize,
}

impl WavEntry {
    /// Return `true` when this row has no audio file (`none`).
    pub fn is_silent(&self) -> bool {
        self.wav_file.is_none()
    }
}

/// Parsed `wavs.dat` table with case-insensitive lookups.
#[derive(Debug, Clone, PartialEq)]
pub struct WavTable {
    entries: Vec<WavEntry>,
    by_id: HashMap<String, usize>,
    by_file: HashMap<String, Vec<usize>>,
}

impl WavTable {
    /// Parse `wavs.dat` bytes.
    pub fn parse(bytes: &[u8]) -> AudioResult<Self> {
        let text = decode_text(bytes, "wavs.dat")?;
        parse_wavs_text(&text)
    }

    /// Parse a `wavs.dat` string.
    pub fn parse_str(text: &str) -> AudioResult<Self> {
        parse_wavs_text(text)
    }

    /// Return all rows in file order.
    pub fn entries(&self) -> &[WavEntry] {
        &self.entries
    }

    /// Number of rows.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Return `true` when no rows are present.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up a row by symbolic ID, case-insensitively.
    pub fn lookup_id(&self, id: &str) -> Option<&WavEntry> {
        let key = id.trim().to_ascii_lowercase();
        self.by_id.get(&key).and_then(|&row| self.entries.get(row))
    }

    /// Look up the first row using a WAV basename, case-insensitively.
    pub fn lookup_file(&self, file_name: &str) -> Option<&WavEntry> {
        let key = file_name.trim().to_ascii_lowercase();
        let row = *self.by_file.get(&key)?.first()?;
        self.entries.get(row)
    }

    /// Return every row using a WAV basename, case-insensitively.
    pub fn entries_for_file(&self, file_name: &str) -> Vec<&WavEntry> {
        let key = file_name.trim().to_ascii_lowercase();
        self.by_file
            .get(&key)
            .map(|rows| {
                rows.iter()
                    .filter_map(|&row| self.entries.get(row))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Return the volume scale for a WAV basename, when a row references it.
    pub fn volume_for_file(&self, file_name: &str) -> Option<f32> {
        self.lookup_file(file_name).map(|entry| entry.volume)
    }

    /// Return rows whose referenced file is absent from `wavs_dir`
    /// (case-insensitive comparison). `none` rows are not reported.
    pub fn missing_files_in_dir(&self, wavs_dir: &Path) -> AudioResult<Vec<WavEntry>> {
        let present = directory_lowercase_set(wavs_dir)?;
        let mut missing = Vec::new();
        for entry in &self.entries {
            let Some(file) = &entry.wav_file else {
                continue;
            };
            if !present.contains(&file.to_ascii_lowercase()) {
                missing.push(entry.clone());
            }
        }
        Ok(missing)
    }
}

fn parse_wavs_text(text: &str) -> AudioResult<WavTable> {
    let mut entries = Vec::new();
    let mut by_id = HashMap::new();
    let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();

    for (line_index, raw_line) in text.split('\n').enumerate() {
        let line_no = line_index + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        let content = line.split("//").next().unwrap_or("");
        let content = content.trim();
        if content.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = content.split_whitespace().collect();
        if tokens.len() < 4 {
            return Err(AudioError::new(format!(
                "wavs.dat line {line_no}: expected at least 4 fields (<id> <wavfile> <volume> <second>), found {}",
                tokens.len()
            )));
        }

        let first = tokens[0];
        let digit_len = first
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let index = if digit_len > 0 {
            let parsed = first[..digit_len].parse::<u32>().map_err(|_| {
                AudioError::new(format!(
                    "wavs.dat line {line_no}: invalid numeric index '{}'",
                    &first[..digit_len]
                ))
            })?;
            Some(parsed)
        } else {
            None
        };
        let id = &first[digit_len..];
        if id.is_empty() {
            return Err(AudioError::new(format!(
                "wavs.dat line {line_no}: missing symbolic sound ID in '{}'",
                tokens[0]
            )));
        }

        let wav_file = if tokens[1].eq_ignore_ascii_case("none") {
            None
        } else {
            Some(tokens[1].to_owned())
        };

        let volume = tokens[2].parse::<f32>().map_err(|_| {
            AudioError::new(format!(
                "wavs.dat line {line_no}: invalid volume '{}'",
                tokens[2]
            ))
        })?;
        if !volume.is_finite() || volume < 0.0 {
            return Err(AudioError::new(format!(
                "wavs.dat line {line_no}: volume '{}' must be a finite non-negative number",
                tokens[2]
            )));
        }

        let second = tokens[3].parse::<i32>().map_err(|_| {
            AudioError::new(format!(
                "wavs.dat line {line_no}: invalid second value '{}'",
                tokens[3]
            ))
        })?;

        let row = entries.len();
        let entry = WavEntry {
            row,
            index,
            id: id.to_owned(),
            wav_file: wav_file.clone(),
            volume,
            second,
            line: line_no,
        };
        by_id.entry(id.to_ascii_lowercase()).or_insert(row);
        if let Some(file) = wav_file {
            by_file
                .entry(file.to_ascii_lowercase())
                .or_default()
                .push(row);
        }
        entries.push(entry);
    }

    Ok(WavTable {
        entries,
        by_id,
        by_file,
    })
}

/// One record of `wsfx.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsfxRecord {
    /// Zero-based record order in the file.
    pub row: usize,
    /// WAV basename under `data/wavs/`.
    pub wav: String,
    /// Area name, for example `fire`, `water`, or `all`.
    pub area: String,
    /// Level name, for example `ash`, `eriv`, or `hadesrim`.
    pub level: String,
    /// Random frequency in seconds for random mode (mode `1`).
    pub freq: i32,
    /// Playback mode.
    pub mode: WsfxMode,
    /// Volume percent in `0..=100`.
    pub volume: i32,
    /// One-based source line number.
    pub line: usize,
}

impl WsfxRecord {
    /// Return the volume as a normalized `percent * 0.01` scale.
    pub fn volume_scale(&self) -> f32 {
        self.volume as f32 * 0.01
    }
}

/// Mode counts for a parsed `wsfx.dat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WsfxModeCounts {
    pub emitter: usize,
    pub random: usize,
    pub ambient: usize,
}

/// Parsed `wsfx.dat` table with case-insensitive lookups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsfxTable {
    declared_count: u32,
    records: Vec<WsfxRecord>,
}

impl WsfxTable {
    /// Parse `wsfx.dat` bytes.
    pub fn parse(bytes: &[u8]) -> AudioResult<Self> {
        let text = decode_text(bytes, "wsfx.dat")?;
        parse_wsfx_text(&text)
    }

    /// Parse a `wsfx.dat` string.
    pub fn parse_str(text: &str) -> AudioResult<Self> {
        parse_wsfx_text(text)
    }

    /// Header count declared on the first line.
    pub fn declared_count(&self) -> u32 {
        self.declared_count
    }

    /// All records in file order.
    pub fn records(&self) -> &[WsfxRecord] {
        &self.records
    }

    /// Number of records.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Return `true` when no records are present.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Return records matching a level name, case-insensitively.
    pub fn lookup_by_level(&self, level: &str) -> Vec<&WsfxRecord> {
        self.records
            .iter()
            .filter(|record| record.level.eq_ignore_ascii_case(level))
            .collect()
    }

    /// Return records matching an area name, case-insensitively.
    pub fn lookup_by_area(&self, area: &str) -> Vec<&WsfxRecord> {
        self.records
            .iter()
            .filter(|record| record.area.eq_ignore_ascii_case(area))
            .collect()
    }

    /// Return records matching both level and area, case-insensitively.
    pub fn lookup(&self, level: &str, area: &str) -> Vec<&WsfxRecord> {
        self.records
            .iter()
            .filter(|record| {
                record.level.eq_ignore_ascii_case(level) && record.area.eq_ignore_ascii_case(area)
            })
            .collect()
    }

    /// Return records using a WAV basename, case-insensitively.
    pub fn lookup_by_wav(&self, wav: &str) -> Vec<&WsfxRecord> {
        self.records
            .iter()
            .filter(|record| record.wav.eq_ignore_ascii_case(wav))
            .collect()
    }

    /// Count records by mode.
    pub fn mode_counts(&self) -> WsfxModeCounts {
        let mut counts = WsfxModeCounts::default();
        for record in &self.records {
            match record.mode {
                WsfxMode::Emitter => counts.emitter += 1,
                WsfxMode::Random => counts.random += 1,
                WsfxMode::Ambient => counts.ambient += 1,
            }
        }
        counts
    }

    /// Return records whose WAV file is absent from `wavs_dir`
    /// (case-insensitive comparison).
    pub fn missing_files_in_dir(&self, wavs_dir: &Path) -> AudioResult<Vec<WsfxRecord>> {
        let present = directory_lowercase_set(wavs_dir)?;
        Ok(self
            .records
            .iter()
            .filter(|record| !present.contains(&record.wav.to_ascii_lowercase()))
            .cloned()
            .collect())
    }
}

fn parse_wsfx_text(text: &str) -> AudioResult<WsfxTable> {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    for (line_index, raw_line) in text.split('\n').enumerate() {
        let line_no = line_index + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        let content = line.split("//").next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        lines.push((line_no, content));
    }

    let Some((header_line, header_text)) = lines.first().copied() else {
        return Err(AudioError::new("wsfx.dat is empty: missing header count"));
    };
    let declared_count = header_text.parse::<u32>().map_err(|_| {
        AudioError::new(format!(
            "wsfx.dat line {header_line}: invalid header count '{header_text}'"
        ))
    })?;

    let mut records = Vec::new();
    for (line_no, content) in lines.iter().copied().skip(1) {
        let tokens: Vec<&str> = content.split_whitespace().collect();
        if tokens.len() != 6 {
            return Err(AudioError::new(format!(
                "wsfx.dat line {line_no}: expected 6 fields (<wav> <area> <level> <freq> <mode> <volume>), found {}",
                tokens.len()
            )));
        }
        let freq = tokens[3].parse::<i32>().map_err(|_| {
            AudioError::new(format!(
                "wsfx.dat line {line_no}: invalid freq '{}'",
                tokens[3]
            ))
        })?;
        if freq < 0 {
            return Err(AudioError::new(format!(
                "wsfx.dat line {line_no}: freq {freq} must not be negative"
            )));
        }
        let mode_code = tokens[4].parse::<i32>().map_err(|_| {
            AudioError::new(format!(
                "wsfx.dat line {line_no}: invalid mode '{}'",
                tokens[4]
            ))
        })?;
        let mode = WsfxMode::from_code(mode_code).ok_or_else(|| {
            AudioError::new(format!(
                "wsfx.dat line {line_no}: invalid mode {mode_code} (expected 0 emitter, 1 random, or 2 ambient)"
            ))
        })?;
        let volume = tokens[5].parse::<i32>().map_err(|_| {
            AudioError::new(format!(
                "wsfx.dat line {line_no}: invalid volume '{}'",
                tokens[5]
            ))
        })?;
        if !(0..=100).contains(&volume) {
            return Err(AudioError::new(format!(
                "wsfx.dat line {line_no}: volume {volume} is outside 0..=100"
            )));
        }
        records.push(WsfxRecord {
            row: records.len(),
            wav: tokens[0].to_owned(),
            area: tokens[1].to_owned(),
            level: tokens[2].to_owned(),
            freq,
            mode,
            volume,
            line: line_no,
        });
    }

    if records.len() != declared_count as usize {
        return Err(AudioError::new(format!(
            "wsfx.dat header count {declared_count} does not match {} record row(s)",
            records.len()
        )));
    }

    Ok(WsfxTable {
        declared_count,
        records,
    })
}

fn decode_text(bytes: &[u8], file_name: &str) -> AudioResult<String> {
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| AudioError::new(format!("{file_name} is not valid UTF-8/ASCII")))
}

fn directory_lowercase_set(dir: &Path) -> AudioResult<HashSet<String>> {
    let entries = fs::read_dir(dir)
        .map_err(|err| AudioError::with_path(dir, format!("read_dir failed: {err}")))?;
    let mut present = HashSet::new();
    for entry in entries {
        let entry = entry
            .map_err(|err| AudioError::with_path(dir, format!("directory entry failed: {err}")))?;
        if let Some(name) = entry.file_name().to_str() {
            present.insert(name.to_ascii_lowercase());
        }
    }
    Ok(present)
}
