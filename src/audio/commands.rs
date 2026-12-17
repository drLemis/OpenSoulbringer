//! Script-facing audio command and predicate handling.
//!
//! Command names compare case-insensitively. Argument shapes follow the
//! original script corpus:
//!
//! - `PlaySFX* <wav> [target]` (no volume argument)
//! - `AttachSFX* <wav> [percent] [target]` with the percent between the WAV
//!   name and the target (`AttachLoopSFXArea ig_253.wav 50 fire1`)
//! - `PlayMusic <file>` / `PlayLoopedMusic <file>`
//! - `Say`/`QuickSay`/`UnimportantSay <line-id> [portrait]` and `UUSay`
//! - `ISPLAYING-<wav>` and `SPEAKING` predicates

use std::fmt;

use super::engine::{ActionOutcome, AudioEngine, NoOpReason, VoiceCommandOutcome};
use super::events::{SfxPlayOptions, SfxTarget, SoundBackend};

/// Result of handling a script audio command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandOutcome {
    /// Command handled.
    Done,
    /// Command was accepted but became a silent no-op (gates, SamplesOff,
    /// missing asset, unknown target, or duplicate unimportant speech).
    NoOp(NoOpReason),
    /// Voice command started or observed speech; caller should wait until
    /// `is_speaking` clears.
    WaitForVoice,
}

impl CommandOutcome {
    /// Return the no-op reason, if any.
    pub fn no_op(self) -> Option<NoOpReason> {
        match self {
            Self::NoOp(reason) => Some(reason),
            _ => None,
        }
    }

    /// Return `true` when the caller should wait for voice completion.
    pub fn waits_for_voice(self) -> bool {
        matches!(self, Self::WaitForVoice)
    }
}

impl From<ActionOutcome> for CommandOutcome {
    fn from(outcome: ActionOutcome) -> Self {
        match outcome {
            ActionOutcome::Done => Self::Done,
            ActionOutcome::NoOp(reason) => Self::NoOp(reason),
        }
    }
}

impl From<VoiceCommandOutcome> for CommandOutcome {
    fn from(outcome: VoiceCommandOutcome) -> Self {
        match outcome {
            VoiceCommandOutcome::Done => Self::Done,
            VoiceCommandOutcome::WaitForVoice => Self::WaitForVoice,
            VoiceCommandOutcome::NoOp(reason) => Self::NoOp(reason),
        }
    }
}

/// Explicit command/predicate errors; no panic paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// Command name is not an audio command.
    UnsupportedCommand { command: String },
    /// Predicate is not an audio predicate.
    UnsupportedPredicate { predicate: String },
    /// Command had the wrong number of arguments.
    WrongArgumentCount {
        command: String,
        expected: &'static str,
        got: usize,
    },
    /// Command argument failed validation.
    InvalidArgument { command: String, message: String },
    /// A double-quoted argument was not closed.
    UnterminatedQuote,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCommand { command } => {
                write!(f, "unsupported audio command '{command}'")
            }
            Self::UnsupportedPredicate { predicate } => {
                write!(f, "unsupported audio predicate '{predicate}'")
            }
            Self::WrongArgumentCount {
                command,
                expected,
                got,
            } => write!(
                f,
                "command '{command}' expects {expected} argument(s), got {got}"
            ),
            Self::InvalidArgument { command, message } => {
                write!(f, "command '{command}': {message}")
            }
            Self::UnterminatedQuote => f.write_str("unterminated quoted argument"),
        }
    }
}

impl std::error::Error for CommandError {}

