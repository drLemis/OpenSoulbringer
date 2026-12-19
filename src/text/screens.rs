//! Rendering helpers for the Phase 6 P6.1 game UI screens.
//!
//! All coordinates are in the fixed 640 x 480 UI canvas. The full-screen
//! screens (load/save slots, options, credits) draw an opaque styled
//! background panel; inventory, journal, pause, and message popups draw a dim
//! overlay and panels over the current frame. None of the helpers read or
//! mutate session state: callers pass plain view structs built by
//! `crate::app::screens`.
//!
//! Most modal/overlay screens use documented fallback styling: dark translucent
//! panels with the existing placeholder gold border, selected-row highlight, and
//! loaded fonts (`magc` titles/lists, `5px*`/`16x*` interface, `hbut` tooltips,
//! `phil` journal, `cred` credits). The trade/shop screen uses the original `trd`
//! six-tile background, local fonts/localizer, and keeper portrait layout.
//! Exact original panel art for other modal screens, pixel parity, and original
//! highlight styling remain open.

use std::borrow::Cow;

use crate::renderer::{Color, Quad, Rect, Renderer, UvRect};

use super::TextError;
use super::fnt::FontRole;
use super::layout::{
    ScrolledTextLayout, TextStyle, draw_layout, layout_text_scrolled, measure_line,
};
use super::render::{
    TextUiAssets, TileBackground, UI_PLACEHOLDER_BORDER, UI_TEXT_NORMAL, UI_TEXT_SELECTED,
    draw_role_text,
};

/// Full UI canvas rectangle.
pub const SCREEN_RECT: Rect = Rect::new(0.0, 0.0, 640.0, 480.0);
/// Opaque full-screen background color.
pub const SCREEN_BG: Color = Color::rgb(10, 10, 16);
/// Opaque outer panel fill.
pub const SCREEN_PANEL_FILL: Color = Color::rgba(16, 14, 20, 255);
/// Translucent dark overlay used behind modal screens.
pub const SCREEN_DIM: Color = Color::rgba(0, 0, 0, 150);
/// Normal disabled/empty text color.
pub const SCREEN_TEXT_MUTED: Color = Color::rgb(150, 146, 138);
/// Valid/confirmation status color.
pub const SCREEN_TEXT_VALID: Color = Color::rgb(170, 224, 150);
/// Error/corrupt status color.
pub const SCREEN_TEXT_ERROR: Color = Color::rgb(255, 176, 160);
/// Selected row fill.
pub const ROW_SELECTED_FILL: Color = Color::rgba(70, 56, 24, 255);
/// Hovered row fill.
pub const ROW_HOVER_FILL: Color = Color::rgba(44, 38, 28, 255);
/// Normal row fill.
pub const ROW_NORMAL_FILL: Color = Color::rgba(24, 22, 30, 255);

/// Top-right Back button on full-screen panels.
pub const BACK_BUTTON_RECT: Rect = Rect::new(528.0, 26.0, 80.0, 24.0);
/// Top-right Close button on in-game overlay panels.
pub const OVERLAY_CLOSE_RECT: Rect = Rect::new(538.0, 30.0, 68.0, 22.0);

/// Maximum number of slot rows shown on the load/save screen.
pub const SLOT_ROW_MAX: usize = 6;
/// Load/save list footer text rectangle.
pub const SLOT_LIST_FOOTER_RECT: Rect = Rect::new(40.0, 430.0, 560.0, 30.0);
/// Overwrite confirmation panel.
pub const OVERWRITE_PANEL_RECT: Rect = Rect::new(180.0, 170.0, 280.0, 140.0);
/// Overwrite confirmation "Yes" button.
pub const OVERWRITE_YES_RECT: Rect = Rect::new(215.0, 260.0, 95.0, 34.0);
/// Overwrite/load/save confirmation "No" button.
pub const OVERWRITE_NO_RECT: Rect = Rect::new(330.0, 260.0, 95.0, 34.0);
/// Editable save-name entry panel on the save screen.
pub const NAME_ENTRY_PANEL_RECT: Rect = Rect::new(160.0, 150.0, 320.0, 180.0);

/// Visible option lines on the options screen.
pub const OPTIONS_VISIBLE_LINES: usize = 19;
/// Options footer text rectangle.
pub const OPTIONS_FOOTER_RECT: Rect = Rect::new(40.0, 424.0, 560.0, 30.0);

/// Inventory overlay panel.
pub const INVENTORY_PANEL_RECT: Rect = Rect::new(24.0, 24.0, 592.0, 432.0);
/// Visible inventory rows.
pub const INVENTORY_VISIBLE_ROWS: usize = 14;
/// Inventory detail/tooltip panel.
pub const INVENTORY_DETAIL_RECT: Rect = Rect::new(342.0, 76.0, 262.0, 268.0);
/// Inventory equipped-items panel.
pub const INVENTORY_EQUIPPED_RECT: Rect = Rect::new(36.0, 348.0, 568.0, 48.0);
/// Inventory action status line (use/equip/unequip/drop/examine feedback).
pub const INVENTORY_STATUS_RECT: Rect = Rect::new(36.0, 424.0, 568.0, 16.0);
/// Inventory footer hint rectangle.
pub const INVENTORY_FOOTER_RECT: Rect = Rect::new(36.0, 440.0, 568.0, 16.0);
/// Number of clickable inventory action buttons.
pub const INVENTORY_ACTION_BUTTON_COUNT: usize = 6;
/// Labels for the clickable inventory action buttons in display order.
pub const INVENTORY_ACTION_LABELS: [&str; INVENTORY_ACTION_BUTTON_COUNT] =
    ["Use", "Equip", "Unequip", "Drop", "Examine", "Filter"];

/// Keeper portrait interior on the original 640 x 480 trade background.
pub const SHOP_PORTRAIT_RECT: Rect = Rect::new(98.0, 96.0, 104.0, 104.0);
/// Shop stock grid column count.
pub const SHOP_GRID_COLUMNS: usize = 5;
/// Shop stock grid row count.
pub const SHOP_GRID_ROWS: usize = 5;
/// Visible shop stock rows (the full 5 x 5 grid).
pub const SHOP_VISIBLE_ROWS: usize = 25;
/// Number of action bars below the keeper portrait.
pub const SHOP_ACTION_BUTTON_COUNT: usize = 4;
/// Shop bottom status/title/gold bar.
pub const SHOP_STATUS_RECT: Rect = Rect::new(374.0, 381.0, 242.0, 17.0);
/// Selected shop cell/action-bar highlight fill.
pub const SHOP_SELECTED_FILL: Color = Color::rgba(86, 70, 28, 190);
/// Hovered shop cell/action-bar highlight fill.
pub const SHOP_HOVER_FILL: Color = Color::rgba(52, 44, 30, 160);

/// Character panel overlay rectangle.
pub const CHARACTER_PANEL_RECT: Rect = Rect::new(24.0, 24.0, 592.0, 432.0);
/// Number of character stat rows.
pub const CHARACTER_STAT_ROW_COUNT: usize = 5;
/// Character detail/effect panel.
pub const CHARACTER_DETAIL_RECT: Rect = Rect::new(404.0, 96.0, 200.0, 250.0);
/// Character vitals panel.
pub const CHARACTER_VITALS_RECT: Rect = Rect::new(36.0, 350.0, 568.0, 68.0);
/// Character status/feedback line.
pub const CHARACTER_STATUS_RECT: Rect = Rect::new(36.0, 424.0, 568.0, 16.0);
/// Character footer hint.
pub const CHARACTER_FOOTER_RECT: Rect = Rect::new(36.0, 440.0, 568.0, 16.0);

