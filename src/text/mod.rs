//! Text and UI module.
//!
//! Phase 5.1 owns `.fnt` font parsing, glyph page decoding, text layout, the
//! 640 x 480 UI layout rectangles, the main-menu selection model, and
//! rendering of menu/HUD/dialogue text and panels through the Phase 3 renderer.
//!
//! # Submodules
//!
//! - [`fnt`]: `.fnt` parser, kerning table, font lookup, [`FontSet`], [`FontRole`].
//! - [`page`]: palette decoding, [`GlyphPages`], [`FontAtlas`], UV bias helpers.
//! - [`layout`]: [`TextStyle`], wrapping/alignment, [`TextLayout`], [`GlyphQuad`],
//!   and [`draw_layout`] / [`draw_text`] into a [`crate::renderer::Renderer`].
//! - [`localize`]: [`Localizer`] and literal-fallback key resolution over
//!   [`crate::data::lang`].
//! - [`ui`]: [`UiLayout`] rectangles and [`MainMenuState`].
//! - [`render`]: [`TextUiAssets`] loader and headless drawing of the main menu,
//!   HUD, and dialogue mock frames.
//! - [`screens`]: Phase 6 P6.1 load/save, options, inventory, journal, pause,
//!   credits, and message popup rendering helpers.
//! - [`spell_screen`]: original-layout spell screen view structs and renderer
//!   using the `spel` tile background and optional `SPELLEX.BIN` sheet.
//!
//! # Quick example
//!
//! ```no_run
//! use opensoulbringer::renderer::{Color, Rect, RenderConfig, Renderer};
//! use opensoulbringer::text::{
//!     FontRole, FontSet, GlyphPages, FontAtlas, TextStyle, layout_text, draw_layout,
//! };
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let data = std::path::Path::new("game/data");
//! let fonts = FontSet::load_dir(data)?;
//! let pages = GlyphPages::load(data)?;
//! let mut renderer = Renderer::new(&RenderConfig::headless(640, 480))?;
//! let atlas = FontAtlas::upload(&mut renderer, &pages)?;
//! renderer.begin_frame()?;
//! renderer.clear(Color::BLACK)?;
//! let font = fonts.role(FontRole::MainMenu, 640).expect("magc loaded");
//! let layout = layout_text(
//!     font,
//!     "New Game",
//!     Rect::new(240.83, 75.94, 157.5, 45.94),
//!     &TextStyle::centered(),
//! );
//! draw_layout(&mut renderer, &atlas, &layout)?;
//! let frame = renderer.end_frame()?;
//! # let _ = frame;
//! # Ok(())
//! # }
//! ```

pub mod console;
pub mod fnt;
pub mod layout;
pub mod localize;
pub mod page;
pub mod render;
pub mod screens;
pub mod spell_screen;
pub mod ui;

mod error;

pub use error::TextError;

