//! Rendering for the original vanilla spell screen (#76).
//!
//! Layout coordinates are in the fixed 640 x 480 UI canvas. The original
//! `spel*.bin` palette tiles compose the full-screen background; the clean
//! content field is approximately `x=105..534`, `y=57..377` between the header
//! band (`y=0..47`) and footer band (`y=387..420`). Widget rectangles in this
//! module are documented approximations placed inside that field.
//!
//! When the tile background is absent (synthetic fixtures), a clean dark/gold
//! fallback panel is drawn instead. Both paths render the same view structs
//! and deterministic text. The optional `SPELLEX.BIN` 256 x 256 sheet is drawn
//! as a decorative examine sprite in the detail pane header using the top-left
//! 64 x 64 sprite cell (`UV 0..0.25`).

use crate::renderer::{Color, Quad, Rect, Renderer, UvRect};

use super::TextError;
use super::fnt::FontRole;
use super::layout::TextStyle;
use super::render::{
    TextUiAssets, TileBackground, UI_PLACEHOLDER_BORDER, UI_TEXT_NORMAL, UI_TEXT_SELECTED,
    draw_role_text,
};
use super::screens::{ROW_HOVER_FILL, ROW_SELECTED_FILL, SCREEN_TEXT_ERROR, SCREEN_TEXT_MUTED};

/// Full-screen fallback background.
pub const SPELL_FALLBACK_BG: Color = Color::rgb(12, 12, 20);
/// Fallback panel fill.
pub const SPELL_FALLBACK_PANEL: Color = Color::rgba(16, 15, 24, 248);
/// Fallback panel border.
pub const SPELL_FALLBACK_BORDER: Color = Color::rgb(168, 138, 72);
/// Subtle selected-row fill over the original spell background.
pub const SPELL_SELECTED_FILL: Color = Color::rgba(96, 78, 34, 200);
/// Subtle hover fill over the original spell background.
pub const SPELL_HOVER_FILL: Color = Color::rgba(60, 52, 36, 150);

/// Clean content field measured inside the original `spel` tile background.
pub const SPELL_CONTENT_RECT: Rect = Rect::new(105.0, 57.0, 429.0, 320.0);
/// Header title (book title) rectangle.
pub const SPELL_TITLE_RECT: Rect = Rect::new(112.0, 8.0, 336.0, 26.0);
/// Header subtitle (book/school summary) rectangle.
pub const SPELL_SUBTITLE_RECT: Rect = Rect::new(112.0, 30.0, 400.0, 16.0);
/// Header Back label region; clicking it closes the spell screen.
pub const SPELL_BACK_RECT: Rect = Rect::new(536.0, 12.0, 64.0, 24.0);
/// Left spell list column inside the clean field.
pub const SPELL_LIST_RECT: Rect = Rect::new(114.0, 68.0, 144.0, 300.0);
/// Number of visible spell rows in the list column.
pub const SPELL_VISIBLE_ROWS: usize = 5;
/// Right detail pane inside the clean field.
pub const SPELL_DETAIL_RECT: Rect = Rect::new(268.0, 68.0, 256.0, 302.0);
/// Decorative `SPELLEX.BIN` examine sprite rectangle (top-right of detail).
pub const SPELL_EXAMINE_RECT: Rect = Rect::new(452.0, 72.0, 64.0, 64.0);
/// Selected spell name rectangle in the detail pane.
pub const SPELL_DETAIL_NAME_RECT: Rect = Rect::new(276.0, 74.0, 166.0, 24.0);
/// Element line in the detail pane.
pub const SPELL_ELEMENT_RECT: Rect = Rect::new(276.0, 102.0, 166.0, 18.0);
/// Target line in the detail pane.
pub const SPELL_TARGET_RECT: Rect = Rect::new(276.0, 120.0, 166.0, 18.0);
/// Description label rectangle.
pub const SPELL_DESCRIPTION_LABEL_RECT: Rect = Rect::new(276.0, 144.0, 240.0, 16.0);
/// Wrapped description text rectangle.
pub const SPELL_DESCRIPTION_RECT: Rect = Rect::new(276.0, 162.0, 240.0, 120.0);
/// Mana cost / magic requirement line.
pub const SPELL_COST_RECT: Rect = Rect::new(276.0, 286.0, 240.0, 18.0);
/// Cast feedback status line.
pub const SPELL_STATUS_RECT: Rect = Rect::new(276.0, 310.0, 240.0, 32.0);
/// Footer controls hint inside the footer band.
pub const SPELL_FOOTER_RECT: Rect = Rect::new(112.0, 388.0, 416.0, 16.0);