/// Game-over overlay panel.
pub const GAME_OVER_PANEL_RECT: Rect = Rect::new(170.0, 104.0, 300.0, 272.0);
/// Game-over footer hint.
pub const GAME_OVER_FOOTER_RECT: Rect = Rect::new(180.0, 334.0, 280.0, 28.0);
/// Number of game-over prompt choices.
pub const GAME_OVER_ITEM_COUNT: usize = 3;

/// Journal overlay panel (fallback dark-panel layout).
pub const JOURNAL_PANEL_RECT: Rect = Rect::new(24.0, 24.0, 592.0, 432.0);
/// Visible journal entry rows.
pub const JOURNAL_VISIBLE_ENTRIES: usize = 14;
/// Journal entry body panel (fallback layout).
pub const JOURNAL_BODY_RECT: Rect = Rect::new(226.0, 76.0, 378.0, 344.0);
/// Journal footer hint rectangle (fallback layout).
pub const JOURNAL_FOOTER_RECT: Rect = Rect::new(36.0, 430.0, 568.0, 22.0);

/// Journal layout geometry selected for rendering and pointer hit-testing.
///
/// The original `qst*.b16` tile background supplies a clean parchment field
/// roughly x=105..534, y=57..377 between the header band (y=0..47) and the
/// footer band (y=387..420). Widget rectangles below are documented
/// approximations placed inside that field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JournalLayout {
    /// Dark-panel fallback used when the original tile background is absent.
    #[default]
    Fallback,
    /// Original full-screen `qst` tile background layout.
    Vanilla,
}

/// Measured clean parchment field of the original journal background.
pub const JOURNAL_VANILLA_CONTENT_RECT: Rect = Rect::new(105.0, 57.0, 429.0, 320.0);
/// Header title band inside the journal header strip.
pub const JOURNAL_VANILLA_TITLE_RECT: Rect = Rect::new(112.0, 8.0, 344.0, 26.0);
/// Header subtitle (area and active/completed counts).
pub const JOURNAL_VANILLA_SUBTITLE_RECT: Rect = Rect::new(112.0, 30.0, 420.0, 16.0);
/// Header Back label region; clicking it closes the journal.
pub const JOURNAL_VANILLA_BACK_RECT: Rect = Rect::new(536.0, 12.0, 64.0, 24.0);
/// Left quest list column inside the clean field.
pub const JOURNAL_VANILLA_LIST_RECT: Rect = Rect::new(114.0, 82.0, 150.0, 268.0);
/// Right detail pane inside the clean field.
pub const JOURNAL_VANILLA_DETAIL_RECT: Rect = Rect::new(276.0, 82.0, 246.0, 268.0);
/// Detail title line inside the right pane.
pub const JOURNAL_VANILLA_DETAIL_TITLE_RECT: Rect = Rect::new(284.0, 88.0, 230.0, 24.0);
/// Wrapped scrollable detail body inside the right pane.
pub const JOURNAL_VANILLA_BODY_RECT: Rect = Rect::new(284.0, 116.0, 222.0, 226.0);
/// Footer controls hint inside the footer band.
pub const JOURNAL_VANILLA_FOOTER_RECT: Rect = Rect::new(112.0, 388.0, 416.0, 16.0);
/// Subtle selected-row fill over the original journal background.
pub const JOURNAL_SELECTED_FILL: Color = Color::rgba(96, 78, 34, 200);
/// Subtle hovered-row fill over the original journal background.
pub const JOURNAL_HOVER_FILL: Color = Color::rgba(60, 52, 36, 150);
/// Scrollbar track tint over the journal background.
pub const JOURNAL_SCROLL_TRACK: Color = Color::rgba(255, 238, 176, 48);
/// Scrollbar thumb tint over the journal background.
pub const JOURNAL_SCROLL_THUMB: Color = Color::rgba(255, 238, 176, 160);

/// Pause menu panel.
pub const PAUSE_PANEL_RECT: Rect = Rect::new(180.0, 96.0, 280.0, 300.0);
/// Pause footer hint rectangle.
pub const PAUSE_FOOTER_RECT: Rect = Rect::new(190.0, 362.0, 260.0, 28.0);
/// Pause quit confirmation panel.
pub const PAUSE_CONFIRM_PANEL_RECT: Rect = Rect::new(190.0, 150.0, 260.0, 170.0);
/// Pause quit confirmation "Yes" button.
pub const PAUSE_QUIT_YES_RECT: Rect = Rect::new(212.0, 262.0, 100.0, 34.0);
/// Pause quit confirmation "No" button.
pub const PAUSE_QUIT_NO_RECT: Rect = Rect::new(328.0, 262.0, 100.0, 34.0);

/// Message/error popup panel.
pub const MESSAGE_PANEL_RECT: Rect = Rect::new(140.0, 140.0, 360.0, 190.0);
/// Message popup "Ok" button.
pub const MESSAGE_OK_RECT: Rect = Rect::new(270.0, 288.0, 100.0, 32.0);

/// Credits/about lines rectangle.
pub const CREDITS_LINES_RECT: Rect = Rect::new(48.0, 72.0, 544.0, 340.0);
/// Credits/about footer rectangle.
pub const CREDITS_FOOTER_RECT: Rect = Rect::new(40.0, 428.0, 560.0, 26.0);

/// Row rectangle for a load/save slot list row.
pub fn slot_row_rect(index: usize) -> Rect {
    Rect::new(40.0, 78.0 + index as f32 * 58.0, 560.0, 54.0)
}

/// Row rectangle for a visible options line.
pub fn options_line_rect(index: usize) -> Rect {
    Rect::new(40.0, 58.0 + index as f32 * 18.0, 560.0, 18.0)
}

/// Row rectangle for a visible inventory entry.
pub fn inventory_row_rect(index: usize) -> Rect {
    Rect::new(36.0, 78.0 + index as f32 * 19.0, 296.0, 18.0)
}

/// Rectangle for one clickable inventory action button.
pub fn inventory_action_button_rect(index: usize) -> Rect {
    Rect::new(46.0 + index as f32 * 92.0, 400.0, 88.0, 22.0)
}

/// Rectangle for one cell of the shop 5 x 5 stock grid (row-major index).
pub fn shop_grid_cell_rect(index: usize) -> Rect {
    let col = index % SHOP_GRID_COLUMNS;
    let row = index / SHOP_GRID_COLUMNS;
    Rect::new(
        370.0 + col as f32 * 50.0,
        64.0 + row as f32 * 51.0,
        46.0,
        47.0,
    )
}

/// Rectangle for one action bar below the shop keeper portrait.
pub fn shop_action_button_rect(index: usize) -> Rect {
    Rect::new(94.0, 313.0 + index as f32 * 20.7, 112.0, 18.0)
}

/// Row rectangle for a visible journal entry.
pub fn journal_entry_rect(index: usize) -> Rect {
    Rect::new(36.0, 76.0 + index as f32 * 23.0, 180.0, 22.0)
}

/// Row rectangle for a visible journal entry in the original `qst` tile
/// layout (left quest list column inside the clean parchment field).
pub fn journal_vanilla_entry_rect(index: usize) -> Rect {
    Rect::new(
        JOURNAL_VANILLA_LIST_RECT.x,
        JOURNAL_VANILLA_LIST_RECT.y + index as f32 * 19.0,
        JOURNAL_VANILLA_LIST_RECT.width,
        18.0,
    )
}

/// Row rectangle for a pause menu item.
pub fn pause_menu_item_rect(index: usize) -> Rect {
    Rect::new(210.0, 140.0 + index as f32 * 36.0, 220.0, 30.0)
}

/// Row rectangle for one character stat entry.
pub fn character_stat_row_rect(index: usize) -> Rect {
    Rect::new(36.0, 112.0 + index as f32 * 42.0, 356.0, 36.0)
}

