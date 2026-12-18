//! Line-based deterministic replay input script parser.
//!
//! Format (UTF-8 text, one command per line):
//!
//! ```text
//! # comment
//! tick <n>                  # set the scheduling tick for following events
//! tick <n> <event> [args]   # schedule one event at tick <n>
//! wait [n]                  # advance the scheduling tick by n (default 1)
//! <event> [args]            # schedule an event at the current tick
//! ```
//!
//! Events:
//!
//! - `choose <row>` / `choose_row <row>`: select a dialogue choice row (0-based).
//! - `choose_declared <n>`: select the choice with declared index byte `n`.
//! - `post_message <text>` / `postmsg <text>`: queue a dialogue message topic.
//! - `move <dx_cells> <dy_cells>` / `move_cells ...`: move player `P` by a
//!   world delta expressed in cells (float accepted, scaled by 256).
//! - `move_fixed <dx> <dy>`: move player `P` by raw 24.8 fixed-point units.
//! - `skip_speech`, `skip_dialogue`, `cancel_choice`: dialogue skip inputs.
//! - `quit`: stop the replay after events at that tick are applied.
//! - `open_screen <name>`: open `main`, `load`, `save`, `options`, `inventory`,
//!   `character`, `journal`, `pause`, `gameover`, or `credits`
//!   (`open_inventory`, `open_character`, `open_journal`, `open_options`,
//!   `open_load`, `open_save`, `open_pause`, `open_gameover`, `open_credits`
//!   are shortcuts).
//! - `close_screen`: pop the top open screen.
//! - `screen_move <dx> <dy>`, `screen_next`, `screen_prev`: navigate the top
//!   screen; `screen_activate`/`screen_confirm`, `screen_back`/`screen_cancel`,
//!   `screen_yes`, `screen_no`, `screen_toggle` deliver logical screen input.
//!   `screen_type <text>` types into an editable name field and
//!   `screen_backspace` deletes the last character.
//! - `menu_move <dx> <dy>`, `menu_activate`/`menu_confirm`, `menu_back`/
//!   `menu_cancel`: navigate/activate the main menu.
//! - `save_slot <slot-or-name>`, `load_slot <slot-or-name>` / `load <target>`:
//!   save or load through the configured save layout.
//! - `use_item <id-or-name>`, `equip <id-or-name>`: use/equip a player item
//!   through `GameSession`.
//!
//! An event scheduled at tick `n` is applied after `n` completed simulation
//! ticks and before tick `n + 1` advances. Tick `0` events run before the first
//! simulation tick.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Named app screen that replay events can open or show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenName {
    /// Main menu (`main`).
    Main,
    /// Load Game slot list (`load`).
    LoadGame,
    /// Save Game slot list (`save`).
    SaveGame,
    /// Editable options controls (`options`).
    Options,
    /// View-only inventory (`inventory`).
    Inventory,
    /// Character advancement panel (`character`).
    Character,
    /// Read-only quest journal (`journal`).
    Journal,
    /// In-game pause menu (`pause`).
    Pause,
    /// Visible game-over prompt (`gameover`).
    GameOver,
    /// Credits / About (`credits`).
    Credits,
}