/// One visible spell row in the left list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellRowView {
    /// Action ID of the spell (`actions.dat` record ID).
    pub action_id: i32,
    /// Spell name localization key or literal, resolved at draw time.
    pub name: String,
    /// Mana cost shown on the second row line.
    pub cost: u16,
    /// True when the character has learned this spell.
    pub learned: bool,
    /// True when the session reports the spell as currently castable.
    pub enabled: bool,
    pub selected: bool,
    pub hovered: bool,
}

/// View for the original-layout spell screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellScreenView {
    /// School book title localization key (or literal fallback).
    pub title: String,
    /// School canonical label used as the title fallback.
    pub school: String,
    /// Book/spell summary or tab hint.
    pub subtitle: String,
    pub rows: Vec<SpellRowView>,
    /// Selected spell name key or literal.
    pub selected_name: String,
    /// Element localization key or literal.
    pub element: String,
    /// Target description or literal.
    pub target: String,
    /// Description localization key or literal.
    pub description: String,
    /// Mana cost / magic requirement summary line.
    pub cost_line: String,
    /// Last cast result or error feedback.
    pub status_line: Option<String>,
    /// Localization key of the last successfully cast spell in `status_line`.
    pub status_name_key: Option<String>,
    /// Raw spell label fallback for the last successful cast.
    pub status_name_fallback: Option<String>,
    pub footer: String,
}

fn renderer_error(error: crate::renderer::RendererError) -> TextError {
    TextError::Renderer(error.to_string())
}

fn draw_box(
    renderer: &mut Renderer,
    rect: Rect,
    fill: Color,
    border: Option<Color>,
) -> Result<(), TextError> {
    if rect.is_empty() {
        return Ok(());
    }
    match border {
        Some(border) => {
            renderer
                .draw_ui_rect(rect, border)
                .map_err(renderer_error)?;
            if rect.width > 2.0 && rect.height > 2.0 {
                renderer
                    .draw_ui_rect(
                        Rect::new(
                            rect.x + 1.0,
                            rect.y + 1.0,
                            rect.width - 2.0,
                            rect.height - 2.0,
                        ),
                        fill,
                    )
                    .map_err(renderer_error)?;
            }
        }
        None => {
            renderer.draw_ui_rect(rect, fill).map_err(renderer_error)?;
        }
    }
    Ok(())
}

fn vcenter_rect(area: Rect, line_height: f32) -> Rect {
    let height = line_height.max(1.0);
    let y = area.y + ((area.height - height) * 0.5).max(0.0);
    Rect::new(area.x, y, area.width, height)
}

fn draw_text(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    role: FontRole,
    text: &str,
    rect: Rect,
    style: &TextStyle,
) -> Result<(), TextError> {
    draw_role_text(renderer, assets, role, 640, text, rect, style).map(|_| ())
}

fn draw_text_vcenter(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    role: FontRole,
    text: &str,
    area: Rect,
    style: &TextStyle,
) -> Result<(), TextError> {
    let Some(font) = assets.fonts.role(role, 640) else {
        return Ok(());
    };
    let rect = vcenter_rect(area, font.scaled_line_height());
    draw_text(renderer, assets, role, text, rect, style)
}