/// Clickable minus/refund button rectangle for a character stat row.
pub fn character_stat_minus_rect(index: usize) -> Rect {
    let row = character_stat_row_rect(index);
    Rect::new(row.x + 220.0, row.y + 6.0, 28.0, 24.0)
}

/// Clickable plus/spend button rectangle for a character stat row.
pub fn character_stat_plus_rect(index: usize) -> Rect {
    let row = character_stat_row_rect(index);
    Rect::new(row.x + 312.0, row.y + 6.0, 28.0, 24.0)
}

/// Clickable game-over prompt choice rectangle.
pub fn game_over_item_rect(index: usize) -> Rect {
    Rect::new(220.0, 222.0 + index as f32 * 36.0, 200.0, 30.0)
}

/// Status kind rendered next to a save slot row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotStatusKind {
    Valid,
    Empty,
    Missing,
    Corrupt,
}

/// One row of the load/save slot screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotListRowView {
    pub slot_label: String,
    pub name: String,
    pub details: String,
    pub status: String,
    pub status_kind: SlotStatusKind,
    pub selected: bool,
    pub hovered: bool,
}

/// Overwrite/load/save confirmation prompt drawn over the slot screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverwriteConfirmView {
    pub prompt: String,
    pub yes_selected: bool,
}

/// Editable save-name entry prompt drawn over the save screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotNameEntryView {
    pub slot_label: String,
    pub name: String,
    pub max_len: usize,
}

/// View for the load/save slot list screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotListScreenView {
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<SlotListRowView>,
    pub footer: String,
    pub footer_warning: bool,
    pub overwrite: Option<OverwriteConfirmView>,
    pub name_entry: Option<SlotNameEntryView>,
}

/// One options screen line (heading or label/value pair).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsLineView {
    pub heading: bool,
    pub label: String,
    pub value: String,
    pub selected: bool,
    pub hovered: bool,
}

/// View for the editable options screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsScreenView {
    pub title: String,
    pub subtitle: String,
    pub lines: Vec<OptionsLineView>,
    pub footer: String,
}

/// One visible inventory row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryRowView {
    /// Fallback complete label (for tests/diagnostics).
    pub label: String,
    /// Prefix such as `#01`.
    pub prefix: String,
    /// Display name key or object id, localized at draw time.
    pub display_name: String,
    /// Count/value suffix such as `x2 (3)`.
    pub suffix: String,
    pub selected: bool,
    pub hovered: bool,
}

/// One clickable action button on the inventory overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryActionButtonView {
    pub label: String,
    pub hovered: bool,
}

/// View for the inventory overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryScreenView {
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<InventoryRowView>,
    pub detail_lines: Vec<String>,
    /// Item description key or literal text, localized and wrapped at draw time.
    pub description: String,
    pub equipped_lines: Vec<String>,
    pub action_buttons: Vec<InventoryActionButtonView>,
    pub footer: String,
    /// Display-ready status of the last inventory action.
    pub status_line: Option<String>,
}

/// One row of the shop stock/sell grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopRowView {
    /// Display name localization key or literal, resolved at draw time.
    pub display_name: String,
    /// Count, stock, or price suffix drawn on the second line.
    pub suffix: String,
    pub selected: bool,
    pub hovered: bool,
    pub disabled: bool,
}

/// One action bar below the shop keeper portrait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopActionButtonView {
    /// Localization key or literal label, resolved at draw time.
    pub label: String,
    pub selected: bool,
    pub hovered: bool,
}

/// View for the original-layout shop/trade screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopScreenView {
    pub title: String,
    pub page_title: String,
    pub gold: u32,
    pub portrait: Option<String>,
    pub rows: Vec<ShopRowView>,
    pub action_buttons: Vec<ShopActionButtonView>,
    pub status_line: Option<String>,
}

/// One manual character statistic row in the character panel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterStatRowView {
    pub label: String,
    pub value: u16,
    pub pending_spent: u16,
    pub selected: bool,
    pub hovered: bool,
    pub can_increment: bool,
    pub can_decrement: bool,
    pub effect: String,
}

/// View for the character panel overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterScreenView {
    pub title: String,
    pub subtitle: String,
    pub stat_rows: Vec<CharacterStatRowView>,
    pub level_text: String,
    pub experience_text: String,
    pub points_text: String,
    pub hp_text: String,
    pub mana_text: String,
    pub defense: i32,
    pub gold: u32,
    pub seculorum_text: Option<String>,
    pub status_line: Option<String>,
    pub footer: String,
}

/// One game-over prompt choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameOverItemView {
    pub label: String,
    pub selected: bool,
    pub hovered: bool,
}

/// View for the visible game-over prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameOverView {
    pub title: String,
    pub body: String,
    pub items: Vec<GameOverItemView>,
    pub footer: String,
}

/// One visible journal entry title in the left list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntryRowView {
    pub title: String,
    pub completed: bool,
    pub selected: bool,
    pub hovered: bool,
}

/// View for the journal overlay / original `qst` tile screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalScreenView {
    pub title: String,
    pub subtitle: String,
    pub entries: Vec<JournalEntryRowView>,
    pub body_title: String,
    pub body: String,
    /// Selected entry is completed; its title is drawn struck through.
    pub body_completed: bool,
    /// First visible wrapped body line (clamped against the wrapped body).
    pub body_scroll: usize,
    pub footer: String,
}

/// One pause menu item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseMenuItemView {
    pub label: String,
    pub selected: bool,
    pub hovered: bool,
}

/// Quit confirmation prompt shown inside the pause screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseConfirmView {
    pub prompt: String,
    pub yes_selected: bool,
}

/// View for the pause screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseScreenView {
    pub title: String,
    pub items: Vec<PauseMenuItemView>,
    pub footer: String,
    pub confirm_quit: Option<PauseConfirmView>,
}

/// View for the message/error popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagePopupView {
    pub title: String,
    pub body: String,
    pub ok_label: String,
    pub ok_hovered: bool,
}

/// View for the credits/about screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditsScreenView {
    pub title: String,
    pub lines: Vec<String>,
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
                    .draw_ui_rect(inset(rect, 1.0), fill)
                    .map_err(renderer_error)?;
            }
        }
        None => {
            renderer.draw_ui_rect(rect, fill).map_err(renderer_error)?;
        }
    }
    Ok(())
}

fn vcenter_rect(area: Rect, line_height: i32) -> Rect {
    let height = line_height.max(1) as f32;
    let y = area.y + ((area.height - height) * 0.5).max(0.0);
    Rect::new(area.x, y, area.width, height)
}

#[allow(clippy::too_many_arguments)]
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
    let rect = vcenter_rect(area, font.line_height);
    draw_text(renderer, assets, role, text, rect, style)
}

/// Draw the opaque styled background and outer panel for a full-screen UI
/// screen (load/save/options/credits). Exposed so demos and tests can draw
/// message popups over the same background.
pub fn draw_screen_background(renderer: &mut Renderer) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, SCREEN_BG)
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        Rect::new(16.0, 16.0, 608.0, 448.0),
        SCREEN_PANEL_FILL,
        Some(UI_PLACEHOLDER_BORDER),
    )
}

fn draw_header(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    title: &str,
    subtitle: &str,
) -> Result<(), TextError> {
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        title,
        Rect::new(34.0, 24.0, 480.0, 28.0),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        subtitle,
        Rect::new(34.0, 52.0, 480.0, 18.0),
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;
    draw_button(renderer, assets, BACK_BUTTON_RECT, "Back", false, false)?;
    Ok(())
}