impl ScreenName {
    /// Parse a screen name accepted by `open_screen` / `--menu-screen`.
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "main" | "main_menu" | "menu" => Some(Self::Main),
            "load" | "load_game" => Some(Self::LoadGame),
            "save" | "save_game" => Some(Self::SaveGame),
            "options" => Some(Self::Options),
            "inventory" => Some(Self::Inventory),
            "character" | "charscreen" => Some(Self::Character),
            "journal" | "quest_log" => Some(Self::Journal),
            "pause" => Some(Self::Pause),
            "gameover" | "game_over" => Some(Self::GameOver),
            "credits" | "about" => Some(Self::Credits),
            _ => None,
        }
    }

    /// Stable lowercase name used in checkpoints and errors.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::LoadGame => "load",
            Self::SaveGame => "save",
            Self::Options => "options",
            Self::Inventory => "inventory",
            Self::Character => "character",
            Self::Journal => "journal",
            Self::Pause => "pause",
            Self::GameOver => "gameover",
            Self::Credits => "credits",
        }
    }

    /// Names accepted by `parse_name`.
    pub const ALL: [Self; 10] = [
        Self::Main,
        Self::LoadGame,
        Self::SaveGame,
        Self::Options,
        Self::Inventory,
        Self::Character,
        Self::Journal,
        Self::Pause,
        Self::GameOver,
        Self::Credits,
    ];

    /// Comma-separated list of supported names for error messages.
    pub fn list() -> String {
        Self::ALL
            .iter()
            .map(|name| name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// One input event supported by deterministic replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayEvent {
    /// Select a displayed dialogue choice row (0-based).
    ChooseRow(usize),
    /// Select the choice with the given declared index byte.
    ChooseDeclared(u8),
    /// Post a dialogue message topic.
    PostMessage(String),
    /// Move player `P` by raw 24.8 fixed-point world units.
    Move { dx_fixed: i32, dy_fixed: i32 },
    /// Skip the active speech line.
    SkipSpeech,
    /// Skip/cancel speech and choice menu.
    SkipDialogue,
    /// Cancel an active choice menu with result `0`.
    CancelChoice,
    /// Stop replay execution after this tick.
    Quit,
    /// Open a named app screen (or clear to the main menu/game view).
    OpenScreen(ScreenName),
    /// Close the top screen in the screen stack.
    CloseScreen,
    /// Navigate the top screen by signed row/column deltas.
    ScreenMove { dx: i32, dy: i32 },
    /// Confirm/activate the selected row on the top screen.
    ScreenConfirm,
    /// Cancel/back out of the top screen or prompt.
    ScreenBack,
    /// Deliver a Yes answer to the top screen prompt.
    ScreenYes,
    /// Deliver a No answer to the top screen prompt.
    ScreenNo,
    /// Toggle the top screen prompt.
    ScreenToggle,
    /// Type text into an editable top-screen name field (save naming).
    ScreenType(String),
    /// Delete the last character in an editable top-screen name field.
    ScreenBackspace,
    /// Navigate the main menu by signed row/column deltas.
    MenuMove { dx: i32, dy: i32 },
    /// Activate the selected main-menu item.
    MenuConfirm,
    /// Cancel the main-menu quit prompt or clear status.
    MenuBack,
    /// Save to a menu slot number, `save<N>` folder, or `save.dat` slot name.
    SaveSlot(String),
    /// Load a save slot number, folder name (`save-1`), or directory.
    LoadSlot(String),
    /// Use a player backpack item by object id or display name.
    UseItem(String),
    /// Equip a player backpack item by object id or display name.
    EquipItem(String),
    /// Start a deterministic screen fade from the current level to `target`.
    Fade { target: i32, duration_ticks: u32 },
    /// Run the script `PalFade` command with an optional argument
    /// (`black`, `rpg`, or a numeric opacity).
    PalFade(String),
}

/// One scheduled replay event with its source line for error messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledEvent {
    /// Tick at which the event is applied.
    pub tick: u64,
    /// 1-based source line.
    pub line: usize,
    /// Event payload.
    pub event: ReplayEvent,
}

/// Parsed replay input script.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplayScript {
    /// Events grouped by scheduling tick (events within a tick keep line order).
    pub by_tick: BTreeMap<u64, Vec<ScheduledEvent>>,
    /// Highest tick with any scheduled event.
    pub max_tick: u64,
    /// Earliest `quit` tick, when present.
    pub quit_tick: Option<u64>,
}

impl ReplayScript {
    /// Parse a replay script from text.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut script = Self::default();
        let mut current_tick = 0u64;
        for (index, raw_line) in text.lines().enumerate() {
            let line_number = index + 1;
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.is_empty() {
                continue;
            }
            let (tick, event_tokens, schedule) = match tokens[0] {
                "tick" | "at" => {
                    if tokens.len() < 2 {
                        return Err(format!(
                            "line {line_number}: expected 'tick <n> [event ...]'"
                        ));
                    }
                    let tick = parse_u64(tokens[1], line_number, "tick")?;
                    if tokens.len() == 2 {
                        current_tick = tick;
                        continue;
                    }
                    (tick, &tokens[2..], true)
                }
                "wait" => {
                    let amount = match tokens.get(1) {
                        Some(value) => parse_u64(value, line_number, "wait ticks")?,
                        None => 1,
                    };
                    if tokens.len() > 2 {
                        return Err(format!(
                            "line {line_number}: 'wait' accepts at most one tick count"
                        ));
                    }
                    current_tick = current_tick.saturating_add(amount);
                    continue;
                }
                _ => (current_tick, &tokens[..], true),
            };
            if schedule {
                let event = parse_event(event_tokens, line_number)?;
                let scheduled = ScheduledEvent {
                    tick,
                    line: line_number,
                    event,
                };
                if matches!(scheduled.event, ReplayEvent::Quit) {
                    script.quit_tick = Some(match script.quit_tick {
                        Some(existing) => existing.min(tick),
                        None => tick,
                    });
                }
                script.max_tick = script.max_tick.max(tick);
                script.by_tick.entry(tick).or_default().push(scheduled);
            }
        }
        Ok(script)
    }

    /// Read and parse a replay script file.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|error| format!("cannot read replay input {}: {error}", path.display()))?;
        Self::parse(&text)
            .map_err(|error| format!("invalid replay input {}: {error}", path.display()))
    }

    /// Number of scheduled events.
    pub fn event_count(&self) -> usize {
        self.by_tick.values().map(Vec::len).sum()
    }
}

