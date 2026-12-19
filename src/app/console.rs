//! Debug console state machine (GitHub issue #129).
//!
//! [`DebugConsoleState`] owns the windowed debug console: open/paused flags,
//! the editable input line, submitted command history, the append-only output
//! log, and output scrolling. Keyboard routing in the window loop forwards
//! key events to [`DebugConsoleState::handle_key`], which consumes keys while
//! the console is open and submits commands to
//! [`GameSession::execute_debug_command`].
//!
//! Rendering is delegated to [`crate::text::console::draw_console_overlay`]
//! using the render-ready [`ConsoleScreenView`] returned by
//! [`DebugConsoleState::view`].
//!
//! # Local `history` command
//!
//! The session backend does not know command history, so `history [count]`
//! is intercepted here before session dispatch. The first token is matched
//! case-insensitively. `count` defaults to 20 and `0` lists no entries. The
//! output numbers each entry by its 1-based position in the retained history
//! (`1  help`, `2  status`, ...) and excludes the `history` command currently
//! being submitted. Invalid arguments produce `error: usage: history [count]`.
//! Like every non-empty submitted command, the `history` command itself is
//! echoed as `> ...`, added to command history (consecutive duplicates are
//! collapsed), and resets the input and scroll position. Arguments use the
//! same double-quote and backslash-escape tokenization as session commands,
//! so `history "3"` is accepted. Invalid quoted arguments for the local
//! command (for example `"history" "1` or `history "1`) still produce the
//! local `error: usage: history [count]` line because first-token detection is
//! quote-aware even when full tokenization fails.
//!
//! # Pending step requests
//!
//! `step [ticks]` returns [`DebugConsoleEffect::Step`] instead of advancing
//! the session directly. The console records the requested tick count and the
//! window loop drains it with [`DebugConsoleState::take_step_request`] before
//! running its normal tick/audio/resource update loop. Multiple step effects
//! accumulate with saturating addition capped at `u32::MAX`, and an unconsumed
//! request is never cleared by open, close, or later unrelated submits.
//!
//! # Submitted-command flag
//!
//! Completing any non-empty submit sets a one-shot flag drained with
//! [`DebugConsoleState::take_command_submitted`]. The window loop calls it
//! after key handling to refresh world resources and camera pose while the
//! console may hold simulation paused. Whitespace-only submits never set the
//! flag, and the flag survives open/close until the window drains it.

use winit::keyboard::KeyCode;

use crate::session::{DebugConsoleEffect, GameSession};
use crate::text::console::{ConsoleScreenView, console_visible_lines_for_scale};

/// Maximum number of characters accepted in the input line.
pub const CONSOLE_MAX_INPUT_CHARS: usize = 512;
/// Maximum number of commands retained in command history.
pub const CONSOLE_MAX_HISTORY: usize = 100;
/// Maximum number of output lines retained in the output log.
pub const CONSOLE_MAX_OUTPUT_LINES: usize = 500;
/// Default number of entries listed by `history` without an argument.
const CONSOLE_HISTORY_DEFAULT: usize = 20;
/// Footer key hints shown in the console view.
const CONSOLE_FOOTER_HINT: &str = "Enter run  PgUp/PgDn scroll  Up/Down history  ~/Esc close";
/// Error line for malformed `history` arguments.
const HISTORY_USAGE_ERROR: &str = "error: usage: history [count]";

/// Windowed debug console state.
///
/// Closing the console retains output lines and command history so reopening
/// shows the previous session transcript. Opening always starts paused, clears
/// any partial input, and scrolls to the bottom. Reopening after a `clear`
/// starts with the empty output left by that command. A pending `step` request
/// survives open, close, and later submits until
/// [`DebugConsoleState::take_step_request`] drains it. The one-shot
/// submitted-command flag also survives open/close until
/// [`DebugConsoleState::take_command_submitted`] drains it.
#[derive(Debug, Clone, Default)]
pub struct DebugConsoleState {
    open: bool,
    paused: bool,
    input: String,
    history: Vec<String>,
    history_cursor: Option<usize>,
    output: Vec<String>,
    scroll: usize,
    pending_step: Option<u32>,
    command_submitted: bool,
    /// UI text scale used for output page capacity (default 1.0).
    text_scale: f32,
}

impl DebugConsoleState {
    /// Create a closed, unpaused console with empty input, history, and output.
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the UI text scale used for output line capacity and paging.
    /// The default scale `1.0` keeps the original 10-line page.
    pub fn set_text_scale(&mut self, scale: f32) {
        self.text_scale = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        let max_scroll = self.max_scroll();
        self.scroll = self.scroll.min(max_scroll);
    }