fn draw_button(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    rect: Rect,
    label: &str,
    selected: bool,
    hovered: bool,
) -> Result<(), TextError> {
    draw_box(
        renderer,
        rect,
        if selected {
            ROW_SELECTED_FILL
        } else if hovered {
            ROW_HOVER_FILL
        } else {
            ROW_NORMAL_FILL
        },
        Some(if selected || hovered {
            UI_TEXT_SELECTED
        } else {
            UI_PLACEHOLDER_BORDER
        }),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        label,
        rect,
        &TextStyle::centered().with_color(if selected || hovered {
            UI_TEXT_SELECTED
        } else {
            UI_TEXT_NORMAL
        }),
    )
}

fn draw_confirm_popup(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    panel: Rect,
    prompt: &str,
    yes_rect: Rect,
    no_rect: Rect,
    yes_selected: bool,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, Color::rgba(0, 0, 0, 160))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        panel,
        Color::rgba(14, 12, 18, 248),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        prompt,
        Rect::new(panel.x + 12.0, panel.y + 14.0, panel.width - 24.0, 30.0),
        &TextStyle::centered().with_color(UI_TEXT_SELECTED),
    )?;
    draw_button(renderer, assets, yes_rect, "Yes", yes_selected, false)?;
    draw_button(renderer, assets, no_rect, "No", !yes_selected, false)
}

/// Draw the load/save slot list screen.
pub fn draw_slot_list_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &SlotListScreenView,
) -> Result<(), TextError> {
    draw_screen_background(renderer)?;
    draw_header(renderer, assets, &view.title, &view.subtitle)?;
    for (index, row) in view.rows.iter().take(SLOT_ROW_MAX).enumerate() {
        let rect = slot_row_rect(index);
        let active = row.selected || row.hovered;
        draw_box(
            renderer,
            rect,
            if row.selected {
                ROW_SELECTED_FILL
            } else if row.hovered {
                ROW_HOVER_FILL
            } else {
                ROW_NORMAL_FILL
            },
            Some(if active {
                UI_TEXT_SELECTED
            } else {
                UI_PLACEHOLDER_BORDER
            }),
        )?;
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &row.slot_label,
            Rect::new(rect.x + 10.0, rect.y + 6.0, 66.0, 18.0),
            &TextStyle::left().with_color(if row.selected {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
        let name_color = match row.status_kind {
            SlotStatusKind::Valid => UI_TEXT_NORMAL,
            SlotStatusKind::Empty => SCREEN_TEXT_MUTED,
            SlotStatusKind::Missing | SlotStatusKind::Corrupt => SCREEN_TEXT_ERROR,
        };
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::MainMenu,
            &row.name,
            Rect::new(rect.x + 82.0, rect.y + 4.0, rect.width - 200.0, 24.0),
            &TextStyle::left().with_color(name_color),
        )?;
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &row.details,
            Rect::new(rect.x + 82.0, rect.y + 28.0, rect.width - 196.0, 18.0),
            &TextStyle::left().with_color(if row.selected {
                UI_TEXT_NORMAL
            } else {
                SCREEN_TEXT_MUTED
            }),
        )?;
        let status_color = match row.status_kind {
            SlotStatusKind::Valid => SCREEN_TEXT_VALID,
            SlotStatusKind::Empty => SCREEN_TEXT_MUTED,
            SlotStatusKind::Missing | SlotStatusKind::Corrupt => SCREEN_TEXT_ERROR,
        };
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &row.status,
            Rect::new(rect.right() - 108.0, rect.y + 6.0, 98.0, 18.0),
            &TextStyle::right().with_color(status_color),
        )?;
    }
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        SLOT_LIST_FOOTER_RECT,
        &TextStyle::left().with_color(if view.footer_warning {
            SCREEN_TEXT_ERROR
        } else {
            UI_TEXT_NORMAL
        }),
    )?;
    if let Some(entry) = &view.name_entry {
        draw_name_entry_popup(renderer, assets, entry)?;
    }
    if let Some(confirm) = &view.overwrite {
        draw_confirm_popup(
            renderer,
            assets,
            OVERWRITE_PANEL_RECT,
            &confirm.prompt,
            OVERWRITE_YES_RECT,
            OVERWRITE_NO_RECT,
            confirm.yes_selected,
        )?;
    }
    Ok(())
}

/// Draw the editable save-name entry prompt.
fn draw_name_entry_popup(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    entry: &SlotNameEntryView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, Color::rgba(0, 0, 0, 160))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        NAME_ENTRY_PANEL_RECT,
        Color::rgba(14, 12, 18, 248),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        "Save name",
        Rect::new(
            NAME_ENTRY_PANEL_RECT.x + 12.0,
            NAME_ENTRY_PANEL_RECT.y + 12.0,
            NAME_ENTRY_PANEL_RECT.width - 24.0,
            28.0,
        ),
        &TextStyle::centered().with_color(UI_TEXT_SELECTED),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &entry.slot_label,
        Rect::new(
            NAME_ENTRY_PANEL_RECT.x + 16.0,
            NAME_ENTRY_PANEL_RECT.y + 44.0,
            NAME_ENTRY_PANEL_RECT.width - 32.0,
            20.0,
        ),
        &TextStyle::centered().with_color(UI_TEXT_NORMAL),
    )?;
    let field = Rect::new(
        NAME_ENTRY_PANEL_RECT.x + 20.0,
        NAME_ENTRY_PANEL_RECT.y + 70.0,
        NAME_ENTRY_PANEL_RECT.width - 40.0,
        28.0,
    );
    draw_box(
        renderer,
        field,
        Color::rgb(24, 22, 30),
        Some(UI_TEXT_SELECTED),
    )?;
    let shown = if entry.name.is_empty() {
        "_".to_owned()
    } else {
        format!("{}_", entry.name)
    };
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &shown,
        Rect::new(field.x + 6.0, field.y, field.width - 12.0, field.height),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    let hint = format!(
        "Type a name ({} max), Enter: confirm, Backspace: delete, Esc: cancel",
        entry.max_len
    );
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        &hint,
        Rect::new(
            NAME_ENTRY_PANEL_RECT.x + 16.0,
            NAME_ENTRY_PANEL_RECT.y + 108.0,
            NAME_ENTRY_PANEL_RECT.width - 32.0,
            58.0,
        ),
        &TextStyle::centered().with_color(UI_TEXT_NORMAL),
    )
}

