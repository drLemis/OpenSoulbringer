//! Text measurement, wrapping, alignment, clipping, and glyph-quad layout.
//!
//! Coordinates are 640 x 480 UI canvas units. Glyphs draw at a 1:1 texel to
//! canvas-pixel mapping with nearest sampling, matching the original 640x480
//! text pipeline.

use crate::renderer::{Color, Quad, Rect, Renderer, RendererError, TextureId, UvRect};

use super::fnt::{Font, FontRecord};
use super::page::{FontAtlas, PAGE_WIDTH, QUAD_PIXEL_BIAS, UV_TEXEL_BIAS};

/// Default fallback code used when a source glyph is missing from the font.
pub const DEFAULT_FALLBACK_CODE: u16 = b'?' as u16;

/// Horizontal alignment mode.
///
/// Values match the original text-object field: `0` left, `1` right, `2`
/// center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAlign {
    /// Line starts at the left text-rect edge.
    #[default]
    Left,
    /// Line ends at the right text-rect edge.
    Right,
    /// Line is centered inside the text rect.
    Center,
}

impl TextAlign {
    /// Numeric value from the original text object (`0`, `1`, `2`).
    pub const fn code(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
            Self::Center => 2,
        }
    }
}

/// Style parameters for measurement and layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// Horizontal line alignment.
    pub align: TextAlign,
    /// Apply the font kerning table when laying out adjacent glyphs.
    pub kerning: bool,
    /// Extra letter spacing in pixels added to `font.letter_spacing`.
    pub letter_spacing: i32,
    /// Extra leading added to every line step.
    pub extra_leading: i32,
    /// Vertex tint multiplied with the palette-decoded glyph page.
    pub color: Color,
    /// Code used when a source character is absent from the font. `None`
    /// skips the glyph and advances by the space width.
    pub fallback: Option<u16>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            align: TextAlign::Left,
            kerning: true,
            letter_spacing: 0,
            extra_leading: 0,
            color: Color::WHITE,
            fallback: Some(DEFAULT_FALLBACK_CODE),
        }
    }
}

impl TextStyle {
    /// Default left-aligned white style with kerning enabled.
    pub fn left() -> Self {
        Self::default()
    }

    /// Default style centered within each line.
    pub fn centered() -> Self {
        Self {
            align: TextAlign::Center,
            ..Self::default()
        }
    }

    /// Default style right-aligned within each line.
    pub fn right() -> Self {
        Self {
            align: TextAlign::Right,
            ..Self::default()
        }
    }

    /// Replace alignment.
    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Replace kerning enable.
    pub fn with_kerning(mut self, kerning: bool) -> Self {
        self.kerning = kerning;
        self
    }

    /// Replace extra letter spacing.
    pub fn with_letter_spacing(mut self, letter_spacing: i32) -> Self {
        self.letter_spacing = letter_spacing;
        self
    }

    /// Replace extra leading.
    pub fn with_extra_leading(mut self, extra_leading: i32) -> Self {
        self.extra_leading = extra_leading;
        self
    }

    /// Replace text tint color.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Replace the missing-glyph fallback code.
    pub fn with_fallback(mut self, fallback: Option<u16>) -> Self {
        self.fallback = fallback;
        self
    }
}

/// One positioned glyph quad in 640 x 480 canvas units.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphQuad {
    /// Source code unit from the input text.
    pub code: u16,
    /// Resolved glyph code (`code`, or the fallback code when substituted).
    pub glyph_code: u16,
    /// Font-page material (`0x4E..=0x51`).
    pub material: i32,
    /// Destination canvas rectangle including the `+/-1/32` pixel bias and
    /// clipped to the text rect.
    pub dest: Rect,
    /// Normalized source UV rectangle including the `+/-1/32` texel bias.
    pub uv: UvRect,
    /// Vertex tint.
    pub color: Color,
}

impl GlyphQuad {
    /// True when the destination rectangle has no area.
    pub fn is_empty(&self) -> bool {
        self.dest.is_empty()
    }

    /// Convert this glyph to a textured UI quad using `texture`.
    pub fn to_quad(&self, texture: TextureId) -> Quad {
        Quad::textured(texture, self.dest)
            .with_uv(self.uv)
            .with_color(self.color)
    }
}

