//! Debug console text overlay rendering.
//!
//! The debug console is a non-fullscreen bottom panel drawn over the current
//! 640 x 480 frame. [`ConsoleScreenView`] is built by
//! [`crate::app::console::DebugConsoleState`] and contains the pre-sliced
//! visible output lines, the editable input line, paused state, and scroll
//! metadata. Rendering never mutates session state.
//!
//! Styling uses the documented fallback palette: a translucent dark panel with
//! the placeholder gold border, white normal output, selected-colour echo
//! lines (`> ...`), muted footer hints, and the error colour for lines that
//! start with `error:`.

use crate::renderer::{Color, Rect, Renderer};

use super::TextError;
use super::fnt::{Font, FontRole};
use super::layout::{TextStyle, measure_line};
use super::render::{
    TextUiAssets, UI_PLACEHOLDER_BORDER, UI_TEXT_NORMAL, UI_TEXT_SELECTED, draw_role_text,
};
use super::screens::{SCREEN_TEXT_ERROR, SCREEN_TEXT_MUTED};

/// Number of output lines visible in the console panel at one time.
///
/// The console state slices its output to this many lines and clamps scrolling
/// against it.
pub const CONSOLE_VISIBLE_LINES: usize = 10;

/// Canvas rectangle of the bottom console overlay panel.
///
/// Shared with the window fallback path so overlay geometry cannot drift.
pub const CONSOLE_PANEL_RECT: Rect = Rect::new(8.0, 276.0, 624.0, 196.0);
/// Translucent panel fill.
pub const CONSOLE_PANEL_FILL: Color = Color::rgba(8, 8, 12, 236);
/// Panel border colour (the shared placeholder gold border).
pub const CONSOLE_PANEL_BORDER: Color = UI_PLACEHOLDER_BORDER;
/// Horizontal text inset inside the panel.
const CONSOLE_TEXT_X: f32 = 18.0;
/// Text column width inside the panel.
const CONSOLE_TEXT_WIDTH: f32 = 604.0;
/// Header row showing the title, paused state, and scroll indicator.
const CONSOLE_HEADER_RECT: Rect = Rect::new(CONSOLE_TEXT_X, 283.0, CONSOLE_TEXT_WIDTH, 12.0);
/// Vertical offset of the first visible output line.
const CONSOLE_OUTPUT_TOP: f32 = 297.0;
/// Vertical step between visible output lines.
const CONSOLE_OUTPUT_STEP: f32 = 13.0;
/// Height of one output line box.
const CONSOLE_OUTPUT_HEIGHT: f32 = 12.0;
/// Editable input row, including the `> ` prompt and block caret.
const CONSOLE_INPUT_RECT: Rect = Rect::new(CONSOLE_TEXT_X, 430.0, CONSOLE_TEXT_WIDTH, 14.0);
/// Footer hint row.
const CONSOLE_FOOTER_RECT: Rect = Rect::new(CONSOLE_TEXT_X, 449.0, CONSOLE_TEXT_WIDTH, 12.0);
/// Block caret width in canvas pixels.
const CONSOLE_CARET_WIDTH: f32 = 2.0;

/// Pre-sliced, render-ready snapshot of the debug console.
///
/// The state machine in [`crate::app::console`] computes `lines` from its full
/// output buffer using [`CONSOLE_VISIBLE_LINES`] and the current scroll offset.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConsoleScreenView {
    /// Visible output lines, oldest first.
    pub lines: Vec<String>,
    /// Current editable input text.
    pub input: String,
    /// True while the console holds the game paused.
    pub paused: bool,
    /// Number of lines scrolled up from the bottom (`0` means the bottom).
    pub scroll: usize,
    /// Maximum valid scroll offset for the current output buffer.
    pub max_scroll: usize,
    /// Number of output lines above the visible window.
    pub hidden_above: usize,
    /// Footer key-hint text.
    pub footer: String,
}

fn renderer_error(error: crate::renderer::RendererError) -> TextError {
    TextError::Renderer(error.to_string())
}

fn inset(rect: Rect, amount: f32) -> Rect {
    Rect::new(
        rect.x + amount,
        rect.y + amount,
        (rect.width - amount * 2.0).max(0.0),
        (rect.height - amount * 2.0).max(0.0),
    )
}

fn draw_panel(renderer: &mut Renderer, rect: Rect) -> Result<(), TextError> {
    if rect.is_empty() {
        return Ok(());
    }
    renderer
        .draw_ui_rect(rect, CONSOLE_PANEL_BORDER)
        .map_err(renderer_error)?;
    if rect.width > 2.0 && rect.height > 2.0 {
        renderer
            .draw_ui_rect(inset(rect, 1.0), CONSOLE_PANEL_FILL)
            .map_err(renderer_error)?;
    }
    Ok(())
}

fn line_color(line: &str) -> Color {
    if line.starts_with("error:") {
        SCREEN_TEXT_ERROR
    } else if line.starts_with("> ") {
        UI_TEXT_SELECTED
    } else {
        UI_TEXT_NORMAL
    }
}