/// Draw the editable options screen.
pub fn draw_options_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &OptionsScreenView,
) -> Result<(), TextError> {
    draw_screen_background(renderer)?;
    draw_header(renderer, assets, &view.title, &view.subtitle)?;
    for (index, line) in view.lines.iter().take(OPTIONS_VISIBLE_LINES).enumerate() {
        let rect = options_line_rect(index);
        if line.heading {
            draw_text_vcenter(
                renderer,
                assets,
                FontRole::InterfaceSelected,
                &line.label,
                rect,
                &TextStyle::left().with_color(UI_TEXT_SELECTED),
            )?;
            continue;
        }
        if line.selected || line.hovered {
            draw_box(
                renderer,
                rect,
                if line.selected {
                    ROW_SELECTED_FILL
                } else {
                    ROW_HOVER_FILL
                },
                Some(if line.selected {
                    UI_TEXT_SELECTED
                } else {
                    UI_PLACEHOLDER_BORDER
                }),
            )?;
        }
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &line.label,
            Rect::new(rect.x + 6.0, rect.y, 300.0, rect.height),
            &TextStyle::left().with_color(if line.selected {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &line.value,
            Rect::new(rect.x + 290.0, rect.y, rect.width - 298.0, rect.height),
            &TextStyle::right().with_color(if line.selected {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
    }
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        OPTIONS_FOOTER_RECT,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )
}

/// Draw the view-only inventory overlay over the current frame.
pub fn draw_inventory_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &InventoryScreenView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, Color::rgba(0, 0, 0, 120))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        INVENTORY_PANEL_RECT,
        Color::rgba(14, 12, 18, 244),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &view.title,
        Rect::new(36.0, 30.0, 460.0, 24.0),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.subtitle,
        Rect::new(36.0, 54.0, 470.0, 18.0),
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;
    draw_button(renderer, assets, OVERLAY_CLOSE_RECT, "Close", false, false)?;
    if view.rows.is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            "(empty)",
            inventory_row_rect(0),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    for (index, row) in view.rows.iter().take(INVENTORY_VISIBLE_ROWS).enumerate() {
        let rect = inventory_row_rect(index);
        if row.selected || row.hovered {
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
        let row_text =
            if row.display_name.is_empty() && row.prefix.is_empty() && row.suffix.is_empty() {
                row.label.clone()
            } else {
                let resolved_name = assets.localizer.resolve(&row.display_name);
                format!("{} {} {}", row.prefix, resolved_name, row.suffix)
            };
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &row_text,
            Rect::new(rect.x + 4.0, rect.y, rect.width - 8.0, rect.height),
            &TextStyle::left().with_color(if row.selected {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
    }
    draw_box(
        renderer,
        INVENTORY_DETAIL_RECT,
        Color::rgba(8, 8, 12, 235),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    let shown_detail_lines = view.detail_lines.len().min(12);
    for (index, line) in view.detail_lines.iter().take(12).enumerate() {
        let rect = Rect::new(
            INVENTORY_DETAIL_RECT.x + 6.0,
            INVENTORY_DETAIL_RECT.y + 5.0 + index as f32 * 18.0,
            INVENTORY_DETAIL_RECT.width - 12.0,
            18.0,
        );
        let resolved = assets.localizer.resolve(line);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Tooltip,
            &resolved,
            rect,
            &TextStyle::left().with_color(if index == 0 {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
    }
    if !view.description.trim().is_empty() {
        let description_rect = Rect::new(
            INVENTORY_DETAIL_RECT.x + 6.0,
            INVENTORY_DETAIL_RECT.y + 5.0 + shown_detail_lines as f32 * 18.0 + 2.0,
            INVENTORY_DETAIL_RECT.width - 12.0,
            (INVENTORY_DETAIL_RECT.height - 5.0 - shown_detail_lines as f32 * 18.0 - 10.0).max(0.0),
        );
        if !description_rect.is_empty() {
            let resolved = assets.localizer.resolve(&view.description);
            draw_text(
                renderer,
                assets,
                FontRole::Interface,
                &resolved,
                description_rect,
                &TextStyle::left().with_color(UI_TEXT_NORMAL),
            )?;
        }
    }
    draw_box(
        renderer,
        INVENTORY_EQUIPPED_RECT,
        Color::rgba(8, 8, 12, 235),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::InterfaceSelected,
        "Equipped",
        Rect::new(
            INVENTORY_EQUIPPED_RECT.x + 6.0,
            INVENTORY_EQUIPPED_RECT.y,
            INVENTORY_EQUIPPED_RECT.width - 12.0,
            14.0,
        ),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    for (index, line) in view.equipped_lines.iter().take(3).enumerate() {
        let rect = Rect::new(
            INVENTORY_EQUIPPED_RECT.x + 6.0,
            INVENTORY_EQUIPPED_RECT.y + 14.0 + index as f32 * 11.0,
            INVENTORY_EQUIPPED_RECT.width - 12.0,
            11.0,
        );
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            line,
            rect,
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    for (index, button) in view.action_buttons.iter().enumerate() {
        draw_button(
            renderer,
            assets,
            inventory_action_button_rect(index),
            &button.label,
            false,
            button.hovered,
        )?;
    }
    if let Some(status) = &view.status_line {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            status,
            INVENTORY_STATUS_RECT,
            &TextStyle::left().with_color(UI_TEXT_SELECTED),
        )?;
    }
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        INVENTORY_FOOTER_RECT,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )
}

fn draw_shop_fallback_background(renderer: &mut Renderer) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, SCREEN_BG)
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        SHOP_PORTRAIT_RECT,
        Color::rgb(26, 24, 34),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    for index in 0..SHOP_VISIBLE_ROWS {
        draw_box(
            renderer,
            shop_grid_cell_rect(index),
            ROW_NORMAL_FILL,
            Some(UI_PLACEHOLDER_BORDER),
        )?;
    }
    for index in 0..SHOP_ACTION_BUTTON_COUNT {
        draw_box(
            renderer,
            shop_action_button_rect(index),
            ROW_NORMAL_FILL,
            Some(UI_PLACEHOLDER_BORDER),
        )?;
    }
    draw_box(
        renderer,
        SHOP_STATUS_RECT,
        Color::rgb(12, 10, 16),
        Some(UI_PLACEHOLDER_BORDER),
    )
}

/// Resolve a shop/trade text key through the localizer, falling back to the
/// English literal for known original shop keys when the localizer has no entry.
fn resolve_shop_text<'a>(assets: &'a TextUiAssets, key_or_literal: &'a str) -> Cow<'a, str> {
    if let Some(value) = assets.localizer.lookup(key_or_literal) {
        return Cow::Borrowed(value);
    }
    let fallback = match key_or_literal.to_ascii_lowercase().as_str() {
        "e_pan161" => Some("Buy Item"),
        "e_pan162" => Some("Sell Item"),
        "e_pan163" => Some("Identify Item"),
        "e_pan164" => Some("Exit"),
        "e_pan165" => Some("Repair"),
        "e_pan169" => Some("Give"),
        "e_pan170" => Some("Take"),
        "e_pan168" => Some("Recharge"),
        "e_trad00" => Some("Too heavy"),
        "e_trad01" => Some("You have insufficient funds"),
        "e_trad02" => Some("I do not buy that item"),
        "e_trad03" => Some("I do not buy that item"),
        "e_trad04" => Some("Container is not empty"),
        "e_trad05" => Some("You do not have enough space"),
        "e_trad06" => Some("The shop is full"),
        "e_trad07" => Some("The shop is full"),
        _ => None,
    };
    fallback
        .map(Cow::Borrowed)
        .unwrap_or(Cow::Borrowed(key_or_literal))
}

/// Draw the shop/trade screen using the original full-screen `trd` tile
/// background and local fonts/portrait, with a clean dark/gold fallback when
/// the synthetic fixture has no trade tiles.
pub fn draw_shop_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &ShopScreenView,
) -> Result<(), TextError> {
    let has_background = if let Some(texture) = assets.trade_background {
        let quad = Quad::textured(texture, SCREEN_RECT).with_uv(UvRect::FULL);
        renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        true
    } else {
        draw_shop_fallback_background(renderer)?;
        false
    };

    match assets.portrait_texture(renderer, view.portrait.as_deref()) {
        Some(texture) => {
            let quad = Quad::textured(texture, SHOP_PORTRAIT_RECT).with_uv(UvRect::FULL);
            renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        }
        None if has_background => {
            renderer
                .draw_ui_rect(SHOP_PORTRAIT_RECT, Color::rgb(14, 12, 18))
                .map_err(renderer_error)?;
        }
        None => {}
    }

    for (index, row) in view.rows.iter().take(SHOP_VISIBLE_ROWS).enumerate() {
        let rect = shop_grid_cell_rect(index);
        let active = row.selected || row.hovered;
        if active {
            draw_box(
                renderer,
                rect,
                if row.selected {
                    SHOP_SELECTED_FILL
                } else {
                    SHOP_HOVER_FILL
                },
                Some(if row.selected {
                    UI_TEXT_SELECTED
                } else {
                    UI_PLACEHOLDER_BORDER
                }),
            )?;
        }
        let resolved_name = assets.localizer.resolve(&row.display_name);
        let text = if row.suffix.trim().is_empty() {
            resolved_name.into_owned()
        } else {
            format!("{}\n{}", resolved_name, row.suffix)
        };
        let color = if row.disabled {
            SCREEN_TEXT_MUTED
        } else if active {
            UI_TEXT_SELECTED
        } else {
            UI_TEXT_NORMAL
        };
        let text_rect = Rect::new(
            rect.x + 2.0,
            rect.y + 2.0,
            (rect.width - 4.0).max(0.0),
            (rect.height - 4.0).max(0.0),
        );
        draw_text(
            renderer,
            assets,
            FontRole::Interface,
            &text,
            text_rect,
            &TextStyle::left().with_color(color),
        )?;
    }

    for (index, button) in view
        .action_buttons
        .iter()
        .take(SHOP_ACTION_BUTTON_COUNT)
        .enumerate()
    {
        let rect = shop_action_button_rect(index);
        let active = button.selected || button.hovered;
        if active {
            draw_box(
                renderer,
                rect,
                if button.selected {
                    SHOP_SELECTED_FILL
                } else {
                    SHOP_HOVER_FILL
                },
                Some(if button.selected {
                    UI_TEXT_SELECTED
                } else {
                    UI_PLACEHOLDER_BORDER
                }),
            )?;
        }
        let label = resolve_shop_text(assets, &button.label);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::MainMenu,
            &label,
            rect,
            &TextStyle::centered().with_color(if active {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
    }

    let gold_width = 58.0;
    let gold_rect = Rect::new(
        SHOP_STATUS_RECT.right() - gold_width - 3.0,
        SHOP_STATUS_RECT.y,
        gold_width,
        SHOP_STATUS_RECT.height,
    );
    let info_rect = Rect::new(
        SHOP_STATUS_RECT.x + 3.0,
        SHOP_STATUS_RECT.y,
        (gold_rect.x - SHOP_STATUS_RECT.x - 6.0).max(0.0),
        SHOP_STATUS_RECT.height,
    );
    let gold_text = format!("$ {}", view.gold);
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &gold_text,
        gold_rect,
        &TextStyle::right().with_color(UI_TEXT_SELECTED),
    )?;
    if let Some(status) = &view.status_line {
        let resolved = resolve_shop_text(assets, status);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &resolved,
            info_rect,
            &TextStyle::left().with_color(UI_TEXT_SELECTED),
        )?;
    } else {
        let title = assets.localizer.resolve(&view.title);
        let page_title = assets.localizer.resolve(&view.page_title);
        let line = format!("{} - {} ({})", title, page_title, view.gold);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &line,
            info_rect,
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    Ok(())
}

/// Draw the character panel overlay with stat rows, spend/refund controls,
/// character vitals, and the selected stat effect.
pub fn draw_character_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &CharacterScreenView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, Color::rgba(0, 0, 0, 120))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        CHARACTER_PANEL_RECT,
        Color::rgba(14, 12, 18, 244),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &view.title,
        Rect::new(36.0, 30.0, 460.0, 24.0),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.subtitle,
        Rect::new(36.0, 54.0, 470.0, 18.0),
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;
    draw_button(renderer, assets, OVERLAY_CLOSE_RECT, "Close", false, false)?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &format!(
            "Level {}  XP {}  Points: {}",
            view.level_text, view.experience_text, view.points_text
        ),
        Rect::new(36.0, 82.0, 540.0, 18.0),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    for (index, row) in view
        .stat_rows
        .iter()
        .take(CHARACTER_STAT_ROW_COUNT)
        .enumerate()
    {
        let rect = character_stat_row_rect(index);
        if row.selected || row.hovered {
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
        let value = if row.pending_spent > 0 {
            format!("{} (+{})", row.value, row.pending_spent)
        } else {
            row.value.to_string()
        };
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &format!("{}  {}", row.label, value),
            Rect::new(rect.x + 8.0, rect.y, 206.0, rect.height),
            &TextStyle::left().with_color(if row.selected {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            }),
        )?;
        draw_button(
            renderer,
            assets,
            character_stat_minus_rect(index),
            "-",
            false,
            row.selected && row.can_decrement,
        )?;
        draw_button(
            renderer,
            assets,
            character_stat_plus_rect(index),
            "+",
            false,
            row.selected && row.can_increment,
        )?;
    }
    draw_box(
        renderer,
        CHARACTER_DETAIL_RECT,
        Color::rgba(8, 8, 12, 235),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    if let Some(row) = view.stat_rows.iter().find(|row| row.selected) {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::InterfaceSelected,
            &row.label,
            Rect::new(
                CHARACTER_DETAIL_RECT.x + 8.0,
                CHARACTER_DETAIL_RECT.y + 6.0,
                CHARACTER_DETAIL_RECT.width - 16.0,
                20.0,
            ),
            &TextStyle::left().with_color(UI_TEXT_SELECTED),
        )?;
        draw_text(
            renderer,
            assets,
            FontRole::Tooltip,
            &row.effect,
            Rect::new(
                CHARACTER_DETAIL_RECT.x + 8.0,
                CHARACTER_DETAIL_RECT.y + 32.0,
                CHARACTER_DETAIL_RECT.width - 16.0,
                CHARACTER_DETAIL_RECT.height - 40.0,
            ),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    draw_box(
        renderer,
        CHARACTER_VITALS_RECT,
        Color::rgba(8, 8, 12, 235),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    let mut vitals = vec![
        format!("HP {}   Mana {}", view.hp_text, view.mana_text),
        format!("Defense {}   Gold {}", view.defense, view.gold),
    ];
    if let Some(seculorum) = &view.seculorum_text {
        vitals.push(format!("Seculorum: {seculorum}"));
    }
    for (index, line) in vitals.iter().enumerate() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            line,
            Rect::new(
                CHARACTER_VITALS_RECT.x + 8.0,
                CHARACTER_VITALS_RECT.y + 5.0 + index as f32 * 20.0,
                CHARACTER_VITALS_RECT.width - 16.0,
                18.0,
            ),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    if let Some(status) = &view.status_line {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            status,
            CHARACTER_STATUS_RECT,
            &TextStyle::left().with_color(UI_TEXT_SELECTED),
        )?;
    }
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        CHARACTER_FOOTER_RECT,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )
}

/// Draw the visible game-over prompt over the current frame.
pub fn draw_game_over_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &GameOverView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, Color::rgba(0, 0, 0, 180))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        GAME_OVER_PANEL_RECT,
        Color::rgba(14, 10, 12, 248),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &view.title,
        Rect::new(180.0, 120.0, 280.0, 28.0),
        &TextStyle::centered().with_color(SCREEN_TEXT_ERROR),
    )?;
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        &view.body,
        Rect::new(190.0, 154.0, 260.0, 54.0),
        &TextStyle::centered().with_color(UI_TEXT_NORMAL),
    )?;
    for (index, item) in view.items.iter().enumerate() {
        draw_button(
            renderer,
            assets,
            game_over_item_rect(index),
            &item.label,
            item.selected,
            item.hovered,
        )?;
    }
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        GAME_OVER_FOOTER_RECT,
        &TextStyle::centered().with_color(UI_TEXT_NORMAL),
    )
}

