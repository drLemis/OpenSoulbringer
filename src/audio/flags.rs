//! `flags.dat` parser.
//!
//! The original parser is a line-oriented ASCII scanner with `KEY=VALUE`
//! entries. Phase 5.3 needs the `SFX`, `MUSIC`, and `FRONTEND` gates. This
//! module also preserves every line verbatim (including unknown keys, blank
//! lines, comments, BOM, line endings, and a trailing control byte) so callers
//! can round-trip the file without losing unknown settings.

use std::fs;
use std::path::Path;

use super::error::{AudioError, AudioResult};

/// Known boolean flags used by the audio and intro paths.
pub const FLAG_SFX: &str = "SFX";
pub const FLAG_MUSIC: &str = "MUSIC";
pub const FLAG_FRONTEND: &str = "FRONTEND";

/// One physical line from `flags.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagLine {
    /// Line content without its line ending. This is the exact source text.
    pub raw: String,
    /// Line ending (`"\r\n"`, `"\n"`, or `""` for a final line without one).
    pub ending: String,
    /// Parsed key when the line is a `KEY=VALUE` entry.
    pub key: Option<String>,
    /// Parsed value when the line is a `KEY=VALUE` entry.
    pub value: Option<String>,
}

impl FlagLine {
    /// Return the trimmed key/value pair, if this line has one.
    pub fn key_value(&self) -> Option<(&str, &str)> {
        Some((self.key.as_deref()?, self.value.as_deref()?))
    }
}

/// Parsed `flags.dat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagsFile {
    /// All physical lines in source order.
    pub lines: Vec<FlagLine>,
    /// Parsed `SFX` value. Missing or malformed values behave as `0`.
    pub sfx: i32,
    /// Parsed `MUSIC` value. Missing or malformed values behave as `0`.
    pub music: i32,
    /// Parsed `FRONTEND` value. Missing or malformed values behave as `0`.
    pub frontend: i32,
}

impl FlagsFile {
    /// Parse `flags.dat` bytes.
    pub fn parse(bytes: &[u8]) -> AudioResult<Self> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| AudioError::new("flags.dat is not valid UTF-8/ASCII"))?;
        Ok(parse_flags_text(text))
    }

    /// Parse a `flags.dat` string.
    pub fn parse_str(text: &str) -> Self {
        parse_flags_text(text)
    }

    /// Look up a key case-insensitively and return its raw value.
    pub fn get(&self, key: &str) -> Option<&str> {
        let wanted = key.to_ascii_uppercase();
        self.lines.iter().find_map(|line| {
            let (line_key, value) = line.key_value()?;
            if line_key.eq_ignore_ascii_case(&wanted) {
                Some(value)
            } else {
                None
            }
        })
    }

    /// Look up an integer setting by key, case-insensitively.
    pub fn get_i32(&self, key: &str) -> Option<i32> {
        self.get(key).and_then(parse_int)
    }

    /// Return `true` when the `SFX` gate is non-zero.
    pub fn sfx_enabled(&self) -> bool {
        self.sfx != 0
    }

    /// Return `true` when the `MUSIC` gate is non-zero.
    pub fn music_enabled(&self) -> bool {
        self.music != 0
    }

    /// Return `true` when the `FRONTEND` gate is non-zero (intro trigger).
    pub fn frontend_enabled(&self) -> bool {
        self.frontend != 0
    }

    /// Return `true` when the original sound subsystem would initialize.
    ///
    /// `InitSFX` returns before DirectSound setup only when both `SFX` and
    /// `MUSIC` are zero. Voice playback checks the initialized flag, not `SFX`.
    pub fn audio_initialized(&self) -> bool {
        self.sfx_enabled() || self.music_enabled()
    }

    /// Return `true` when voice playback is available.
    pub fn voice_enabled(&self) -> bool {
        self.audio_initialized()
    }

    /// Reconstruct the exact file text, including unknown lines and endings.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for line in &self.lines {
            out.push_str(&line.raw);
            out.push_str(&line.ending);
        }
        out
    }
}

fn parse_flags_text(text: &str) -> FlagsFile {
    let mut lines = Vec::new();
    let mut sfx = 0;
    let mut music = 0;
    let mut frontend = 0;

    let mut rest = text;
    while !rest.is_empty() {
        let (segment, next) = match rest.find('\n') {
            Some(index) => {
                let (before, after) = rest.split_at(index + 1);
                (before, after)
            }
            None => (rest, ""),
        };
        let (raw, ending) = if let Some(no_lf) = segment.strip_suffix('\n') {
            if let Some(no_cr) = no_lf.strip_suffix('\r') {
                (no_cr, "\r\n")
            } else {
                (no_lf, "\n")
            }
        } else {
            (segment, "")
        };

        let trimmed = raw.trim_start_matches('\u{feff}').trim();
        let (key, value) = if trimmed.is_empty() || trimmed.starts_with("//") {
            (None, None)
        } else if let Some(eq) = trimmed.find('=') {
            let key = trimmed[..eq].trim();
            let value = trimmed[eq + 1..].trim();
            if key.is_empty() {
                (None, None)
            } else {
                (Some(key.to_owned()), Some(value.to_owned()))
            }
        } else {
            (None, None)
        };

        if let (Some(k), Some(v)) = (&key, &value) {
            if k.eq_ignore_ascii_case(FLAG_SFX) {
                sfx = parse_int(v).unwrap_or(0);
            } else if k.eq_ignore_ascii_case(FLAG_MUSIC) {
                music = parse_int(v).unwrap_or(0);
            } else if k.eq_ignore_ascii_case(FLAG_FRONTEND) {
                frontend = parse_int(v).unwrap_or(0);
            }
        }

        lines.push(FlagLine {
            raw: raw.to_owned(),
            ending: ending.to_owned(),
            key,
            value,
        });
        rest = next;
    }

    FlagsFile {
        lines,
        sfx,
        music,
        frontend,
    }
}

fn parse_int(value: &str) -> Option<i32> {
    let token = value.split_whitespace().next()?;
    token.parse::<i32>().ok()
}

/// Read and parse `flags.dat` from disk.
pub fn load_flags(path: &Path) -> AudioResult<FlagsFile> {
    let bytes =
        fs::read(path).map_err(|err| AudioError::with_path(path, format!("read failed: {err}")))?;
    FlagsFile::parse(&bytes).map_err(|err| AudioError::with_path(path, err.message))
}

/// Return `true` when the intro cutscene should start for this process state.
///
/// The original plays `intro.bik` only when `FRONTEND` is non-zero and keeps a
/// process-local "already skipped/played" flag that is not saved.
pub fn should_play_intro(flags: &FlagsFile, intro_already_played: bool) -> bool {
    flags.frontend_enabled() && !intro_already_played
}