/// Tokenize a script command argument tail.
///
/// Double quotes group whitespace (for example
/// `"Treated Pigeon Cooing #2.wav"`); `//` outside quotes starts a comment.
pub fn tokenize_args(text: &str) -> Result<Vec<String>, CommandError> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_quote = false;
    let mut closed_quote = false;
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if in_quote {
            if ch == '"' {
                in_quote = false;
                closed_quote = true;
            } else {
                current.push(ch);
            }
            index += 1;
            continue;
        }
        if ch == '"' {
            if in_token {
                return Err(CommandError::InvalidArgument {
                    command: String::new(),
                    message: "unexpected quote inside an unquoted argument".to_owned(),
                });
            }
            in_token = true;
            closed_quote = false;
            in_quote = true;
            index += 1;
            continue;
        }
        if ch == '/' && index + 1 < chars.len() && chars[index + 1] == '/' && !in_token {
            break;
        }
        if ch.is_whitespace() {
            if in_token {
                tokens.push(std::mem::take(&mut current));
                in_token = false;
                closed_quote = false;
            }
            index += 1;
            continue;
        }
        if closed_quote {
            return Err(CommandError::InvalidArgument {
                command: String::new(),
                message: "expected whitespace after quoted argument".to_owned(),
            });
        }
        current.push(ch);
        in_token = true;
        index += 1;
    }
    if in_quote {
        return Err(CommandError::UnterminatedQuote);
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Return `true` when `name` is a handled audio command.
pub fn is_audio_command(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_uppercase().as_str(),
        "PLAYSFX"
            | "PLAYSFXPERSON"
            | "PLAYSFXPOSID"
            | "PLAYSFXAREA"
            | "PLAYSFXOBJECT"
            | "PLAYLOOPSFX"
            | "PLAYLOOPSFXPERSON"
            | "PLAYLOOPSFXPOSID"
            | "PLAYLOOPSFXAREA"
            | "PLAYLOOPSFXOBJECT"
            | "ATTACHSFX"
            | "ATTACHSFXPERSON"
            | "ATTACHSFXPOSID"
            | "ATTACHSFXAREA"
            | "ATTACHSFXOBJECT"
            | "ATTACHLOOPSFX"
            | "ATTACHLOOPSFXPERSON"
            | "ATTACHLOOPSFXPOSID"
            | "ATTACHLOOPSFXAREA"
            | "ATTACHLOOPSFXOBJECT"
            | "STOPSFX"
            | "FADESFX"
            | "NEXTAREASFXRANDOM"
            | "SAMPLESON"
            | "SAMPLESOFF"
            | "PLAYMUSIC"
            | "PLAYLOOPEDMUSIC"
            | "SAY"
            | "QUICKSAY"
            | "UNIMPORTANTSAY"
            | "UUSAY"
    )
}

/// Return `true` when `predicate` is `SPEAKING` or `ISPLAYING-<wav>`.
pub fn is_audio_predicate(predicate: &str) -> bool {
    let trimmed = predicate.trim();
    trimmed.eq_ignore_ascii_case("SPEAKING") || is_isplaying_prefix(trimmed)
}

fn is_isplaying_prefix(text: &str) -> bool {
    text.len() >= 10 && text[..10].eq_ignore_ascii_case("ISPLAYING-")
}

#[derive(Debug, Clone, Copy)]
enum PlayTarget {
    Listener,
    Person,
    Posid,
    Area,
    Object,
}

impl PlayTarget {
    fn expected(self) -> &'static str {
        match self {
            Self::Listener => "1 (<wav>)",
            Self::Person | Self::Posid | Self::Area | Self::Object => "2 (<wav> <target>)",
        }
    }

    fn args_needed(self) -> usize {
        match self {
            Self::Listener => 1,
            _ => 2,
        }
    }

    fn from_arg(self, arg: &str) -> SfxTarget {
        match self {
            Self::Listener => SfxTarget::Listener,
            Self::Person => SfxTarget::Person(arg.to_owned()),
            Self::Posid => SfxTarget::Posid(arg.to_owned()),
            Self::Area => SfxTarget::Area(arg.to_owned()),
            Self::Object => SfxTarget::Object(arg.to_owned()),
        }
    }
}

impl<B: SoundBackend> AudioEngine<B> {
    /// Handle a script audio command with a raw argument tail.
    pub fn handle_command(
        &mut self,
        command: &str,
        args_text: &str,
    ) -> Result<CommandOutcome, CommandError> {
        let args = tokenize_args(args_text)?;
        self.handle_command_tokens(command, &args)
    }

    /// Handle one complete script line. Returns `Ok(None)` when the line is
    /// not an audio command.
    pub fn handle_script_line(
        &mut self,
        line: &str,
    ) -> Result<Option<CommandOutcome>, CommandError> {
        let tokens = tokenize_args(line)?;
        let Some(command) = tokens.first() else {
            return Ok(None);
        };
        if !is_audio_command(command) {
            return Ok(None);
        }
        let args = &tokens[1..];
        self.handle_command_tokens(command, args).map(Some)
    }