/// Select the journal geometry that matches the loaded UI assets. Returns
/// [`JournalLayout::Vanilla`] when the six original `qst` backgrounds compose.
pub fn journal_layout_for_assets(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
) -> Result<JournalLayout, TextError> {
    Ok(
        if assets
            .tile_background(renderer, TileBackground::Journal)?
            .is_some()
        {
            JournalLayout::Vanilla
        } else {
            JournalLayout::Fallback
        },
    )
}

/// Resolve a journal/localizer key with an English literal fallback.
fn resolve_journal_key(assets: &TextUiAssets, key: &str, fallback: &str) -> String {
    assets
        .localizer
        .lookup(key)
        .map(str::to_owned)
        .unwrap_or_else(|| fallback.to_owned())
}

fn journal_title(assets: &TextUiAssets, view: &JournalScreenView) -> String {
    if let Some(title) = assets.localizer.lookup("e_pan182") {
        return title.to_owned();
    }
    if !view.title.is_empty() {
        view.title.clone()
    } else {
        "Journal".to_owned()
    }
}

fn journal_back_label(assets: &TextUiAssets) -> String {
    resolve_journal_key(assets, "e_pan167", "Back")
}

fn journal_text_role(assets: &TextUiAssets) -> FontRole {
    if assets.fonts.role(FontRole::Journal, 640).is_some() {
        FontRole::Journal
    } else {
        FontRole::Interface
    }
}