/// Resolve a spell/panel localization key with known English fallbacks when
/// the localizer has no entry for the key.
fn resolve_spell_text<'a>(
    assets: &'a TextUiAssets,
    key_or_literal: &'a str,
) -> std::borrow::Cow<'a, str> {
    if let Some(value) = assets.localizer.lookup(key_or_literal) {
        return std::borrow::Cow::Borrowed(value);
    }
    let lower = key_or_literal.to_ascii_lowercase();
    let fallback = match lower.as_str() {
        "e_pan167" => Some("Back"),
        "e_pan191" => Some("Element"),
        "e_pan192" => Some("Target"),
        "e_pan193" => Some("Description"),
        "e_pan095" => Some("Fire"),
        "e_pan096" => Some("Spirit"),
        "e_pan097" => Some("Air"),
        "e_pan098" => Some("Earth"),
        "e_pan099" => Some("Water"),
        _ => None,
    };
    match fallback {
        Some(literal) => std::borrow::Cow::Borrowed(literal),
        None => std::borrow::Cow::Borrowed(key_or_literal),
    }
}

fn resolve_spell_title(assets: &TextUiAssets, view: &SpellScreenView) -> String {
    if let Some(title) = assets.localizer.lookup(&view.title) {
        return title.to_owned();
    }
    if !view.school.trim().is_empty() {
        return view.school.clone();
    }
    if !view.title.trim().is_empty() {
        return view.title.clone();
    }
    "Spell".to_owned()
}

/// Resolve the localized spell name inside the spell screen status line.
///
/// Successful casts carry the spell name localization key in
/// [`SpellScreenView::status_name_key`] and the raw action label fallback in
/// [`SpellScreenView::status_name_fallback`]. When the localizer has the key,
/// the displayed status line replaces the raw label with the localized name;
/// when it does not, the raw label (or key) is kept unchanged. Error lines
/// without a name key are returned unchanged.
pub fn resolved_spell_status_line(assets: &TextUiAssets, view: &SpellScreenView) -> Option<String> {
    let line = view.status_line.as_deref()?;
    let Some(key) = view
        .status_name_key
        .as_deref()
        .filter(|key| !key.trim().is_empty())
    else {
        return Some(line.to_owned());
    };
    let fallback = view
        .status_name_fallback
        .as_deref()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or(key);
    let resolved_name = assets.localizer.lookup(key).unwrap_or(fallback);
    if line.contains(fallback) {
        Some(line.replacen(fallback, resolved_name, 1))
    } else if key != fallback && line.contains(key) {
        Some(line.replacen(key, resolved_name, 1))
    } else {
        Some(line.to_owned())
    }
}

/// Row rectangle for one visible spell row in the left list column.
pub fn spell_row_rect(index: usize) -> Rect {
    Rect::new(
        SPELL_LIST_RECT.x,
        SPELL_LIST_RECT.y + index as f32 * 48.0,
        SPELL_LIST_RECT.width,
        42.0,
    )
}

fn spell_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(1.0, 2.0)
    } else {
        1.0
    }
}

/// Number of spell list rows that fit in the fixed list column at `scale`.
/// The default `1.0` keeps the original five-row window. At larger scales the
/// two-line interface rows need more pitch, so the window shrinks.
pub fn spell_visible_rows(scale: f32) -> usize {
    let scale = spell_scale(scale);
    if scale == 1.0 {
        return SPELL_VISIBLE_ROWS;
    }
    // Both the name and the mana-cost line can wrap to two lines at large
    // scales (two lines = 21 * scale each) plus small padding.
    let min_pitch = 42.0 * scale + 4.0;
    let rows = (SPELL_LIST_RECT.height / min_pitch).floor() as usize;
    rows.clamp(1, SPELL_VISIBLE_ROWS)
}

/// Scale-aware spell row rectangle. Rows never overlap and stay inside the
/// original list column.
pub fn spell_row_rect_for(scale: f32, index: usize) -> Rect {
    let scale = spell_scale(scale);
    if scale == 1.0 {
        return spell_row_rect(index);
    }
    let visible = spell_visible_rows(scale);
    let pitch = SPELL_LIST_RECT.height / visible as f32;
    let height = (pitch - 2.0).max(42.0);
    Rect::new(
        SPELL_LIST_RECT.x,
        SPELL_LIST_RECT.y + index as f32 * pitch,
        SPELL_LIST_RECT.width,
        height,
    )
}