fn parse_u64(value: &str, line: usize, label: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .map_err(|_| format!("line {line}: invalid {label} value '{value}'"))
}

fn parse_usize(value: &str, line: usize, label: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|_| format!("line {line}: invalid {label} value '{value}'"))
}

fn parse_f32(value: &str, line: usize, label: &str) -> Result<f32, String> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| format!("line {line}: invalid {label} value '{value}'"))?;
    if !parsed.is_finite() {
        return Err(format!(
            "line {line}: {label} must be finite, got '{value}'"
        ));
    }
    Ok(parsed)
}

fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        if (bytes[0] == b'"' && bytes[trimmed.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[trimmed.len() - 1] == b'\'')
        {
            return trimmed[1..trimmed.len() - 1].to_owned();
        }
    }
    trimmed.to_owned()
}

fn parse_event(tokens: &[&str], line: usize) -> Result<ReplayEvent, String> {
    let Some(&command) = tokens.first() else {
        return Err(format!("line {line}: missing event after tick"));
    };
    let args = &tokens[1..];
    match command.to_ascii_lowercase().as_str() {
        "choose" | "choose_row" => {
            if args.len() != 1 {
                return Err(format!(
                    "line {line}: '{command} <row>' expects one row index"
                ));
            }
            Ok(ReplayEvent::ChooseRow(parse_usize(
                args[0],
                line,
                "choice row",
            )?))
        }
        "choose_declared" | "choose_index" => {
            if args.len() != 1 {
                return Err(format!(
                    "line {line}: '{command} <index>' expects one declared index"
                ));
            }
            let value = parse_usize(args[0], line, "declared index")?;
            let index = u8::try_from(value)
                .map_err(|_| format!("line {line}: declared index {value} is outside 0..=255"))?;
            Ok(ReplayEvent::ChooseDeclared(index))
        }
        "post_message" | "postmsg" => {
            if args.is_empty() {
                return Err(format!(
                    "line {line}: '{command} <text>' expects a message topic"
                ));
            }
            Ok(ReplayEvent::PostMessage(unquote(&args.join(" "))))
        }
        "move" | "move_cells" => {
            if args.len() != 2 {
                return Err(format!(
                    "line {line}: '{command} <dx_cells> <dy_cells>' expects two numbers"
                ));
            }
            let dx = parse_f32(args[0], line, "move dx")?;
            let dy = parse_f32(args[1], line, "move dy")?;
            let dx_fixed = (dx * 256.0).round().clamp(-1_000_000.0, 1_000_000.0) as i32;
            let dy_fixed = (dy * 256.0).round().clamp(-1_000_000.0, 1_000_000.0) as i32;
            Ok(ReplayEvent::Move { dx_fixed, dy_fixed })
        }
        "move_fixed" => {
            if args.len() != 2 {
                return Err(format!(
                    "line {line}: 'move_fixed <dx> <dy>' expects two integers"
                ));
            }
            let dx = args[0]
                .parse::<i32>()
                .map_err(|_| format!("line {line}: invalid move dx '{}'", args[0]))?;
            let dy = args[1]
                .parse::<i32>()
                .map_err(|_| format!("line {line}: invalid move dy '{}'", args[1]))?;
            Ok(ReplayEvent::Move {
                dx_fixed: dx,
                dy_fixed: dy,
            })
        }
        "skip_speech" => {
            if !args.is_empty() {
                return Err(format!("line {line}: 'skip_speech' takes no arguments"));
            }
            Ok(ReplayEvent::SkipSpeech)
        }
        "skip_dialogue" => {
            if !args.is_empty() {
                return Err(format!("line {line}: 'skip_dialogue' takes no arguments"));
            }
            Ok(ReplayEvent::SkipDialogue)
        }
        "cancel_choice" => {
            if !args.is_empty() {
                return Err(format!("line {line}: 'cancel_choice' takes no arguments"));
            }
            Ok(ReplayEvent::CancelChoice)
        }
        "quit" => {
            if !args.is_empty() {
                return Err(format!("line {line}: 'quit' takes no arguments"));
            }
            Ok(ReplayEvent::Quit)
        }
        "open_screen" => {
            if args.len() != 1 {
                return Err(format!(
                    "line {line}: 'open_screen <name>' expects one screen name ({})",
                    ScreenName::list()
                ));
            }
            let name = ScreenName::parse_name(args[0]).ok_or_else(|| {
                format!(
                    "line {line}: unknown screen '{}' (expected {})",
                    args[0],
                    ScreenName::list()
                )
            })?;
            Ok(ReplayEvent::OpenScreen(name))
        }
        "open_inventory" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::Inventory))
        }
        "open_character" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::Character))
        }
        "open_gameover" | "open_game_over" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::GameOver))
        }
        "open_journal" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::Journal))
        }
        "open_options" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::Options))
        }
        "open_load" | "open_load_game" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::LoadGame))
        }
        "open_save" | "open_save_game" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::SaveGame))
        }
        "open_pause" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::Pause))
        }
        "open_credits" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::OpenScreen(ScreenName::Credits))
        }
        "close_screen" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::CloseScreen)
        }
        "screen_move" => {
            let (dx, dy) = parse_delta_pair(command, args, line)?;
            Ok(ReplayEvent::ScreenMove { dx, dy })
        }
        "screen_next" | "screen_down" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenMove { dx: 0, dy: 1 })
        }
        "screen_prev" | "screen_up" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenMove { dx: 0, dy: -1 })
        }
        "screen_activate" | "screen_confirm" | "screen_enter" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenConfirm)
        }
        "screen_back" | "screen_cancel" | "screen_escape" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenBack)
        }
        "screen_yes" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenYes)
        }
        "screen_no" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenNo)
        }
        "screen_toggle" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenToggle)
        }
        "screen_type" | "screen_text" | "type_text" => {
            if args.is_empty() {
                return Err(format!(
                    "line {line}: '{command} <text>' expects text to type"
                ));
            }
            Ok(ReplayEvent::ScreenType(unquote(&args.join(" "))))
        }
        "screen_backspace" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::ScreenBackspace)
        }
        "menu_move" => {
            let (dx, dy) = parse_delta_pair(command, args, line)?;
            Ok(ReplayEvent::MenuMove { dx, dy })
        }
        "menu_next" | "menu_down" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::MenuMove { dx: 0, dy: 1 })
        }
        "menu_prev" | "menu_up" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::MenuMove { dx: 0, dy: -1 })
        }
        "menu_activate" | "menu_confirm" | "menu_enter" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::MenuConfirm)
        }
        "menu_back" | "menu_cancel" => {
            no_args(command, args, line)?;
            Ok(ReplayEvent::MenuBack)
        }
        "save_slot" => {
            if args.len() != 1 {
                return Err(format!(
                    "line {line}: 'save_slot <slot-or-name>' expects one slot or name"
                ));
            }
            let target = unquote(args[0]);
            if target.trim().is_empty() {
                return Err(format!("line {line}: 'save_slot' target is empty"));
            }
            Ok(ReplayEvent::SaveSlot(target))
        }
        "load_slot" | "load" => {
            if args.len() != 1 {
                return Err(format!(
                    "line {line}: '{command} <slot-or-name>' expects one slot, name, or directory"
                ));
            }
            let target = unquote(args[0]);
            if target.trim().is_empty() {
                return Err(format!("line {line}: '{command}' target is empty"));
            }
            Ok(ReplayEvent::LoadSlot(target))
        }
        "use_item" => {
            if args.is_empty() {
                return Err(format!(
                    "line {line}: 'use_item <id-or-name>' expects an item id or name"
                ));
            }
            Ok(ReplayEvent::UseItem(unquote(&args.join(" "))))
        }
        "equip" | "equip_item" => {
            if args.is_empty() {
                return Err(format!(
                    "line {line}: '{command} <id-or-name>' expects an item id or name"
                ));
            }
            Ok(ReplayEvent::EquipItem(unquote(&args.join(" "))))
        }
        "fade" => {
            if args.is_empty() || args.len() > 2 {
                return Err(format!(
                    "line {line}: 'fade <target> [duration_ticks]' expects a target and optional duration"
                ));
            }
            let target = args[0]
                .parse::<i32>()
                .map_err(|_| format!("line {line}: invalid fade target '{}'", args[0]))?;
            let duration_ticks = match args.get(1) {
                Some(value) => value
                    .parse::<u32>()
                    .map_err(|_| format!("line {line}: invalid fade duration '{value}'"))?,
                None => 1,
            };
            Ok(ReplayEvent::Fade {
                target,
                duration_ticks,
            })
        }
        "palfade" | "pal_fade" => {
            if args.len() > 1 {
                return Err(format!(
                    "line {line}: '{command} [black|rpg|<level>]' accepts at most one argument"
                ));
            }
            let value = args.first().copied().unwrap_or("").to_owned();
            let lower = value.to_ascii_lowercase();
            if !matches!(lower.as_str(), "" | "black" | "rpg") && value.parse::<i32>().is_err() {
                return Err(format!(
                    "line {line}: invalid PalFade argument '{value}' (expected black, rpg, or a number)"
                ));
            }
            Ok(ReplayEvent::PalFade(value))
        }
        other => Err(format!(
            "line {line}: unknown or unsupported replay event '{other}' (expected choose, choose_declared, post_message, move, move_fixed, skip_speech, skip_dialogue, cancel_choice, open_screen, close_screen, screen_move, screen_next, screen_prev, screen_activate, screen_confirm, screen_back, screen_cancel, screen_yes, screen_no, screen_toggle, screen_type, screen_backspace, menu_move, menu_activate, menu_confirm, menu_back, menu_cancel, save_slot, load_slot, load, use_item, equip, fade, palfade, or quit)"
        )),
    }
}