fn journal_body_rect(layout: JournalLayout) -> Rect {
    match layout {
        JournalLayout::Fallback => Rect::new(
            JOURNAL_BODY_RECT.x + 8.0,
            JOURNAL_BODY_RECT.y + 34.0,
            JOURNAL_BODY_RECT.width - 16.0,
            JOURNAL_BODY_RECT.height - 42.0,
        ),
        JournalLayout::Vanilla => JOURNAL_VANILLA_BODY_RECT,
    }
}

fn journal_body_style() -> TextStyle {
    TextStyle::left()
        .with_color(UI_TEXT_NORMAL)
        .with_extra_leading(2)
}

fn journal_scrolled_body(
    assets: &TextUiAssets,
    layout: JournalLayout,
    view: &JournalScreenView,
    scroll: usize,
) -> Option<(ScrolledTextLayout, Rect)> {
    let font = assets.fonts.role(journal_text_role(assets), 640)?;
    let rect = journal_body_rect(layout);
    if rect.is_empty() {
        return None;
    }
    let resolved = assets.localizer.resolve(&view.body);
    let body = if resolved.trim().is_empty() {
        "(no text)"
    } else {
        resolved.as_ref()
    };
    let scrolled = layout_text_scrolled(font, body, rect, &journal_body_style(), scroll);
    Some((scrolled, rect))
}

/// Maximum body scroll line offset for `view` using the chosen layout's
/// geometry and loaded journal/interface font. Returns `0` when the body fits
/// or no font is available.
pub fn journal_body_scroll_limit(
    assets: &TextUiAssets,
    layout: JournalLayout,
    view: &JournalScreenView,
) -> usize {
    journal_scrolled_body(assets, layout, view, 0)
        .map(|(scrolled, _)| scrolled.max_scroll)
        .unwrap_or(0)
}

fn draw_strike_through(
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
    let line_rect = vcenter_rect(area, font.line_height);
    let width = measure_line(font, text, style).min(area.width.max(0.0));
    if width <= 0.0 || line_rect.height <= 0.0 {
        return Ok(());
    }
    let strike = Rect::new(
        line_rect.x,
        line_rect.y + line_rect.height * 0.5,
        width,
        1.0,
    );
    renderer
        .draw_ui_rect(strike, style.color)
        .map_err(renderer_error)
}

fn draw_journal_scrollbar(
    renderer: &mut Renderer,
    track: Rect,
    scrolled: &ScrolledTextLayout,
) -> Result<(), TextError> {
    if scrolled.max_scroll == 0
        || scrolled.total_lines == 0
        || scrolled.visible_lines == 0
        || track.is_empty()
    {
        return Ok(());
    }
    renderer
        .draw_ui_rect(track, JOURNAL_SCROLL_TRACK)
        .map_err(renderer_error)?;
    let ratio = scrolled.visible_lines as f32 / scrolled.total_lines as f32;
    let thumb_height = (track.height * ratio).clamp(6.0_f32.min(track.height), track.height);
    let range = (track.height - thumb_height).max(0.0);
    let progress = scrolled.scroll as f32 / scrolled.max_scroll as f32;
    let thumb = Rect::new(
        track.x,
        track.y + range * progress,
        track.width,
        thumb_height,
    );
    renderer
        .draw_ui_rect(thumb, JOURNAL_SCROLL_THUMB)
        .map_err(renderer_error)
}

fn draw_journal_vanilla(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &JournalScreenView,
) -> Result<(), TextError> {
    let title = journal_title(assets, view);
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &title,
        JOURNAL_VANILLA_TITLE_RECT,
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    if !view.subtitle.trim().is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            &view.subtitle,
            JOURNAL_VANILLA_SUBTITLE_RECT,
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    let back = journal_back_label(assets);
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &back,
        JOURNAL_VANILLA_BACK_RECT,
        &TextStyle::centered().with_color(UI_TEXT_SELECTED),
    )?;

    let entry_role = journal_text_role(assets);
    for (index, entry) in view
        .entries
        .iter()
        .take(JOURNAL_VISIBLE_ENTRIES)
        .enumerate()
    {
        let rect = journal_vanilla_entry_rect(index);
        if entry.selected {
            renderer
                .draw_ui_rect(rect, JOURNAL_SELECTED_FILL)
                .map_err(renderer_error)?;
        } else if entry.hovered {
            renderer
                .draw_ui_rect(rect, JOURNAL_HOVER_FILL)
                .map_err(renderer_error)?;
        }
        let text_rect = Rect::new(
            rect.x + 4.0,
            rect.y,
            (rect.width - 8.0).max(0.0),
            rect.height,
        );
        let resolved = assets.localizer.resolve(&entry.title);
        let color = if entry.selected {
            UI_TEXT_SELECTED
        } else if entry.completed {
            SCREEN_TEXT_MUTED
        } else {
            UI_TEXT_NORMAL
        };
        let style = TextStyle::left().with_color(color);
        draw_text_vcenter(renderer, assets, entry_role, &resolved, text_rect, &style)?;
        if entry.completed {
            draw_strike_through(renderer, assets, entry_role, &resolved, text_rect, &style)?;
        }
    }

    let detail = JOURNAL_VANILLA_DETAIL_RECT;
    if view.body_title.is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            "(no journal entries)",
            Rect::new(
                detail.x + 8.0,
                detail.y + 8.0,
                (detail.width - 16.0).max(0.0),
                22.0,
            ),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    } else {
        let resolved_title = assets.localizer.resolve(&view.body_title);
        let title_style = TextStyle::left().with_color(UI_TEXT_SELECTED);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::MainMenu,
            &resolved_title,
            JOURNAL_VANILLA_DETAIL_TITLE_RECT,
            &title_style,
        )?;
        if view.body_completed {
            draw_strike_through(
                renderer,
                assets,
                FontRole::MainMenu,
                &resolved_title,
                JOURNAL_VANILLA_DETAIL_TITLE_RECT,
                &title_style,
            )?;
        }
        if let Some((scrolled, _)) =
            journal_scrolled_body(assets, JournalLayout::Vanilla, view, view.body_scroll)
        {
            draw_layout(renderer, &assets.atlas, &scrolled.layout).map_err(renderer_error)?;
            let track = Rect::new(
                detail.right() - 7.0,
                JOURNAL_VANILLA_BODY_RECT.y,
                3.0,
                JOURNAL_VANILLA_BODY_RECT.height,
            );
            draw_journal_scrollbar(renderer, track, &scrolled)?;
        }
    }

    let fallback_footer = "Up/Down: select  Left/Right: scroll  J/Esc: close";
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
        JOURNAL_VANILLA_FOOTER_RECT,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )
}