/// Name and cost text rectangles inside a scaled spell row. At scale `1.0`
/// these match the original fixed row placement.
pub fn spell_row_text_rects_for(scale: f32, index: usize) -> (Rect, Rect) {
    let scale = spell_scale(scale);
    let rect = spell_row_rect_for(scale, index);
    let inner_x = rect.x + 4.0;
    let inner_w = (rect.width - 8.0).max(0.0);
    if scale == 1.0 {
        return (
            Rect::new(inner_x, rect.y + 3.0, inner_w, 18.0),
            Rect::new(inner_x, rect.y + 21.0, inner_w, 16.0),
        );
    }
    let line_h = 10.0 * scale;
    let two_line_h = 21.0 * scale;
    let cost_rect = Rect::new(
        inner_x,
        (rect.bottom() - 2.0 - two_line_h).max(rect.y),
        inner_w,
        two_line_h,
    );
    let name_top = rect.y + 2.0;
    let name_height = (cost_rect.y - 2.0 - name_top).max(line_h);
    (
        Rect::new(inner_x, name_top, inner_w, name_height),
        cost_rect,
    )
}

fn draw_spell_text_area(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    text: &str,
    area: Rect,
    style: &TextStyle,
) -> Result<(), TextError> {
    let Some(font) = assets.fonts.role(FontRole::Interface, 640) else {
        return Ok(());
    };
    let metrics = super::layout::measure_text(font, text, style, Some(area.width.max(1.0)));
    let line_h = font.scaled_line_height();
    let draw_height = metrics.height.min(area.height).max(line_h);
    let y = area.y + ((area.height - draw_height) * 0.5).max(0.0);
    let rect = Rect::new(area.x, y, area.width, draw_height);
    super::render::draw_role_text(
        renderer,
        assets,
        FontRole::Interface,
        640,
        text,
        rect,
        style,
    )
    .map(|_| ())
}

fn draw_spell_examine_sheet(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
) -> Result<(), TextError> {
    let Some(texture) = assets.spell_examine_sheet(renderer) else {
        return Ok(());
    };
    // Approximate sprite region: top-left 64 x 64 cell of the 256 x 256 sheet.
    let quad =
        Quad::textured(texture, SPELL_EXAMINE_RECT).with_uv(UvRect::new(0.0, 0.0, 0.25, 0.25));
    renderer.draw_ui_quad(&quad).map_err(renderer_error)
}

fn draw_spell_rows(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &SpellScreenView,
    vanilla: bool,
) -> Result<(), TextError> {
    if view.rows.is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            "(no spells)",
            Rect::new(
                SPELL_LIST_RECT.x + 4.0,
                SPELL_LIST_RECT.y,
                (SPELL_LIST_RECT.width - 8.0).max(0.0),
                22.0,
            ),
            &TextStyle::left().with_color(SCREEN_TEXT_MUTED),
        )?;
        return Ok(());
    }
    let scale = assets.text_scale();
    let visible_rows = spell_visible_rows(scale);
    for (index, row) in view.rows.iter().take(visible_rows).enumerate() {
        let rect = spell_row_rect_for(scale, index);
        if row.selected || row.hovered {
            if vanilla {
                renderer
                    .draw_ui_rect(
                        rect,
                        if row.selected {
                            SPELL_SELECTED_FILL
                        } else {
                            SPELL_HOVER_FILL
                        },
                    )
                    .map_err(renderer_error)?;
            } else {
                draw_box(
                    renderer,
                    rect,
                    if row.selected {
                        ROW_SELECTED_FILL
                    } else {
                        ROW_HOVER_FILL
                    },
                    Some(if row.selected {
                        UI_TEXT_SELECTED
                    } else {
                        UI_PLACEHOLDER_BORDER
                    }),
                )?;
            }
        }
        let resolved_name = resolve_spell_text(assets, &row.name);
        let dimmed = !row.enabled || !row.learned;
        let color = if dimmed {
            SCREEN_TEXT_MUTED
        } else if row.selected {
            UI_TEXT_SELECTED
        } else {
            UI_TEXT_NORMAL
        };
        let cost_text = if row.learned {
            format!("{} mana", row.cost)
        } else {
            format!("{} mana (not learned)", row.cost)
        };
        let cost_color = if dimmed || !row.enabled {
            SCREEN_TEXT_MUTED
        } else {
            UI_TEXT_NORMAL
        };
        let name_style = TextStyle::left().with_color(color);
        if scale == 1.0 {
            let name_rect = Rect::new(
                rect.x + 4.0,
                rect.y + 3.0,
                (rect.width - 8.0).max(0.0),
                18.0,
            );
            draw_text_vcenter(
                renderer,
                assets,
                FontRole::Interface,
                &resolved_name,
                name_rect,
                &name_style,
            )?;
            draw_text_vcenter(
                renderer,
                assets,
                FontRole::Interface,
                &cost_text,
                Rect::new(
                    rect.x + 4.0,
                    rect.y + 21.0,
                    (rect.width - 8.0).max(0.0),
                    16.0,
                ),
                &TextStyle::left().with_color(cost_color),
            )?;
        } else {
            let (name_area, cost_rect) = spell_row_text_rects_for(scale, index);
            draw_spell_text_area(renderer, assets, &resolved_name, name_area, &name_style)?;
            draw_spell_text_area(
                renderer,
                assets,
                &cost_text,
                cost_rect,
                &TextStyle::left().with_color(cost_color),
            )?;
        }
    }
    Ok(())
}