pub use console::{
    CONSOLE_PANEL_BORDER, CONSOLE_PANEL_FILL, CONSOLE_PANEL_RECT, CONSOLE_VISIBLE_LINES,
    ConsolePanelLayout, ConsoleScreenView, console_layout_for_scale,
    console_visible_lines_for_scale, draw_console_overlay,
};
pub use fnt::{
    FNT_RECORD_BYTES, FNT_RECORD_MARKER, FNT_RECORD_TAIL, FONT_MATERIAL_FIRST, FONT_MATERIAL_LAST,
    Font, FontRecord, FontRole, FontSet, load_fnt, parse_fnt,
};
pub use layout::{
    CONTRAST_OUTLINE_OFFSETS, DEFAULT_FALLBACK_CODE, GlyphQuad, ScrolledTextLayout, TextAlign,
    TextLayout, TextLine, TextMetrics, TextStyle, draw_layout, draw_layout_with_options, draw_text,
    layout_text, layout_text_scrolled, measure_line, measure_text, measure_word,
};
pub use localize::{Localizer, localize, resolve_text};
pub use page::{
    FontAtlas, GlyphPage, GlyphPages, PAGE_FILE_BYTES, PAGE_HEIGHT, PAGE_PIXEL_COUNT, PAGE_WIDTH,
    PALETTE_BYTES, Palette, QUAD_PIXEL_BIAS, UV_TEXEL_BIAS, material_page_file,
    page_number_material, page_uv_biased, page_uv_unbiased, uv_from_inclusive_pixels,
};
pub use render::{
    DIALOGUE_LOG_VISIBLE_ROWS, DialogueLogLayout, DialogueRenderOptions, DialogueScreenRects,
    DialogueTextContrastPlan, DialogueView, HUD_PAGES, HudView, JOURNAL_TILE_PAGES,
    MENU_TILE_CELLS, MENU_TILE_PAGES, SPELL_TILE_PAGES, SPELLEX_PAGE_FILE, TRADE_TILE_PAGES,
    TextRenderOptions, TextUiAssets, TileBackground, UI_BOX_FILL, UI_PLACEHOLDER_BG,
    UI_PLACEHOLDER_BORDER, UI_TEXT_NORMAL, UI_TEXT_SELECTED, choice_row_label, dialogue_log_layout,
    dialogue_log_lines, dialogue_screen_rects, dialogue_text_contrast_plan,
    draw_dialogue_log_screen, draw_dialogue_screen, draw_dialogue_screen_with_options,
    draw_hud_screen, draw_main_menu_screen, draw_role_text, main_menu_copyright_rect,
    render_dialogue_frame, render_hud_frame, render_main_menu_frame, scaled_hud_message_box_rects,
};
pub use screens::{
    BACK_BUTTON_RECT, CHARACTER_DETAIL_RECT, CHARACTER_FOOTER_RECT, CHARACTER_PANEL_RECT,
    CHARACTER_STAT_ROW_COUNT, CHARACTER_STATUS_RECT, CHARACTER_VITALS_RECT, CREDITS_FOOTER_RECT,
    CREDITS_LINES_RECT, CharacterScreenView, CharacterStatRowView, CreditsScreenView,
    GAME_OVER_FOOTER_RECT, GAME_OVER_ITEM_COUNT, GAME_OVER_PANEL_RECT, GameOverItemView,
    GameOverView, INVENTORY_ACTION_BUTTON_COUNT, INVENTORY_ACTION_LABELS, INVENTORY_DETAIL_RECT,
    INVENTORY_EQUIPPED_RECT, INVENTORY_FOOTER_RECT, INVENTORY_PANEL_RECT, INVENTORY_STATUS_RECT,
    INVENTORY_VISIBLE_ROWS, InventoryActionButtonView, InventoryRowView, InventoryScreenView,
    JOURNAL_BODY_RECT, JOURNAL_FOOTER_RECT, JOURNAL_HOVER_FILL, JOURNAL_PANEL_RECT,
    JOURNAL_SCROLL_THUMB, JOURNAL_SCROLL_TRACK, JOURNAL_SELECTED_FILL, JOURNAL_VANILLA_BACK_RECT,
    JOURNAL_VANILLA_BODY_RECT, JOURNAL_VANILLA_CONTENT_RECT, JOURNAL_VANILLA_DETAIL_RECT,
    JOURNAL_VANILLA_DETAIL_TITLE_RECT, JOURNAL_VANILLA_FOOTER_RECT, JOURNAL_VANILLA_LIST_RECT,
    JOURNAL_VANILLA_SUBTITLE_RECT, JOURNAL_VANILLA_TITLE_RECT, JOURNAL_VISIBLE_ENTRIES,
    JournalEntryRowView, JournalLayout, JournalScreenView, MESSAGE_OK_RECT, MESSAGE_PANEL_RECT,
    MessagePopupView, NAME_ENTRY_PANEL_RECT, OPTIONS_FOOTER_RECT, OPTIONS_VISIBLE_LINES,
    OVERLAY_CLOSE_RECT, OVERWRITE_NO_RECT, OVERWRITE_PANEL_RECT, OVERWRITE_YES_RECT,
    OptionsLineView, OptionsScreenView, OverwriteConfirmView, PAUSE_CONFIRM_PANEL_RECT,
    PAUSE_FOOTER_RECT, PAUSE_PANEL_RECT, PAUSE_QUIT_NO_RECT, PAUSE_QUIT_YES_RECT, PauseConfirmView,
    PauseMenuItemView, PauseScreenView, SCREEN_BG, SCREEN_DIM, SCREEN_PANEL_FILL, SCREEN_RECT,
    SCREEN_TEXT_ERROR, SCREEN_TEXT_MUTED, SCREEN_TEXT_VALID, SHOP_ACTION_BUTTON_COUNT,
    SHOP_GRID_COLUMNS, SHOP_GRID_ROWS, SHOP_HOVER_FILL, SHOP_PORTRAIT_RECT, SHOP_SELECTED_FILL,
    SHOP_STATUS_RECT, SHOP_VISIBLE_ROWS, SLOT_LIST_FOOTER_RECT, SLOT_ROW_MAX, ShopActionButtonView,
    ShopRowView, ShopScreenView, SlotListRowView, SlotListScreenView, SlotNameEntryView,
    SlotStatusKind, back_button_rect, character_stat_minus_rect, character_stat_minus_rect_for,
    character_stat_plus_rect, character_stat_plus_rect_for, character_stat_row_rect,
    character_stat_row_rect_for, choose_text_role, confirm_prompt_rect, draw_character_screen,
    draw_credits_screen, draw_game_over_screen, draw_inventory_screen, draw_journal_screen,
    draw_message_popup, draw_options_screen, draw_pause_screen, draw_screen_background,
    draw_shop_screen, draw_slot_list_screen, game_over_item_rect, game_over_item_rect_for,
    inventory_action_button_rect, inventory_action_button_rect_for, inventory_row_rect,
    inventory_row_rect_for, inventory_visible_rows, journal_body_scroll_limit, journal_entry_rect,
    journal_entry_rect_for, journal_layout_for_assets, journal_vanilla_back_rect,
    journal_vanilla_entry_rect, journal_vanilla_entry_rect_for, journal_visible_entries,
    message_ok_rect, message_popup_body_rect, message_popup_title_rect, name_entry_hint_rect,
    name_entry_panel_rect, options_line_rect, options_line_rect_for, overlay_close_rect,
    overwrite_no_rect, overwrite_yes_rect, pause_menu_item_rect, pause_menu_item_rect_for,
    pause_quit_no_rect, pause_quit_yes_rect, scaled_button_rect, shop_action_button_rect,
    shop_action_button_rect_for, shop_grid_cell_rect, shop_grid_cell_rect_for, slot_row_rect,
    slot_row_rect_for, slot_row_text_rects_for, status_line_rects_for, text_role_fits_layout,
};
pub use spell_screen::{
    SPELL_BACK_RECT, SPELL_CONTENT_RECT, SPELL_COST_RECT, SPELL_DESCRIPTION_LABEL_RECT,
    SPELL_DESCRIPTION_RECT, SPELL_DETAIL_NAME_RECT, SPELL_DETAIL_RECT, SPELL_ELEMENT_RECT,
    SPELL_EXAMINE_RECT, SPELL_FALLBACK_BG, SPELL_FALLBACK_BORDER, SPELL_FALLBACK_PANEL,
    SPELL_FOOTER_RECT, SPELL_HOVER_FILL, SPELL_LIST_RECT, SPELL_SELECTED_FILL, SPELL_STATUS_RECT,
    SPELL_SUBTITLE_RECT, SPELL_TARGET_RECT, SPELL_TITLE_RECT, SPELL_VISIBLE_ROWS, SpellRowView,
    SpellScreenView, draw_spell_screen, resolved_spell_status_line, spell_row_rect,
    spell_row_rect_for, spell_row_text_rects_for, spell_visible_rows,
};
pub use ui::{
    DialogueLayout, HudFill, HudLayout, HudTile, MainMenuAction, MainMenuItem, MainMenuLayout,
    MainMenuState, UI_HEIGHT, UI_LAYOUT, UI_WIDTH, UiLayout,
};