/// One wrapped line in a [`TextLayout`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Zero-based line index in the paragraph flow.
    pub line_index: usize,
    /// Line text without the line-break character.
    pub text: String,
    /// Left x position after alignment.
    pub x: f32,
    /// Top y position of the line's `line_height` box.
    pub y: f32,
    /// Measured line width in pixels.
    pub width: f32,
    /// True when the line fits vertically inside the text rect.
    pub visible: bool,
}

/// Result of [`layout_text`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    /// Text rectangle used for wrapping, alignment, and clipping.
    pub rect: Rect,
    /// Renderable glyph quads in line order.
    pub glyphs: Vec<GlyphQuad>,
    /// All wrapped lines, including lines that did not fit vertically.
    pub lines: Vec<TextLine>,
    /// Maximum measured line width.
    pub width: f32,
    /// Full wrapped content height: `(lines - 1) * line_step + line_height`.
    pub height: f32,
    /// Effective line step (`line_height + line_gap + extra_leading`).
    pub line_step: f32,
    /// Total wrapped lines.
    pub total_lines: usize,
    /// Lines that fit within the text rect vertically.
    pub visible_lines: usize,
    /// Missing source codes in first-occurrence order.
    pub missing: Vec<u16>,
    /// True when at least one wrapped line did not fit in the text rect.
    pub overflow: bool,
}

/// Metrics returned by [`measure_text`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextMetrics {
    /// Maximum line width.
    pub width: f32,
    /// Wrapped content height: `(line_count - 1) * line_step + line_height`.
    pub height: f32,
    /// Number of wrapped lines (`0` for an empty string).
    pub line_count: usize,
    /// Font line height.
    pub line_height: i32,
    /// Effective base line step before scaling.
    pub line_step: i32,
    /// Scaled font line height in canvas pixels.
    pub scaled_line_height: f32,
    /// Scaled effective line step in canvas pixels.
    pub scaled_line_step: f32,
    /// Missing source codes in first-occurrence order.
    pub missing: Vec<u16>,
}

struct Resolved<'a> {
    code: u16,
    glyph_code: u16,
    record: Option<&'a FontRecord>,
    fallback_used: bool,
}

fn char_to_code(ch: char) -> u16 {
    u32::try_from(ch as u32)
        .ok()
        .and_then(|value| u16::try_from(value).ok())
        .unwrap_or(u16::MAX)
}

fn resolve_glyph<'a>(font: &'a Font, code: u16, style: &TextStyle) -> Resolved<'a> {
    if let Some(record) = font.glyph(code) {
        return Resolved {
            code,
            glyph_code: code,
            record: Some(record),
            fallback_used: false,
        };
    }
    if code != b' ' as u16 {
        if let Some(fallback) = style.fallback {
            if fallback != code {
                if let Some(record) = font.glyph(fallback) {
                    return Resolved {
                        code,
                        glyph_code: fallback,
                        record: Some(record),
                        fallback_used: true,
                    };
                }
            }
        }
    }
    Resolved {
        code,
        glyph_code: code,
        record: None,
        fallback_used: false,
    }
}

fn push_unique(codes: &mut Vec<u16>, code: u16) {
    if !codes.contains(&code) {
        codes.push(code);
    }
}

fn advance_for(
    font: &Font,
    resolved: &Resolved<'_>,
    next_code: Option<u16>,
    style: &TextStyle,
    spacing: f32,
) -> f32 {
    let width = match resolved.record {
        Some(record) => record.width.max(0) as f32,
        None => font.space_width().max(0) as f32,
    };
    let step = if style.kerning && resolved.record.is_some() {
        next_code
            .and_then(|next| font.kerning(resolved.glyph_code, next))
            .map(|adjust| adjust as f32)
            .unwrap_or(1.0)
    } else {
        1.0
    };
    let scale = font.scale();
    // Non-textured space records (material 0) advance by their width without
    // the +1 inter-glyph step; this matches the measured main-menu label and
    // copyright spans in the original 640x480 captures.
    if resolved.record.is_some_and(|record| record.material == 0) {
        return (width + spacing) * scale;
    }
    (width + spacing + step) * scale
}