fn draw_spell_detail(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &SpellScreenView,
) -> Result<(), TextError> {
    let scale = assets.text_scale();
    let main_lh = assets
        .fonts
        .role(FontRole::MainMenu, 640)
        .map(|font| font.scaled_line_height())
        .unwrap_or(19.0 * scale);
    let interface_lh = assets
        .fonts
        .role(FontRole::Interface, 640)
        .map(|font| font.scaled_line_height())
        .unwrap_or(10.0 * scale);
    let (
        name_rect,
        element_rect,
        target_rect,
        description_label_rect,
        description_rect,
        cost_rect,
        status_rect,
    ) = if scale == 1.0 {
        (
            SPELL_DETAIL_NAME_RECT,
            SPELL_ELEMENT_RECT,
            SPELL_TARGET_RECT,
            SPELL_DESCRIPTION_LABEL_RECT,
            SPELL_DESCRIPTION_RECT,
            SPELL_COST_RECT,
            SPELL_STATUS_RECT,
        )
    } else {
        let name_y = 72.0;
        let element_y = name_y + main_lh + 2.0;
        let target_y = element_y + interface_lh + 2.0;
        let label_y = target_y + interface_lh + 2.0;
        let desc_y = label_y + interface_lh + 2.0;
        let desc_bottom = SPELL_COST_RECT.y - 4.0;
        (
            Rect::new(276.0, name_y, 166.0, main_lh),
            Rect::new(276.0, element_y, 166.0, interface_lh),
            Rect::new(276.0, target_y, 166.0, interface_lh),
            Rect::new(276.0, label_y, 240.0, interface_lh),
            Rect::new(276.0, desc_y, 240.0, (desc_bottom - desc_y).max(0.0)),
            Rect::new(276.0, SPELL_COST_RECT.y, 240.0, interface_lh),
            Rect::new(
                SPELL_STATUS_RECT.x,
                SPELL_STATUS_RECT.y,
                SPELL_STATUS_RECT.width,
                (SPELL_CONTENT_RECT.bottom() - SPELL_STATUS_RECT.y).max(32.0),
            ),
        )
    };
    if view.selected_name.trim().is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            "(no spell selected)",
            name_rect,
            &TextStyle::left().with_color(SCREEN_TEXT_MUTED),
        )?;
    } else {
        let resolved_name = resolve_spell_text(assets, &view.selected_name);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::MainMenu,
            &resolved_name,
            name_rect,
            &TextStyle::left().with_color(UI_TEXT_SELECTED),
        )?;
    }

    let element_label = resolve_spell_text(assets, "e_pan191");
    let element_value = if view.element.trim().is_empty() {
        "-".to_owned()
    } else {
        resolve_spell_text(assets, &view.element).into_owned()
    };
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &format!("{element_label}: {element_value}"),
        element_rect,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;

    let target_label = resolve_spell_text(assets, "e_pan192");
    let target_value = if view.target.trim().is_empty() {
        "-".to_owned()
    } else {
        assets.localizer.resolve(&view.target).into_owned()
    };
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &format!("{target_label}: {target_value}"),
        target_rect,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;

    let description_label = resolve_spell_text(assets, "e_pan193");
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &description_label,
        description_label_rect,
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    let resolved_description = assets.localizer.resolve(&view.description);
    let description: &str = if resolved_description.trim().is_empty() {
        "(no description)"
    } else {
        resolved_description.as_ref()
    };
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        description,
        description_rect,
        &TextStyle::left()
            .with_color(if resolved_description.trim().is_empty() {
                SCREEN_TEXT_MUTED
            } else {
                UI_TEXT_NORMAL
            })
            .with_extra_leading(2),
    )?;

    if !view.cost_line.trim().is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &view.cost_line,
            cost_rect,
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }

    if let Some(status) =
        resolved_spell_status_line(assets, view).filter(|status| !status.trim().is_empty())
    {
        let color = if status.starts_with("Spell failed") {
            SCREEN_TEXT_ERROR
        } else {
            UI_TEXT_SELECTED
        };
        draw_text(
            renderer,
            assets,
            FontRole::Interface,
            &status,
            status_rect,
            &TextStyle::left().with_color(color),
        )?;
    }
    Ok(())
}