    /// Effective UI text scale for this console state.
    pub fn text_scale(&self) -> f32 {
        if self.text_scale.is_finite() && self.text_scale >= 1.0 {
            self.text_scale.min(2.0)
        } else {
            1.0
        }
    }

    /// Number of output lines shown per page at the configured text scale.
    pub fn visible_lines(&self) -> usize {
        console_visible_lines_for_scale(self.text_scale())
    }

    /// True while the console panel is open and consuming keyboard input.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// True while the console holds the game paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Drain the pending `step [ticks]` request, returning the accumulated
    /// tick count and clearing it. Returns `None` when no step is pending.
    /// The window loop calls this after a submit and runs its normal update
    /// loop once per requested tick.
    pub fn take_step_request(&mut self) -> Option<u32> {
        self.pending_step.take()
    }

    /// Drain the one-shot submitted-command flag, returning `true` once after
    /// any non-empty command submit completes (including local `history`,
    /// `clear`, `pause`/`resume`, and `step` commands) and clearing it.
    /// Whitespace-only submits never set the flag, and open/close do not
    /// clear an undrained flag. The window loop calls this after handling a
    /// console key to refresh world resources and camera state while the
    /// console may hold simulation paused.
    pub fn take_command_submitted(&mut self) -> bool {
        std::mem::take(&mut self.command_submitted)
    }

    /// Open the console, set the paused flag, clear partial input, and scroll
    /// to the bottom. Retains output and command history from earlier use.
    pub fn open(&mut self) {
        self.open = true;
        self.paused = true;
        self.input.clear();
        self.history_cursor = None;
        self.scroll = 0;
    }

    /// Close the console and clear the paused flag. Retains output lines and
    /// command history for the next open; clears partial input, the history
    /// cursor, and the scroll offset.
    pub fn close(&mut self) {
        self.open = false;
        self.paused = false;
        self.input.clear();
        self.history_cursor = None;
        self.scroll = 0;
    }