fn measure_chars(
    font: &Font,
    chars: &[char],
    style: &TextStyle,
    mut missing: Option<&mut Vec<u16>>,
) -> f32 {
    let resolved: Vec<Resolved<'_>> = chars
        .iter()
        .map(|&ch| resolve_glyph(font, char_to_code(ch), style))
        .collect();
    let spacing = (font.letter_spacing + style.letter_spacing) as f32;
    let mut width = 0.0f32;
    for (index, item) in resolved.iter().enumerate() {
        if let Some(out) = missing.as_deref_mut() {
            if item.fallback_used || item.record.is_none() {
                push_unique(out, item.code);
            }
        }
        let next_code = resolved.get(index + 1).map(|next| next.glyph_code);
        width += advance_for(font, item, next_code, style, spacing);
    }
    width
}

/// Measure the horizontal advance of one word or line run without wrapping.
pub fn measure_word(font: &Font, word: &str, style: &TextStyle) -> f32 {
    let chars: Vec<char> = word.chars().collect();
    measure_chars(font, &chars, style, None)
}

/// Measure one line run without wrapping. Newline characters are treated as
/// ordinary missing glyphs; use [`measure_text`] for multi-line text.
pub fn measure_line(font: &Font, line: &str, style: &TextStyle) -> f32 {
    measure_word(font, line, style)
}

#[derive(Debug, Clone)]
struct LineDraft {
    chars: Vec<char>,
}

