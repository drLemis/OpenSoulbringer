//! Voice line naming and multi-part progress.
//!
//! The engine plays voice files from `data/wavs/vo/<language>/` named
//! `<line-id><part-letter>.wav`. The first part is `a`, then `b`, `c`, and so
//! on. This module never opens or plays audio; it exposes the expected path
//! and an injectable part-count table.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::error::DialogueError;
use super::text::is_valid_key;

/// Default voice language directory used when no language is configured.
pub const DEFAULT_VOICE_LANGUAGE: &str = "english";

/// Maximum number of voice parts for one line (`a` through `z`).
pub const MAX_VOICE_PARTS: u8 = 26;

/// Maximum number of characters displayed in one voice/subtitle part.
///
/// The original dialogue text object constructor (`0x4559d0`) initializes its
/// chunk width field (`+0x7c`) to `0xc8` (200). `0x621af4` splits the remaining
/// localized text into a chunk of at most this many characters.
pub const VOICE_SUBTITLE_CHUNK_CHARS: usize = 200;

/// Split localized dialogue text into subtitle/voice parts.
///
/// This mirrors the original chunker in `0x621af4`:
/// 1. Use the 200-character window from the current offset. If the window
///    passes the end of the text, the remainder is one part.
/// 2. When fewer than 10 characters would remain after the window, snap the
///    window to the last character so a short tail is not split off.
/// 3. Split after the last `.` in the window, else after the last
///    `,`, `?`, or `!`, else after the last space, else at the window edge.
///
/// Every chunk maps to voice file `<line-id><part-letter>.wav`. An empty text
/// produces one empty part so callers always have a part `a`.
pub fn split_subtitle_parts(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let length = chars.len();
    if length == 0 {
        return vec![String::new()];
    }
    let mut parts = Vec::new();
    let mut start = 0usize;
    while start < length {
        let candidate = start + VOICE_SUBTITLE_CHUNK_CHARS;
        let end = if candidate > length {
            length - 1
        } else {
            let limit = if length < candidate + 10 {
                length - 1
            } else {
                candidate
            };
            if let Some(index) = last_char_in(&chars, start, limit, '.') {
                index
            } else if let Some(index) = last_any_char_in(&chars, start, limit, &[',', '?', '!']) {
                index
            } else if let Some(index) = last_char_in(&chars, start, limit, ' ') {
                index
            } else {
                limit
            }
        };
        parts.push(chars[start..=end].iter().collect());
        start = end + 1;
    }
    parts
}

fn last_char_in(chars: &[char], start: usize, limit: usize, wanted: char) -> Option<usize> {
    (start..=limit).rev().find(|&index| chars[index] == wanted)
}

fn last_any_char_in(chars: &[char], start: usize, limit: usize, wanted: &[char]) -> Option<usize> {
    (start..=limit)
        .rev()
        .find(|&index| wanted.contains(&chars[index]))
}

/// Return the part letter for a zero-based part index (`0 -> 'a'`).
pub fn part_letter(index: usize) -> Option<char> {
    if index < usize::from(MAX_VOICE_PARTS) {
        Some(char::from(b'a' + index as u8))
    } else {
        None
    }
}

/// Return the expected voice file name `<line-id><letter>.wav`.
pub fn voice_file_name(line_id: &str, part: char) -> String {
    format!("{line_id}{part}.wav")
}

/// Return the expected voice path relative to the game root:
/// `data/wavs/vo/<language>/<line-id><letter>.wav`.
pub fn voice_file_path(language: &str, line_id: &str, part: char) -> PathBuf {
    Path::new("data")
        .join("wavs")
        .join("vo")
        .join(language)
        .join(voice_file_name(line_id, part))
}

/// Injectable map from line ID to number of voice parts.
///
/// Lines not present in the map have one part. [`VoicePartMap::from_voice_dir`]
/// scans a directory of exported `.wav` files without playing audio.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoicePartMap {
    parts: BTreeMap<String, u8>,
}

impl VoicePartMap {
    /// Create an empty map; every line has one part.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the number of parts for one 6-character line ID.
    pub fn insert(&mut self, line_id: &str, count: u8) -> Result<(), DialogueError> {
        if !is_valid_key(line_id) {
            return Err(DialogueError::InvalidKey {
                field: "line id",
                value: line_id.to_owned(),
            });
        }
        if count == 0 || count > MAX_VOICE_PARTS {
            return Err(DialogueError::InvalidVoicePartCount { count });
        }
        self.parts.insert(line_id.to_ascii_lowercase(), count);
        Ok(())
    }

    /// Explicit configured part count for `line_id`, if one was inserted or
    /// scanned. Lines without an entry return `None`.
    pub fn explicit(&self, line_id: &str) -> Option<u8> {
        self.parts.get(&line_id.to_ascii_lowercase()).copied()
    }

    /// Number of parts for `line_id`; default is 1.
    pub fn get(&self, line_id: &str) -> u8 {
        self.explicit(line_id).unwrap_or(1)
    }

    /// Number of configured entries.
    pub fn len(&self) -> usize {
        self.parts.len()
    }

    /// Return true when no line has a configured part count.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Scan a voice directory such as `data/wavs/vo/english` for
    /// `<line-id><letter>.wav` files and infer each line's part count.
    ///
    /// Files that do not have a 6-character alphanumeric line ID followed by a
    /// lowercase/uppercase letter are ignored. No audio is opened or played.
    pub fn from_voice_dir(dir: &Path) -> Result<Self, DialogueError> {
        let entries = fs::read_dir(dir).map_err(|err| DialogueError::Data {
            path: dir.to_path_buf(),
            message: format!("read failed: {err}"),
        })?;
        let mut map = Self::new();
        for entry in entries {
            let entry = entry.map_err(|err| DialogueError::Data {
                path: dir.to_path_buf(),
                message: format!("directory entry failed: {err}"),
            })?;
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                continue;
            };
            let Some(stem) = file_name.strip_suffix(".wav").or_else(|| {
                let lower = file_name.to_ascii_lowercase();
                lower
                    .strip_suffix(".wav")
                    .map(|_| &file_name[..file_name.len() - 4])
            }) else {
                continue;
            };
            let bytes = stem.as_bytes();
            if bytes.len() != 7 {
                continue;
            }
            let Ok(line_id) = std::str::from_utf8(&bytes[..6]) else {
                continue;
            };
            if !is_valid_key(line_id) {
                continue;
            }
            let letter = bytes[6].to_ascii_lowercase();
            if !letter.is_ascii_lowercase() {
                continue;
            }
            let part_count = letter - b'a' + 1;
            let key = line_id.to_ascii_lowercase();
            let current = map.parts.get(&key).copied().unwrap_or(0);
            if part_count > current {
                map.parts.insert(key, part_count);
            }
        }
        Ok(map)
    }
}