    /// Handle a key press/repeat while window routing dispatches keyboard
    /// input. Returns `true` when the event was consumed.
    ///
    /// When closed, only a non-repeat physical `KeyCode::Backquote` opens the
    /// console (setting `paused = true`) and returns `true`; all other keys
    /// return `false`.
    ///
    /// When open, every press/repeat is consumed:
    /// - `Backquote` or `Escape` (non-repeat) closes the console; repeated
    ///   `Backquote`/`Escape` events are consumed without closing.
    /// - `Enter`/`NumpadEnter` (non-repeat) submits the current input.
    /// - `Backspace` removes the last input character (repeat allowed).
    /// - `ArrowUp`/`ArrowDown` (non-repeat) navigate command history.
    /// - `PageUp`/`PageDown` scroll the output older/newer by one page.
    /// - Printable ASCII characters (`0x20..=0x7e`) from `text` are appended to
    ///   the input (repeat allowed), up to [`CONSOLE_MAX_INPUT_CHARS`].
    /// - All other keys are consumed without side effects.
    pub fn handle_key(
        &mut self,
        code: KeyCode,
        text: Option<&str>,
        repeat: bool,
        session: &mut GameSession,
    ) -> bool {
        if !self.open {
            if code == KeyCode::Backquote && !repeat {
                self.open();
                return true;
            }
            return false;
        }

        match code {
            KeyCode::Backquote => {
                if !repeat {
                    self.close();
                }
            }
            KeyCode::Escape => {
                if !repeat {
                    self.close();
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if !repeat {
                    self.submit(session);
                }
            }
            KeyCode::Backspace => {
                let _ = self.input.pop();
            }
            KeyCode::ArrowUp => {
                if !repeat {
                    self.history_previous();
                }
            }
            KeyCode::ArrowDown => {
                if !repeat {
                    self.history_next();
                }
            }
            KeyCode::PageUp => self.scroll_older(),
            KeyCode::PageDown => self.scroll_newer(),
            _ => self.append_text(text),
        }
        true
    }

    /// Build the render-ready view of the visible console output and input.
    pub fn view(&self) -> ConsoleScreenView {
        let visible = self.visible_lines();
        let total = self.output.len();
        let max_scroll = total.saturating_sub(visible);
        let scroll = self.scroll.min(max_scroll);
        let end = total - scroll;
        let start = end.saturating_sub(visible);
        ConsoleScreenView {
            lines: self.output[start..end].to_vec(),
            input: self.input.clone(),
            paused: self.paused,
            scroll,
            max_scroll,
            hidden_above: start,
            footer: CONSOLE_FOOTER_HINT.to_owned(),
        }
    }

    fn append_text(&mut self, text: Option<&str>) {
        let Some(text) = text else {
            return;
        };
        for ch in text.chars() {
            if !(' '..='~').contains(&ch) {
                continue;
            }
            if self.input.len() >= CONSOLE_MAX_INPUT_CHARS {
                break;
            }
            self.input.push(ch);
        }
    }

    fn submit(&mut self, session: &mut GameSession) {
        let command = self.input.trim().to_owned();
        if command.is_empty() {
            self.input.clear();
            self.history_cursor = None;
            return;
        }

        // Resolve a local `history` command against prior entries before the
        // current command is recorded, so the listing excludes itself.
        let local_history = local_history_output(&self.history, &command);

        self.record_history(&command);
        self.input.clear();
        self.history_cursor = None;
        self.scroll = 0;

        self.push_output(format!("> {command}"));
        match local_history {
            Some(lines) => {
                for line in lines {
                    self.push_output(line);
                }
            }
            None => {
                let result = session.execute_debug_command(&command);
                for line in result.lines {
                    self.push_output(line);
                }
                match result.effect {
                    DebugConsoleEffect::None => {}
                    DebugConsoleEffect::SetPause(paused) => self.paused = paused,
                    DebugConsoleEffect::ClearOutput => self.output.clear(),
                    DebugConsoleEffect::Step(ticks) => {
                        self.accumulate_step_request(ticks);
                    }
                }
            }
        }
        self.command_submitted = true;
        self.trim_output();
        if self.output.is_empty() {
            self.scroll = 0;
        }
    }

    fn accumulate_step_request(&mut self, ticks: u32) {
        self.pending_step = Some(match self.pending_step {
            Some(pending) => pending.saturating_add(ticks),
            None => ticks,
        });
    }

    fn record_history(&mut self, command: &str) {
        if self.history.last().map(String::as_str) == Some(command) {
            return;
        }
        self.history.push(command.to_owned());
        if self.history.len() > CONSOLE_MAX_HISTORY {
            let excess = self.history.len() - CONSOLE_MAX_HISTORY;
            self.history.drain(0..excess);
        }
    }

    fn push_output(&mut self, line: String) {
        self.output.push(line);
        if self.output.len() > CONSOLE_MAX_OUTPUT_LINES {
            let excess = self.output.len() - CONSOLE_MAX_OUTPUT_LINES;
            self.output.drain(0..excess);
        }
    }

    fn trim_output(&mut self) {
        if self.output.len() > CONSOLE_MAX_OUTPUT_LINES {
            let excess = self.output.len() - CONSOLE_MAX_OUTPUT_LINES;
            self.output.drain(0..excess);
        }
    }

    fn max_scroll(&self) -> usize {
        self.output.len().saturating_sub(self.visible_lines())
    }

    fn scroll_older(&mut self) {
        let visible = self.visible_lines();
        let max_scroll = self.max_scroll();
        let current = self.scroll.min(max_scroll);
        self.scroll = current.saturating_add(visible).min(max_scroll);
    }

    fn scroll_newer(&mut self) {
        let visible = self.visible_lines();
        let max_scroll = self.max_scroll();
        let current = self.scroll.min(max_scroll);
        self.scroll = current.saturating_sub(visible);
    }

    fn history_previous(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.history_cursor {
            None => self.history.len() - 1,
            Some(index) => index.min(self.history.len() - 1).saturating_sub(1),
        };
        self.history_cursor = Some(next);
        self.input = self.history[next].clone();
    }

    fn history_next(&mut self) {
        let Some(index) = self.history_cursor else {
            return;
        };
        if index + 1 < self.history.len() {
            let next = index + 1;
            self.history_cursor = Some(next);
            self.input = self.history[next].clone();
        } else {
            self.history_cursor = None;
            self.input.clear();
        }
    }
}

/// Parse and execute a local `history [count]` command against prior history.
/// Returns `None` when `command`'s first token is not `history`.
fn local_history_output(history: &[String], command: &str) -> Option<Vec<String>> {
    let tokens = match tokenize_local_command(command) {
        Ok(tokens) => tokens,
        Err(()) => {
            // Invalid quoting still belongs to the local history command when
            // the quote-aware first token is `history`; report the history
            // usage error locally instead of leaking a session parse error.
            if first_command_token(command)
                .is_some_and(|first| first.eq_ignore_ascii_case("history"))
            {
                return Some(vec![HISTORY_USAGE_ERROR.to_owned()]);
            }
            return None;
        }
    };
    let first = tokens.first()?;
    if !first.eq_ignore_ascii_case("history") {
        return None;
    }
    let rest = &tokens[1..];
    let count = match rest {
        [] => CONSOLE_HISTORY_DEFAULT,
        [token] => match token.parse::<usize>() {
            Ok(value) => value,
            Err(_) => return Some(vec![HISTORY_USAGE_ERROR.to_owned()]),
        },
        _ => return Some(vec![HISTORY_USAGE_ERROR.to_owned()]),
    };
    if count == 0 {
        return Some(Vec::new());
    }
    let start = history.len().saturating_sub(count);
    Some(
        history
            .iter()
            .enumerate()
            .skip(start)
            .map(|(index, entry)| format!("{}  {entry}", index + 1))
            .collect(),
    )
}

/// Extract the first command token with double-quote and backslash-escape
/// awareness. Used on tokenization failure so quoted `history` prefixes still
/// produce the local usage error. An unterminated quote still yields the
/// accumulated token text.
fn first_command_token(input: &str) -> Option<String> {
    let mut chars = input.trim_start().chars().peekable();
    if chars.peek().is_none() {
        return None;
    }
    let mut token = String::new();
    let mut started = false;
    let mut in_quotes = false;
    while let Some(&ch) = chars.peek() {
        if !in_quotes && ch.is_whitespace() {
            break;
        }
        chars.next();
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                started = true;
            }
            '\\' if in_quotes => match chars.next() {
                Some('"') => {
                    token.push('"');
                    started = true;
                }
                Some('\\') => {
                    token.push('\\');
                    started = true;
                }
                Some(other) => {
                    token.push('\\');
                    token.push(other);
                    started = true;
                }
                None => break,
            },
            other => {
                token.push(other);
                started = true;
            }
        }
    }
    started.then_some(token)
}