fn wrap_text(font: &Font, text: &str, style: &TextStyle, max_width: f32) -> Vec<LineDraft> {
    if text.is_empty() {
        return Vec::new();
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    for paragraph in normalized.split('\n') {
        let mut current: Vec<char> = Vec::new();
        let mut pending_spaces: Vec<char> = Vec::new();
        let mut chars = paragraph.chars().peekable();
        while let Some(&ch) = chars.peek() {
            if ch.is_whitespace() {
                pending_spaces.push(ch);
                chars.next();
                continue;
            }
            let mut word = Vec::new();
            while let Some(&next) = chars.peek() {
                if next.is_whitespace() {
                    break;
                }
                word.push(next);
                chars.next();
            }
            if !current.is_empty() {
                let mut candidate = current.clone();
                candidate.extend(pending_spaces.iter().copied());
                candidate.extend(word.iter().copied());
                let width = measure_chars(font, &candidate, style, None);
                if max_width.is_finite() && width > max_width + 1.0e-4 {
                    lines.push(LineDraft {
                        chars: std::mem::take(&mut current),
                    });
                    pending_spaces.clear();
                }
            }
            current.extend(pending_spaces.drain(..));
            current.extend(word);
        }
        current.extend(pending_spaces);
        lines.push(LineDraft { chars: current });
    }
    lines
}

/// Measure wrapped text without producing glyph quads.
///
/// `max_width = None` disables wrapping (only explicit line breaks split
/// lines). Line stepping is `font.line_height + font.line_gap +
/// style.extra_leading`.
pub fn measure_text(
    font: &Font,
    text: &str,
    style: &TextStyle,
    max_width: Option<f32>,
) -> TextMetrics {
    let width_limit = max_width.unwrap_or(f32::INFINITY);
    let drafts = wrap_text(font, text, style, width_limit);
    let line_step = font.line_step(style.extra_leading);
    let scaled_line_step = font.scaled_line_step(style.extra_leading);
    let scaled_line_height = font.scaled_line_height();
    let mut missing = Vec::new();
    let mut width = 0.0f32;
    for draft in &drafts {
        let line_width = measure_chars(font, &draft.chars, style, Some(&mut missing));
        width = width.max(line_width);
    }
    let line_count = drafts.len();
    let height = if line_count == 0 {
        0.0
    } else {
        (line_count - 1) as f32 * scaled_line_step + scaled_line_height
    };
    TextMetrics {
        width,
        height,
        line_count,
        line_height: font.line_height,
        line_step,
        scaled_line_height,
        scaled_line_step,
        missing,
    }
}

/// Wrap, align, clip, and lay out `text` inside `rect`.
///
/// Wrapping uses `rect.width`; lines whose `y + line_height` exceeds
/// `rect.bottom()` are marked not visible and emit no glyphs. Every emitted
/// quad is clipped to `rect` after the documented `+/-1/32` corner bias, so
/// all destinations lie inside `rect`.
pub fn layout_text(font: &Font, text: &str, rect: Rect, style: &TextStyle) -> TextLayout {
    let max_width = if rect.width.is_finite() {
        rect.width.max(0.0)
    } else {
        f32::INFINITY
    };
    let drafts = wrap_text(font, text, style, max_width);
    let line_step_f = font.scaled_line_step(style.extra_leading);
    let line_height_f = font.scaled_line_height();
    let rect_has_area =
        rect.width.is_finite() && rect.height.is_finite() && rect.width > 0.0 && rect.height > 0.0;

    let mut missing = Vec::new();
    let mut measured_widths = Vec::with_capacity(drafts.len());
    for draft in &drafts {
        measured_widths.push(measure_chars(font, &draft.chars, style, Some(&mut missing)));
    }
    let max_line_width = measured_widths
        .iter()
        .copied()
        .fold(0.0f32, |left, right| left.max(right));

    let mut lines = Vec::with_capacity(drafts.len());
    let mut glyphs = Vec::new();
    let mut visible_lines = 0usize;
    let spacing = (font.letter_spacing + style.letter_spacing) as f32;

    for (line_index, (draft, line_width)) in drafts
        .iter()
        .zip(measured_widths.iter().copied())
        .enumerate()
    {
        let y = rect.y + line_index as f32 * line_step_f;
        let visible =
            rect_has_area && y + line_height_f <= rect.bottom() + 1.0e-4 && y < rect.bottom();
        let x = match style.align {
            TextAlign::Left => rect.x,
            TextAlign::Right => rect.x + rect.width - line_width,
            TextAlign::Center => rect.x + (rect.width - line_width) * 0.5,
        };
        if visible {
            visible_lines += 1;
            emit_line_glyphs(font, &draft.chars, x, y, rect, style, spacing, &mut glyphs);
        }
        lines.push(TextLine {
            line_index,
            text: draft.chars.iter().collect(),
            x,
            y,
            width: line_width,
            visible,
        });
    }

    let total_lines = lines.len();
    let height = if total_lines == 0 {
        0.0
    } else {
        (total_lines - 1) as f32 * line_step_f + line_height_f
    };
    let overflow = total_lines > visible_lines;
    TextLayout {
        rect,
        glyphs,
        lines,
        width: max_line_width,
        height,
        line_step: line_step_f,
        total_lines,
        visible_lines,
        missing,
        overflow,
    }
}

/// Result of laying out a vertically scrollable text region.
///
/// Returned by [`layout_text_scrolled`]. The embedded [`TextLayout`] contains
/// only the visible slice positioned inside the original text rectangle;
/// `max_scroll` is the clamped maximum first visible line index.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrolledTextLayout {
    /// Layout of the visible lines, positioned inside the requested rect.
    pub layout: TextLayout,
    /// Total wrapped lines before scrolling.
    pub total_lines: usize,
    /// Number of lines the rect can show at once.
    pub visible_lines: usize,
    /// Maximum valid first visible line index (`total_lines - visible_lines`).
    pub max_scroll: usize,
    /// Clamped first visible line index used for `layout`.
    pub scroll: usize,
}