fn no_args(command: &str, args: &[&str], line: usize) -> Result<(), String> {
    if !args.is_empty() {
        return Err(format!("line {line}: '{command}' takes no arguments"));
    }
    Ok(())
}

fn parse_i32(value: &str, line: usize, label: &str) -> Result<i32, String> {
    value
        .parse::<i32>()
        .map_err(|_| format!("line {line}: invalid {label} value '{value}'"))
}

fn parse_delta_pair(command: &str, args: &[&str], line: usize) -> Result<(i32, i32), String> {
    if args.len() != 2 {
        return Err(format!(
            "line {line}: '{command} <dx> <dy>' expects two integers"
        ));
    }
    let dx = parse_i32(args[0], line, "dx")?;
    let dy = parse_i32(args[1], line, "dy")?;
    if dx.unsigned_abs() > 1024 || dy.unsigned_abs() > 1024 {
        return Err(format!(
            "line {line}: '{command}' delta magnitude is too large (maximum 1024)"
        ));
    }
    Ok((dx, dy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tick_context_wait_and_events() {
        let script = ReplayScript::parse(
            "# comment\ntick 2 choose 1\npost_message iNPC\nwait 3\nchoose_declared 0\ntick 10 quit\n",
        )
        .expect("parse");
        assert_eq!(script.max_tick, 10);
        assert_eq!(script.quit_tick, Some(10));
        assert_eq!(script.event_count(), 4);
        let tick0 = &script.by_tick[&0];
        assert!(matches!(tick0[0].event, ReplayEvent::PostMessage(ref s) if s == "iNPC"));
        let tick2 = &script.by_tick[&2];
        assert!(matches!(tick2[0].event, ReplayEvent::ChooseRow(1)));
        let tick3 = &script.by_tick[&3];
        assert!(matches!(tick3[0].event, ReplayEvent::ChooseDeclared(0)));
    }

    #[test]
    fn rejects_unknown_events_and_bad_numbers() {
        assert!(ReplayScript::parse("tick nope choose 0\n").is_err());
        assert!(ReplayScript::parse("tick 0 teleport 1 2\n").is_err());
        assert!(ReplayScript::parse("choose\n").is_err());
        assert!(ReplayScript::parse("choose_declared 999\n").is_err());
        assert!(ReplayScript::parse("move 1\n").is_err());
        assert!(ReplayScript::parse("move NaN 1\n").is_err());
    }
}