/// Split a console line into arguments with the same double-quote and
/// backslash-escape rules as the session debug command tokenizer.
fn tokenize_local_command(input: &str) -> Result<Vec<String>, ()> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    loop {
        while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
            chars.next();
        }
        if chars.peek().is_none() {
            break;
        }
        let mut token = String::new();
        let mut started = false;
        let mut in_quotes = false;
        while let Some(&ch) = chars.peek() {
            if !in_quotes && ch.is_whitespace() {
                break;
            }
            chars.next();
            match ch {
                '"' => {
                    in_quotes = !in_quotes;
                    started = true;
                }
                '\\' if in_quotes => match chars.next() {
                    Some('"') => {
                        token.push('"');
                        started = true;
                    }
                    Some('\\') => {
                        token.push('\\');
                        started = true;
                    }
                    Some(other) => {
                        token.push('\\');
                        token.push(other);
                        started = true;
                    }
                    None => return Err(()),
                },
                other => {
                    token.push(other);
                    started = true;
                }
            }
        }
        if in_quotes {
            return Err(());
        }
        if started {
            tokens.push(token);
        }
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulate_step_request_saturates_at_u32_max() {
        let mut state = DebugConsoleState::new();
        assert_eq!(state.take_step_request(), None);

        state.accumulate_step_request(u32::MAX - 5);
        assert_eq!(state.take_step_request(), Some(u32::MAX - 5));
        assert_eq!(state.take_step_request(), None);

        state.accumulate_step_request(u32::MAX - 5);
        state.accumulate_step_request(10);
        assert_eq!(state.take_step_request(), Some(u32::MAX));
        assert_eq!(state.take_step_request(), None);

        state.accumulate_step_request(u32::MAX);
        state.accumulate_step_request(u32::MAX);
        assert_eq!(state.take_step_request(), Some(u32::MAX));
        assert_eq!(state.take_step_request(), None);
    }

    #[test]
    fn first_command_token_is_quote_aware_for_invalid_history_input() {
        assert_eq!(
            first_command_token("\"history\" \"1").as_deref(),
            Some("history")
        );
        assert_eq!(
            first_command_token("\"HISTORY\" 2").as_deref(),
            Some("HISTORY")
        );
        assert_eq!(first_command_token("\"history").as_deref(), Some("history"));
        assert_eq!(first_command_token("status \"1").as_deref(), Some("status"));
        assert_eq!(first_command_token("   \t  "), None);
    }
}