/// Wrap `text` inside `rect` and lay out the visible slice starting at
/// `scroll` wrapped lines.
///
/// `scroll` is clamped to `total_lines.saturating_sub(visible_lines)`. Lines
/// before `scroll` are skipped; the remaining visible lines are positioned as
/// if they started at `rect.y` and are clipped to `rect`, matching
/// [`layout_text`] glyph clipping. `TextLayout::line_index` still records the
/// original wrapped line index so callers can derive scrollbar positions.
pub fn layout_text_scrolled(
    font: &Font,
    text: &str,
    rect: Rect,
    style: &TextStyle,
    scroll: usize,
) -> ScrolledTextLayout {
    let max_width = if rect.width.is_finite() {
        rect.width.max(0.0)
    } else {
        f32::INFINITY
    };
    let drafts = wrap_text(font, text, style, max_width);
    let line_step_f = font.scaled_line_step(style.extra_leading);
    let line_height_f = font.scaled_line_height();
    let rect_has_area =
        rect.width.is_finite() && rect.height.is_finite() && rect.width > 0.0 && rect.height > 0.0;
    let total_lines = drafts.len();

    let mut visible_capacity = 0usize;
    if rect_has_area {
        while visible_capacity < total_lines {
            let y = visible_capacity as f32 * line_step_f;
            if y + line_height_f <= rect.height + 1.0e-4 && y < rect.height {
                visible_capacity += 1;
            } else {
                break;
            }
        }
    }
    let max_scroll = total_lines.saturating_sub(visible_capacity);
    let scroll = scroll.min(max_scroll);

    let mut missing = Vec::new();
    let mut measured_widths = Vec::with_capacity(total_lines);
    for draft in &drafts {
        measured_widths.push(measure_chars(font, &draft.chars, style, Some(&mut missing)));
    }
    let max_line_width = measured_widths
        .iter()
        .copied()
        .fold(0.0f32, |left, right| left.max(right));

    let spacing = (font.letter_spacing + style.letter_spacing) as f32;
    let mut lines = Vec::with_capacity(total_lines);
    let mut glyphs = Vec::new();
    let mut emitted_visible = 0usize;
    for (line_index, (draft, line_width)) in drafts
        .iter()
        .zip(measured_widths.iter().copied())
        .enumerate()
    {
        let slice_index = line_index.saturating_sub(scroll);
        let y = rect.y + slice_index as f32 * line_step_f;
        let visible = line_index >= scroll
            && rect_has_area
            && y + line_height_f <= rect.bottom() + 1.0e-4
            && y < rect.bottom();
        let x = match style.align {
            TextAlign::Left => rect.x,
            TextAlign::Right => rect.x + rect.width - line_width,
            TextAlign::Center => rect.x + (rect.width - line_width) * 0.5,
        };
        if visible {
            emitted_visible += 1;
            emit_line_glyphs(font, &draft.chars, x, y, rect, style, spacing, &mut glyphs);
        }
        lines.push(TextLine {
            line_index,
            text: draft.chars.iter().collect(),
            x,
            y,
            width: line_width,
            visible,
        });
    }

    let height = if total_lines == 0 {
        0.0
    } else {
        (total_lines - 1) as f32 * line_step_f + line_height_f
    };
    let layout = TextLayout {
        rect,
        glyphs,
        lines,
        width: max_line_width,
        height,
        line_step: line_step_f,
        total_lines,
        visible_lines: emitted_visible,
        missing,
        overflow: total_lines > emitted_visible,
    };
    ScrolledTextLayout {
        layout,
        total_lines,
        visible_lines: visible_capacity,
        max_scroll,
        scroll,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_line_glyphs(
    font: &Font,
    chars: &[char],
    start_x: f32,
    line_y: f32,
    clip: Rect,
    style: &TextStyle,
    spacing: f32,
    out: &mut Vec<GlyphQuad>,
) {
    let resolved: Vec<Resolved<'_>> = chars
        .iter()
        .map(|&ch| resolve_glyph(font, char_to_code(ch), style))
        .collect();
    let scale = font.scale();
    let mut pen_x = start_x;
    for (index, item) in resolved.iter().enumerate() {
        let next_code = resolved.get(index + 1).map(|next| next.glyph_code);
        if let Some(record) = item.record {
            if !record.is_blank() {
                let glyph_x0 = pen_x;
                let glyph_y0 = line_y + record.y_offset as f32 * scale;
                let glyph_x1 = glyph_x0 + record.width as f32 * scale;
                let glyph_y1 = glyph_y0 + record.height as f32 * scale;
                let clip_x0 = glyph_x0.max(clip.x);
                let clip_y0 = glyph_y0.max(clip.y);
                let clip_x1 = glyph_x1.min(clip.right());
                let clip_y1 = glyph_y1.min(clip.bottom());
                if clip_x1 > clip_x0 && clip_y1 > clip_y0 {
                    let dx = clip_x0 - glyph_x0;
                    let dy = clip_y0 - glyph_y0;
                    let visible_w = clip_x1 - clip_x0;
                    let visible_h = clip_y1 - clip_y0;
                    let texel_u = record.u as f32 + dx / scale;
                    let texel_v = record.v as f32 + dy / scale;

                    let ideal = Rect::from_min_max(
                        clip_x0 - QUAD_PIXEL_BIAS,
                        clip_y0 - QUAD_PIXEL_BIAS,
                        clip_x1 + QUAD_PIXEL_BIAS,
                        clip_y1 + QUAD_PIXEL_BIAS,
                    );
                    let dest = ideal.intersect(clip);
                    if dest.width > 0.0 && dest.height > 0.0 {
                        let removed_left = (dest.x - ideal.x) / scale;
                        let removed_top = (dest.y - ideal.y) / scale;
                        let removed_right = (ideal.right() - dest.right()) / scale;
                        let removed_bottom = (ideal.bottom() - dest.bottom()) / scale;
                        let page = PAGE_WIDTH as f32;
                        let u0 = texel_u - UV_TEXEL_BIAS + removed_left;
                        let v0 = texel_v - UV_TEXEL_BIAS + removed_top;
                        let u1 = texel_u + visible_w / scale + UV_TEXEL_BIAS - removed_right;
                        let v1 = texel_v + visible_h / scale + UV_TEXEL_BIAS - removed_bottom;
                        let uv = UvRect::new(u0 / page, v0 / page, u1 / page, v1 / page);
                        out.push(GlyphQuad {
                            code: item.code,
                            glyph_code: item.glyph_code,
                            material: record.material,
                            dest,
                            uv,
                            color: style.color,
                        });
                    }
                }
            }
        }
        pen_x += advance_for(font, item, next_code, style, spacing);
    }
}

/// Offsets in canvas pixels for the opt-in dark text outline/shadow pass.
pub const CONTRAST_OUTLINE_OFFSETS: [(f32, f32); 8] = [
    (1.0, 0.0),
    (-1.0, 0.0),
    (0.0, 1.0),
    (0.0, -1.0),
    (1.0, 1.0),
    (-1.0, 1.0),
    (1.0, -1.0),
    (-1.0, -1.0),
];

/// Draw every glyph in `layout` through `renderer` as flat 640 x 480 UI quads.
///
/// Glyphs whose material has no uploaded atlas texture are skipped. Returns
/// the number of normal glyph quads recorded. With `contrast` on, a dark
/// 1-pixel outline pass is drawn behind the glyphs first; the default `false`
/// path records the exact same quads as the original renderer.
pub fn draw_layout_with_options(
    renderer: &mut Renderer,
    atlas: &FontAtlas,
    layout: &TextLayout,
    contrast: bool,
) -> Result<usize, RendererError> {
    if contrast {
        for glyph in &layout.glyphs {
            if let Some(texture) = atlas.texture(glyph.material) {
                for (dx, dy) in CONTRAST_OUTLINE_OFFSETS {
                    let mut quad = glyph.to_quad(texture);
                    quad.dest.x += dx;
                    quad.dest.y += dy;
                    quad.color = Color::BLACK;
                    renderer.draw_ui_quad(&quad)?;
                }
            }
        }
    }
    let mut drawn = 0usize;
    for glyph in &layout.glyphs {
        if let Some(texture) = atlas.texture(glyph.material) {
            renderer.draw_ui_quad(&glyph.to_quad(texture))?;
            drawn += 1;
        }
    }
    Ok(drawn)
}

/// Draw every glyph in `layout` through `renderer` with the original draw
/// path (no contrast outline).
pub fn draw_layout(
    renderer: &mut Renderer,
    atlas: &FontAtlas,
    layout: &TextLayout,
) -> Result<usize, RendererError> {
    draw_layout_with_options(renderer, atlas, layout, false)
}

/// Lay out and draw `text` in one call. Returns the layout and the number of
/// recorded quads.
pub fn draw_text(
    renderer: &mut Renderer,
    font: &Font,
    atlas: &FontAtlas,
    text: &str,
    rect: Rect,
    style: &TextStyle,
) -> Result<(TextLayout, usize), RendererError> {
    let layout = layout_text(font, text, rect, style);
    let drawn = draw_layout(renderer, atlas, &layout)?;
    Ok((layout, drawn))
}