fn draw_journal_fallback(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &JournalScreenView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, Color::rgba(0, 0, 0, 120))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        JOURNAL_PANEL_RECT,
        Color::rgba(14, 12, 18, 244),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    let title = journal_title(assets, view);
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &title,
        Rect::new(36.0, 30.0, 460.0, 24.0),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.subtitle,
        Rect::new(36.0, 54.0, 470.0, 18.0),
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;
    draw_button(renderer, assets, OVERLAY_CLOSE_RECT, "Close", false, false)?;
    let entry_role = journal_text_role(assets);
    for (index, entry) in view
        .entries
        .iter()
        .take(JOURNAL_VISIBLE_ENTRIES)
        .enumerate()
    {
        let rect = journal_entry_rect(index);
        if entry.selected || entry.hovered {
            draw_box(
                renderer,
                rect,
                if entry.selected {
                    ROW_SELECTED_FILL
                } else {
                    ROW_HOVER_FILL
                },
                Some(if entry.selected {
                    UI_TEXT_SELECTED
                } else {
                    UI_PLACEHOLDER_BORDER
                }),
            )?;
        }
        let resolved_title = assets.localizer.resolve(&entry.title);
        let text_rect = Rect::new(
            rect.x + 4.0,
            rect.y,
            (rect.width - 8.0).max(0.0),
            rect.height,
        );
        let color = if entry.selected {
            UI_TEXT_SELECTED
        } else if entry.completed {
            SCREEN_TEXT_MUTED
        } else {
            UI_TEXT_NORMAL
        };
        let style = TextStyle::left().with_color(color);
        draw_text_vcenter(
            renderer,
            assets,
            entry_role,
            &resolved_title,
            text_rect,
            &style,
        )?;
        if entry.completed {
            draw_strike_through(
                renderer,
                assets,
                entry_role,
                &resolved_title,
                text_rect,
                &style,
            )?;
        }
    }
    draw_box(
        renderer,
        JOURNAL_BODY_RECT,
        Color::rgba(8, 8, 12, 235),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    if view.body_title.is_empty() {
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::Interface,
            "(no journal entries)",
            Rect::new(
                JOURNAL_BODY_RECT.x + 8.0,
                JOURNAL_BODY_RECT.y + 8.0,
                JOURNAL_BODY_RECT.width - 16.0,
                22.0,
            ),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    } else {
        let resolved_body_title = assets.localizer.resolve(&view.body_title);
        let title_rect = Rect::new(
            JOURNAL_BODY_RECT.x + 8.0,
            JOURNAL_BODY_RECT.y + 6.0,
            JOURNAL_BODY_RECT.width - 16.0,
            24.0,
        );
        let title_style = TextStyle::left().with_color(UI_TEXT_SELECTED);
        draw_text_vcenter(
            renderer,
            assets,
            FontRole::MainMenu,
            &resolved_body_title,
            title_rect,
            &title_style,
        )?;
        if view.body_completed {
            draw_strike_through(
                renderer,
                assets,
                FontRole::MainMenu,
                &resolved_body_title,
                title_rect,
                &title_style,
            )?;
        }
        if let Some((scrolled, body_rect)) =
            journal_scrolled_body(assets, JournalLayout::Fallback, view, view.body_scroll)
        {
            draw_layout(renderer, &assets.atlas, &scrolled.layout).map_err(renderer_error)?;
            let track = Rect::new(body_rect.right() - 3.0, body_rect.y, 2.0, body_rect.height);
            draw_journal_scrollbar(renderer, track, &scrolled)?;
        }
    }
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        JOURNAL_FOOTER_RECT,
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )
}

/// Draw the journal/quest log screen. Uses the original full-screen `qst`
/// tile background and layout when available, otherwise keeps the dark-panel
/// fallback overlay used by synthetic tests.
pub fn draw_journal_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &JournalScreenView,
) -> Result<(), TextError> {
    if let Some(texture) = assets.tile_background(renderer, TileBackground::Journal)? {
        let quad = Quad::textured(texture, SCREEN_RECT).with_uv(UvRect::FULL);
        renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        draw_journal_vanilla(renderer, assets, view)
    } else {
        draw_journal_fallback(renderer, assets, view)
    }
}

/// Draw the pause menu overlay (and quit confirmation when open).
pub fn draw_pause_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &PauseScreenView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, SCREEN_DIM)
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        PAUSE_PANEL_RECT,
        Color::rgba(14, 12, 18, 244),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &view.title,
        Rect::new(190.0, 108.0, 260.0, 26.0),
        &TextStyle::centered().with_color(UI_TEXT_SELECTED),
    )?;
    for (index, item) in view.items.iter().enumerate() {
        let rect = pause_menu_item_rect(index);
        draw_button(
            renderer,
            assets,
            rect,
            &item.label,
            item.selected,
            item.hovered,
        )?;
    }
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        PAUSE_FOOTER_RECT,
        &TextStyle::centered().with_color(UI_TEXT_NORMAL),
    )?;
    if let Some(confirm) = &view.confirm_quit {
        draw_confirm_popup(
            renderer,
            assets,
            PAUSE_CONFIRM_PANEL_RECT,
            &confirm.prompt,
            PAUSE_QUIT_YES_RECT,
            PAUSE_QUIT_NO_RECT,
            confirm.yes_selected,
        )?;
    }
    Ok(())
}

/// Draw the message/error popup over the current frame.
pub fn draw_message_popup(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &MessagePopupView,
) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(SCREEN_RECT, SCREEN_DIM)
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        MESSAGE_PANEL_RECT,
        Color::rgba(14, 12, 18, 248),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::MainMenu,
        &view.title,
        Rect::new(
            MESSAGE_PANEL_RECT.x + 12.0,
            MESSAGE_PANEL_RECT.y + 12.0,
            MESSAGE_PANEL_RECT.width - 24.0,
            28.0,
        ),
        &TextStyle::centered().with_color(UI_TEXT_SELECTED),
    )?;
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        &view.body,
        Rect::new(
            MESSAGE_PANEL_RECT.x + 16.0,
            MESSAGE_PANEL_RECT.y + 44.0,
            MESSAGE_PANEL_RECT.width - 32.0,
            94.0,
        ),
        &TextStyle::left().with_color(UI_TEXT_NORMAL),
    )?;
    draw_button(
        renderer,
        assets,
        MESSAGE_OK_RECT,
        &view.ok_label,
        false,
        view.ok_hovered,
    )
}

/// Draw the credits/about screen.
pub fn draw_credits_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &CreditsScreenView,
) -> Result<(), TextError> {
    draw_screen_background(renderer)?;
    draw_header(renderer, assets, &view.title, "")?;
    let mut body_start = CREDITS_LINES_RECT.y;
    if let (Some(first), true) = (
        view.lines.first(),
        assets.fonts.role(FontRole::Credits, 640).is_some(),
    ) {
        let rect = Rect::new(48.0, 72.0, 544.0, 40.0);
        if assets.fonts.role(FontRole::Credits, 640).is_some() {
            draw_text(
                renderer,
                assets,
                FontRole::Credits,
                first,
                rect,
                &TextStyle::centered().with_color(UI_TEXT_SELECTED),
            )?;
            body_start = 116.0;
        }
    }
    let remaining = if assets.fonts.role(FontRole::Credits, 640).is_some() && !view.lines.is_empty()
    {
        &view.lines[1..]
    } else {
        &view.lines[..]
    };
    let text = remaining.join("\n");
    let style = TextStyle::left()
        .with_color(UI_TEXT_NORMAL)
        .with_extra_leading(3);
    let body_rect = Rect::new(
        CREDITS_LINES_RECT.x,
        body_start,
        CREDITS_LINES_RECT.width,
        (CREDITS_LINES_RECT.bottom() - body_start).max(0.0),
    );
    draw_text(
        renderer,
        assets,
        FontRole::Interface,
        &text,
        body_rect,
        &style,
    )?;
    draw_text_vcenter(
        renderer,
        assets,
        FontRole::Interface,
        &view.footer,
        CREDITS_FOOTER_RECT,
        &TextStyle::centered().with_color(SCREEN_TEXT_MUTED),
    )
}
