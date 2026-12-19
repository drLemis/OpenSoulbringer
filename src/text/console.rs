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
/// Reference scaled line height/step of the shipped `5px*` interface font.
const CONSOLE_REF_LINE_HEIGHT: f32 = 10.0;
const CONSOLE_REF_LINE_STEP: f32 = 11.0;

/// Scale-derived console panel layout shared by the renderer and state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConsolePanelLayout {
    /// Header title/status rectangle.
    pub header_rect: Rect,
    /// First output line top edge.
    pub output_top: f32,
    /// Output line box height.
    pub line_height: f32,
    /// Output line vertical step.
    pub line_step: f32,
    /// Maximum visible output lines that fit between the header and input.
    pub visible_lines: usize,
    /// Editable input rectangle including the prompt and caret row.
    pub input_rect: Rect,
    /// Footer hint rectangle.
    pub footer_rect: Rect,
}

/// Compute the console panel layout for a text scale.
///
/// At the default scale `1.0` this returns the original documented geometry.
/// Larger scales derive row capacity from the same `5px*` metrics so the
/// renderer and `DebugConsoleState` pagination always agree.
pub fn console_layout_for_scale(scale: f32) -> ConsolePanelLayout {
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 2.0)
    } else {
        1.0
    };
    if scale == 1.0 {
        return ConsolePanelLayout {
            header_rect: CONSOLE_HEADER_RECT,
            output_top: CONSOLE_OUTPUT_TOP,
            line_height: CONSOLE_OUTPUT_HEIGHT,
            line_step: CONSOLE_OUTPUT_STEP,
            visible_lines: CONSOLE_VISIBLE_LINES,
            input_rect: CONSOLE_INPUT_RECT,
            footer_rect: CONSOLE_FOOTER_RECT,
        };
    }
    let line_height = CONSOLE_REF_LINE_HEIGHT * scale;
    let line_step = CONSOLE_REF_LINE_STEP * scale;
    let panel_bottom = CONSOLE_PANEL_RECT.bottom();
    let header_rect = Rect::new(
        CONSOLE_TEXT_X,
        CONSOLE_PANEL_RECT.y + 6.0,
        CONSOLE_TEXT_WIDTH,
        line_height,
    );
    let footer_y = panel_bottom - 4.0 - line_height;
    let footer_rect = Rect::new(CONSOLE_TEXT_X, footer_y, CONSOLE_TEXT_WIDTH, line_height);
    let input_height = line_height + 4.0;
    let input_y = footer_y - 2.0 - input_height;
    let input_rect = Rect::new(CONSOLE_TEXT_X, input_y, CONSOLE_TEXT_WIDTH, input_height);
    let output_top = header_rect.bottom() + 4.0;
    let output_available = (input_y - 4.0 - output_top).max(line_height);
    let capacity = (((output_available + (line_step - line_height)) / line_step).floor() as usize)
        .clamp(1, CONSOLE_VISIBLE_LINES);
    ConsolePanelLayout {
        header_rect,
        output_top,
        line_height,
        line_step,
        visible_lines: capacity,
        input_rect,
        footer_rect,
    }
}

/// Maximum visible output lines for a text scale (shared with
/// `DebugConsoleState` pagination).
pub fn console_visible_lines_for_scale(scale: f32) -> usize {
    console_layout_for_scale(scale).visible_lines
}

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
    let scale = assets.text_scale();
    if scale == 1.0 {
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
                let fitted =
                    truncate_right(font, &status, &status_style, CONSOLE_HEADER_RECT.width);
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
        return Ok(());
    }

    // Scale-aware reflow from the shared layout helper so pagination and
    // rendering use identical capacity.
    let layout = console_layout_for_scale(scale);
    let header_rect = layout.header_rect;
    let footer_rect = layout.footer_rect;
    let input_rect = layout.input_rect;
    let output_top = layout.output_top;
    let line_lh = layout.line_height;
    let line_step = layout.line_step;
    let capacity = layout.visible_lines;

    let title_style = TextStyle::left().with_color(UI_TEXT_SELECTED);
    if let Some(font) = font {
        let title = truncate_right(font, "DEBUG CONSOLE", &title_style, header_rect.width);
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            &title,
            header_rect,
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
            let fitted = truncate_right(font, &status, &status_style, header_rect.width);
            draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                &fitted,
                header_rect,
                &status_style,
            )?;
        }
    }

    let start = view.lines.len().saturating_sub(capacity);
    for (index, line) in view.lines[start..].iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let rect = Rect::new(
            CONSOLE_TEXT_X,
            output_top + index as f32 * line_step,
            CONSOLE_TEXT_WIDTH,
            line_lh,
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

    let input_style = TextStyle::left().with_color(UI_TEXT_NORMAL);
    if let Some(font) = font {
        let max_text_width = (input_rect.width - CONSOLE_CARET_WIDTH - 2.0).max(0.0);
        let prompt_text = format!("> {}", view.input);
        let fitted = truncate_left(font, &prompt_text, &input_style, max_text_width);
        let text_rect = Rect::new(input_rect.x, input_rect.y + 2.0, input_rect.width, line_lh);
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            &fitted,
            text_rect,
            &input_style,
        )?;
        let text_width = measure_line(font, &fitted, &input_style).min(max_text_width);
        let caret_height = line_lh.min(input_rect.height);
        let caret_x =
            (input_rect.x + text_width + 1.0).min(input_rect.right() - CONSOLE_CARET_WIDTH);
        renderer
            .draw_ui_rect(
                Rect::new(
                    caret_x,
                    input_rect.y + 2.0,
                    CONSOLE_CARET_WIDTH,
                    caret_height,
                ),
                UI_TEXT_SELECTED,
            )
            .map_err(renderer_error)?;
    }

    if !view.footer.is_empty() {
        let footer_style = TextStyle::left().with_color(SCREEN_TEXT_MUTED);
        if let Some(font) = font {
            let fitted = truncate_right(font, &view.footer, &footer_style, footer_rect.width);
            draw_role_text(
                renderer,
                assets,
                FontRole::Interface,
                640,
                &fitted,
                footer_rect,
                &footer_style,
            )?;
        }
    }

    Ok(())
}