/// Fit `text` on one line by dropping trailing characters that exceed
/// `max_width`.
fn truncate_right(font: &Font, text: &str, style: &TextStyle, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if measure_line(font, text, style) <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        if measure_line(font, &candidate, style) > max_width {
            break;
        }
        out = candidate;
    }
    out
}

/// Fit `text` on one line by dropping leading characters until the suffix
/// fits `max_width`. Used for the input row so the caret stays visible.
fn truncate_left(font: &Font, text: &str, style: &TextStyle, max_width: f32) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if measure_line(font, text, style) <= max_width {
        return text.to_owned();
    }
    let mut suffix = String::new();
    for ch in text.chars().rev() {
        let mut candidate = String::new();
        candidate.push(ch);
        candidate.push_str(&suffix);
        if measure_line(font, &candidate, style) > max_width {
            break;
        }
        suffix = candidate;
    }
    suffix
}

/// Draw the debug console overlay panel over the current frame.
///
/// The panel occupies the bottom portion of the 640 x 480 canvas so gameplay
/// above it stays visible. Missing fonts are skipped without error, matching
/// the other text UI helpers. Output lines are rendered oldest first; `error:`
/// lines use the error colour and `> ` echo lines use the selected colour.
pub fn draw_console_overlay(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &ConsoleScreenView,
) -> Result<(), TextError> {
    draw_panel(renderer, CONSOLE_PANEL_RECT)?;

    let font = assets.fonts.role(FontRole::Interface, 640);

    // Header: title on the left, paused/scroll status on the right.
    let title_style = TextStyle::left().with_color(UI_TEXT_SELECTED);
    if let Some(font) = font {
        let title = truncate_right(
            font,
            "DEBUG CONSOLE",
            &title_style,
            CONSOLE_HEADER_RECT.width,
        );
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            &title,
            CONSOLE_HEADER_RECT,
            &title_style,
        )?;
    }

    let mut status_parts = Vec::new();
    if view.paused {
        status_parts.push("[PAUSED]".to_owned());
    }
    if view.max_scroll > 0 {
        status_parts.push(format!("scroll {}/{}", view.scroll, view.max_scroll));
    }
    if view.hidden_above > 0 {
        status_parts.push(format!("^{}", view.hidden_above));
    }
    let status = status_parts.join("  ");
    if !status.is_empty() {
        let status_style = TextStyle::right().with_color(if view.paused {
            UI_TEXT_SELECTED
        } else {
            SCREEN_TEXT_MUTED
        });
        if let Some(font) = font {
            let fitted = truncate_right(font, &status, &status_style, CONSOLE_HEADER_RECT.width);
            draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                &fitted,
                CONSOLE_HEADER_RECT,
                &status_style,
            )?;
        }
    }

    // Visible output lines, oldest first.
    for (index, line) in view.lines.iter().take(CONSOLE_VISIBLE_LINES).enumerate() {
        if line.is_empty() {
            continue;
        }
        let rect = Rect::new(
            CONSOLE_TEXT_X,
            CONSOLE_OUTPUT_TOP + index as f32 * CONSOLE_OUTPUT_STEP,
            CONSOLE_TEXT_WIDTH,
            CONSOLE_OUTPUT_HEIGHT,
        );
        let style = TextStyle::left().with_color(line_color(line));
        if let Some(font) = font {
            let fitted = truncate_right(font, line, &style, rect.width);
            draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                &fitted,
                rect,
                &style,
            )?;
        }
    }

    // Input row with `> ` prompt and a block caret after the text.
    let input_style = TextStyle::left().with_color(UI_TEXT_NORMAL);
    if let Some(font) = font {
        let max_text_width = (CONSOLE_INPUT_RECT.width - CONSOLE_CARET_WIDTH - 2.0).max(0.0);
        let prompt_text = format!("> {}", view.input);
        let fitted = truncate_left(font, &prompt_text, &input_style, max_text_width);
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            &fitted,
            CONSOLE_INPUT_RECT,
            &input_style,
        )?;
        let text_width = measure_line(font, &fitted, &input_style).min(max_text_width);
        let caret_height = (font.line_height.max(5) as f32).min(CONSOLE_INPUT_RECT.height);
        let caret_x = (CONSOLE_INPUT_RECT.x + text_width + 1.0)
            .min(CONSOLE_INPUT_RECT.right() - CONSOLE_CARET_WIDTH);
        renderer
            .draw_ui_rect(
                Rect::new(
                    caret_x,
                    CONSOLE_INPUT_RECT.y,
                    CONSOLE_CARET_WIDTH,
                    caret_height,
                ),
                UI_TEXT_SELECTED,
            )
            .map_err(renderer_error)?;
    }

    // Footer key hints.
    if !view.footer.is_empty() {
        let footer_style = TextStyle::left().with_color(SCREEN_TEXT_MUTED);
        if let Some(font) = font {
            let fitted =
                truncate_right(font, &view.footer, &footer_style, CONSOLE_FOOTER_RECT.width);
            draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                &fitted,
                CONSOLE_FOOTER_RECT,
                &footer_style,
            )?;
        }
    }

    Ok(())
}