fn draw_spell_content(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &SpellScreenView,
    vanilla: bool,
) -> Result<(), TextError> {
    let scale = assets.text_scale();
    let main_lh = assets
        .fonts
        .role(FontRole::MainMenu, 640)
        .map(|font| font.scaled_line_height())
        .unwrap_or(19.0 * scale);
    let interface_lh = assets
        .fonts
        .role(FontRole::Interface, 640)
        .map(|font| font.scaled_line_height())
        .unwrap_or(10.0 * scale);
    let (title_rect, subtitle_rect) = if scale == 1.0 {
        (SPELL_TITLE_RECT, SPELL_SUBTITLE_RECT)
    } else {
        (
            Rect::new(112.0, 4.0, 400.0, main_lh),
            Rect::new(112.0, 4.0 + main_lh, 400.0, interface_lh),
        )
    };
    let title = resolve_spell_title(assets, view);
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &title,
        title_rect,
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    let subtitle = if !view.subtitle.trim().is_empty() {
        view.subtitle.as_str()
    } else if !view.school.trim().is_empty() {
        view.school.as_str()
    } else {
        ""
    };
    if !subtitle.is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            subtitle,
            subtitle_rect,
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    let back = resolve_spell_text(assets, "e_pan167");
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &back,
        SPELL_BACK_RECT,
        &TextStyle::centered().with_color(UI_TEXT_SELECTED),
    )?;

    if !vanilla {
        draw_box(
            renderer,
            SPELL_DETAIL_RECT,
            Color::rgba(8, 8, 12, 170),
            Some(SPELL_FALLBACK_BORDER),
        )?;
    }
    draw_spell_rows(renderer, assets, view, vanilla)?;
    draw_spell_examine_sheet(renderer, assets)?;
    draw_spell_detail(renderer, assets, view)?;

    let fallback_footer = "Up/Down: select  Enter: cast  Esc/Back: close";
    let footer = if view.footer.trim().is_empty() {
        fallback_footer
    } else {
        view.footer.as_str()
    };
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        footer,
        SPELL_FOOTER_RECT,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )
}

/// Draw the spell screen using the original `spel` tile background and
/// `SPELLEX.BIN` examine sheet when present, or the clean fallback panel.
pub fn draw_spell_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &SpellScreenView,
) -> Result<(), TextError> {
    if let Some(texture) = assets.tile_background(renderer, TileBackground::Spell)? {
        let quad = Quad::textured(texture, Rect::new(0.0, 0.0, 640.0, 480.0)).with_uv(UvRect::FULL);
        renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        draw_spell_content(renderer, assets, view, true)
    } else {
        renderer
            .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), SPELL_FALLBACK_BG)
            .map_err(renderer_error)?;
        draw_box(
            renderer,
            Rect::new(16.0, 16.0, 608.0, 448.0),
            SPELL_FALLBACK_PANEL,
            Some(SPELL_FALLBACK_BORDER),
        )?;
        draw_spell_content(renderer, assets, view, false)
    }
}