    /// Handle an audio command with already tokenized arguments.
    pub fn handle_command_tokens(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<CommandOutcome, CommandError> {
        let command = command.trim();
        let upper = command.to_ascii_uppercase();
        match upper.as_str() {
            "PLAYSFX" => self.cmd_play(command, args, PlayTarget::Listener, false),
            "PLAYSFXPERSON" => self.cmd_play(command, args, PlayTarget::Person, false),
            "PLAYSFXPOSID" => self.cmd_play(command, args, PlayTarget::Posid, false),
            "PLAYSFXAREA" => self.cmd_play(command, args, PlayTarget::Area, false),
            "PLAYSFXOBJECT" => self.cmd_play(command, args, PlayTarget::Object, false),
            "PLAYLOOPSFX" => self.cmd_play(command, args, PlayTarget::Listener, true),
            "PLAYLOOPSFXPERSON" => self.cmd_play(command, args, PlayTarget::Person, true),
            "PLAYLOOPSFXPOSID" => self.cmd_play(command, args, PlayTarget::Posid, true),
            "PLAYLOOPSFXAREA" => self.cmd_play(command, args, PlayTarget::Area, true),
            "PLAYLOOPSFXOBJECT" => self.cmd_play(command, args, PlayTarget::Object, true),
            "ATTACHSFX" => self.cmd_attach_plain(command, args, false),
            "ATTACHSFXPERSON" => self.cmd_attach_named(command, args, PlayTarget::Person, false),
            "ATTACHSFXPOSID" => self.cmd_attach_named(command, args, PlayTarget::Posid, false),
            "ATTACHSFXAREA" => self.cmd_attach_named(command, args, PlayTarget::Area, false),
            "ATTACHSFXOBJECT" => self.cmd_attach_named(command, args, PlayTarget::Object, false),
            "ATTACHLOOPSFX" => self.cmd_attach_plain(command, args, true),
            "ATTACHLOOPSFXPERSON" => self.cmd_attach_named(command, args, PlayTarget::Person, true),
            "ATTACHLOOPSFXPOSID" => self.cmd_attach_named(command, args, PlayTarget::Posid, true),
            "ATTACHLOOPSFXAREA" => self.cmd_attach_named(command, args, PlayTarget::Area, true),
            "ATTACHLOOPSFXOBJECT" => self.cmd_attach_named(command, args, PlayTarget::Object, true),
            "STOPSFX" => {
                expect_count(command, args, "1 (<wav>)", 1)?;
                self.stop_sfx(&args[0]);
                Ok(CommandOutcome::Done)
            }
            "FADESFX" => {
                expect_count(command, args, "1 (<wav>)", 1)?;
                self.fade_sfx(&args[0]);
                Ok(CommandOutcome::Done)
            }
            "NEXTAREASFXRANDOM" => {
                expect_count(command, args, "0", 0)?;
                Ok(self.arm_next_area_sfx_random().into())
            }
            "SAMPLESON" => {
                expect_count(command, args, "0", 0)?;
                Ok(self.set_samples_off(false).into())
            }
            "SAMPLESOFF" => {
                expect_count(command, args, "0", 0)?;
                Ok(self.set_samples_off(true).into())
            }
            "PLAYMUSIC" => {
                expect_count(command, args, "1 (<file>)", 1)?;
                Ok(self.play_music(&args[0]).into())
            }
            "PLAYLOOPEDMUSIC" => {
                expect_count(command, args, "1 (<file>)", 1)?;
                Ok(self.play_looped_music(&args[0]).into())
            }
            "SAY" => self.cmd_voice_line(command, args, "say"),
            "QUICKSAY" => self.cmd_voice_line(command, args, "quick"),
            "UNIMPORTANTSAY" => self.cmd_voice_line(command, args, "unimportant"),
            "UUSAY" => {
                expect_count(command, args, "0", 0)?;
                Ok(self.uu_say().into())
            }
            _ => Err(CommandError::UnsupportedCommand {
                command: command.to_owned(),
            }),
        }
    }

    /// Evaluate an audio predicate (`ISPLAYING-<wav>` or `SPEAKING`).
    pub fn handle_predicate(&mut self, predicate: &str) -> Result<bool, CommandError> {
        let trimmed = predicate.trim();
        if trimmed.eq_ignore_ascii_case("SPEAKING") {
            return Ok(self.is_speaking());
        }
        if is_isplaying_prefix(trimmed) {
            let rest = trimmed[10..].trim();
            if rest.is_empty() {
                return Err(CommandError::InvalidArgument {
                    command: "ISPLAYING-".to_owned(),
                    message: "missing wave name".to_owned(),
                });
            }
            let name = if rest.starts_with('"') {
                let tokens = tokenize_args(rest)?;
                tokens
                    .first()
                    .cloned()
                    .ok_or_else(|| CommandError::InvalidArgument {
                        command: "ISPLAYING-".to_owned(),
                        message: "missing wave name".to_owned(),
                    })?
            } else {
                rest.to_owned()
            };
            return Ok(self.is_sfx_playing(&name));
        }
        Err(CommandError::UnsupportedPredicate {
            predicate: predicate.to_owned(),
        })
    }

    fn cmd_play(
        &mut self,
        command: &str,
        args: &[String],
        target: PlayTarget,
        looped: bool,
    ) -> Result<CommandOutcome, CommandError> {
        expect_count(command, args, target.expected(), target.args_needed())?;
        let target = target.from_arg(args.get(1).map(String::as_str).unwrap_or(""));
        let outcome = self.play_sfx(
            &args[0],
            SfxPlayOptions {
                target,
                percent: 100,
                looped,
            },
        );
        Ok(outcome.command_outcome())
    }

    fn cmd_attach_plain(
        &mut self,
        command: &str,
        args: &[String],
        looped: bool,
    ) -> Result<CommandOutcome, CommandError> {
        if args.is_empty() || args.len() > 2 {
            return Err(CommandError::WrongArgumentCount {
                command: command.to_owned(),
                expected: "1 or 2 (<wav> [percent])",
                got: args.len(),
            });
        }
        let percent = if args.len() == 2 {
            parse_percent(command, &args[1])?
        } else {
            100
        };
        let outcome = self.attach_sfx(&args[0], SfxTarget::CurrentCell, percent, looped);
        Ok(attach_outcome(outcome))
    }

    fn cmd_attach_named(
        &mut self,
        command: &str,
        args: &[String],
        target_kind: PlayTarget,
        looped: bool,
    ) -> Result<CommandOutcome, CommandError> {
        if args.len() < 2 || args.len() > 3 {
            return Err(CommandError::WrongArgumentCount {
                command: command.to_owned(),
                expected: "2 or 3 (<wav> [percent] <target>)",
                got: args.len(),
            });
        }
        let (percent, target_arg) = if args.len() == 3 {
            (parse_percent(command, &args[1])?, args[2].as_str())
        } else {
            (100, args[1].as_str())
        };
        let target = target_kind.from_arg(target_arg);
        let outcome = self.attach_sfx(&args[0], target, percent, looped);
        Ok(attach_outcome(outcome))
    }

    fn cmd_voice_line(
        &mut self,
        command: &str,
        args: &[String],
        mode: &str,
    ) -> Result<CommandOutcome, CommandError> {
        if args.is_empty() || args.len() > 2 {
            return Err(CommandError::WrongArgumentCount {
                command: command.to_owned(),
                expected: "1 or 2 (<line-id> [portrait])",
                got: args.len(),
            });
        }
        let outcome = match mode {
            "say" => self.say(&args[0], None),
            "quick" => self.quick_say(&args[0], None),
            "unimportant" => self.unimportant_say(&args[0], None),
            _ => VoiceCommandOutcome::NoOp(NoOpReason::SilentName),
        };
        Ok(outcome.into())
    }
}

fn attach_outcome(outcome: super::engine::AttachOutcome) -> CommandOutcome {
    match outcome {
        super::engine::AttachOutcome::Added { .. } => CommandOutcome::Done,
        super::engine::AttachOutcome::Rejected(reason) => CommandOutcome::NoOp(reason),
    }
}

fn expect_count(
    command: &str,
    args: &[String],
    expected: &'static str,
    count: usize,
) -> Result<(), CommandError> {
    if args.len() == count {
        Ok(())
    } else {
        Err(CommandError::WrongArgumentCount {
            command: command.to_owned(),
            expected,
            got: args.len(),
        })
    }
}

fn parse_percent(command: &str, text: &str) -> Result<u32, CommandError> {
    let value = text
        .parse::<i32>()
        .map_err(|_| CommandError::InvalidArgument {
            command: command.to_owned(),
            message: format!("invalid percent '{text}'"),
        })?;
    if !(0..=100).contains(&value) {
        return Err(CommandError::InvalidArgument {
            command: command.to_owned(),
            message: format!("percent {value} is outside 0..=100"),
        });
    }
    Ok(value as u32)
}
