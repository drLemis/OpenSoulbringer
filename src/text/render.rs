//! Headless UI rendering helpers for the main menu, HUD, and dialogue view.
//!
//! The helpers draw through [`crate::renderer::Renderer`] in 640 x 480 canvas
//! coordinates. Loaded `.b16` pages and font-page atlases are used where they
//! are present; missing optional art falls back to documented placeholder
//! rectangles and labels.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::config::SubtitleContrast;
use crate::dialogue::DialogueHistoryEntry;
use crate::renderer::{Color, Quad, Rect, Renderer, TextureId, UvRect};

use super::TextError;
use super::fnt::{FontRole, FontSet};
use super::layout::{TextAlign, TextStyle, draw_layout, layout_text, measure_text};
use super::localize::Localizer;
use super::page::{FontAtlas, GlyphPages, find_file_case_insensitive};
use super::ui::{HudFill, HudTile, MainMenuState, UI_LAYOUT};

/// Font-page and optional UI page materials for the main-menu tiles.
pub const MENU_TILE_PAGES: [(u32, &str); 6] = [
    (0x66, "fetlu.b16"),
    (0x67, "fetmu.b16"),
    (0x68, "fetru.b16"),
    (0x69, "feblu.b16"),
    (0x6A, "febmu.b16"),
    (0x6B, "febru.b16"),
];

/// Destination cells for the six main-menu background tiles, in material
/// order `0x66..=0x6B`.
pub const MENU_TILE_CELLS: [Rect; 6] = [
    Rect::new(0.0, 0.0, 213.33, 240.0),
    Rect::new(213.33, 0.0, 213.34, 240.0),
    Rect::new(426.67, 0.0, 213.33, 240.0),
    Rect::new(0.0, 240.0, 213.33, 240.0),
    Rect::new(213.33, 240.0, 213.34, 240.0),
    Rect::new(426.67, 240.0, 213.33, 240.0),
];

/// Optional HUD sprite pages loaded from `data/`.
pub const HUD_PAGES: [(u32, &str); 6] = [
    (0x49, "tpage73.b16"),
    (0x4A, "tpage74.b16"),
    (0x4B, "tpage75.b16"),
    (0x4C, "tpage76.b16"),
    (0x4D, "tpage77.b16"),
    (0x59, "tpage89.b16"),
];

/// Normal text tint (white keeps the decoded palette artwork unchanged).
pub const UI_TEXT_NORMAL: Color = Color::WHITE;
/// Highlight tint for selected or hovered text. Exact original colours are
/// Open in the note; this is a documented approximation.
pub const UI_TEXT_SELECTED: Color = Color::rgb(255, 238, 176);
/// Placeholder fill for missing UI art.
pub const UI_PLACEHOLDER_BG: Color = Color::rgb(24, 22, 30);
/// Placeholder border for boxes and frames.
pub const UI_PLACEHOLDER_BORDER: Color = Color::rgb(168, 138, 72);
/// Dialog/choice box fill.
pub const UI_BOX_FILL: Color = Color::rgba(0, 0, 0, 235);

/// Loaded data needed to draw text and UI screens.
pub struct TextUiAssets {
    /// All `.fnt` fonts in the data directory.
    pub fonts: FontSet,
    /// Uploaded font-page textures.
    pub atlas: FontAtlas,
    /// Decoded glyph pages retained for palette access and diagnostics.
    pub pages: GlyphPages,
    /// Optional `.b16` UI page textures keyed by material slot.
    pub textures: BTreeMap<u32, TextureId>,
    /// Localized strings from optional `e_panel.uni` and `Stage1.uni`.
    pub localizer: Localizer,
}

impl TextUiAssets {
    /// Load fonts, font pages, localization, and existing menu/HUD `.b16`
    /// pages from a game `data` directory. Missing optional art files are
    /// skipped so synthetic directories can render placeholders.
    pub fn load(renderer: &mut Renderer, data_dir: &Path) -> Result<Self, TextError> {
        let fonts = FontSet::load_dir(data_dir)?;
        let pages = GlyphPages::load(data_dir)?;
        let localizer = load_optional_localizer(data_dir)?;
        let atlas = FontAtlas::upload(renderer, &pages)?;
        let mut textures = BTreeMap::new();
        let entries = MENU_TILE_PAGES.iter().chain(HUD_PAGES.iter());
        for &(material, file_name) in entries {
            match load_optional_b16(renderer, data_dir, file_name) {
                Ok(Some(texture)) => {
                    textures.insert(material, texture);
                }
                Ok(None) => {}
                Err(err) => {
                    for texture in textures.values().copied() {
                        let _ = renderer.release_texture(texture);
                    }
                    atlas.release(renderer);
                    return Err(err);
                }
            }
        }
        Ok(Self {
            fonts,
            atlas,
            pages,
            textures,
            localizer,
        })
    }

    /// Texture handle for a non-font UI material.
    pub fn texture(&self, material: u32) -> Option<TextureId> {
        self.textures.get(&material).copied()
    }

    /// Return the palette used by glyph and portrait pages.
    pub fn palette(&self) -> &super::page::Palette {
        self.pages.palette()
    }

    /// Release all GPU textures owned by these assets.
    pub fn release(self, renderer: &mut Renderer) {
        let TextUiAssets {
            atlas, textures, ..
        } = self;
        atlas.release(renderer);
        for texture in textures.values().copied() {
            let _ = renderer.release_texture(texture);
        }
    }

    /// Upload one 8-bit 256 x 256 page file (for example a portrait `.bin`)
    /// through the loaded palette.
    pub fn upload_palette_page(
        &self,
        renderer: &mut Renderer,
        path: &Path,
    ) -> Result<TextureId, TextError> {
        let bytes =
            fs::read(path).map_err(|err| TextError::io(path, format!("read failed: {err}")))?;
        let page = super::page::GlyphPage::decode(0x4E, &bytes, self.palette())?;
        renderer
            .create_texture_rgba(
                super::page::PAGE_WIDTH,
                super::page::PAGE_HEIGHT,
                page.rgba(),
            )
            .map_err(|err| TextError::Renderer(err.to_string()))
    }
}

fn load_optional_localizer(data_dir: &Path) -> Result<Localizer, TextError> {
    let mut localizer = Localizer::new();
    let lang_dir = data_dir.join("lang").join("english");
    if lang_dir.is_dir() {
        for candidate in ["e_panel.uni", "e_stage1.uni", "stage1.uni"] {
            if let Ok(path) = find_file_case_insensitive(&lang_dir, candidate) {
                localizer.load_optional_uni(&path)?;
            }
        }
    }
    Ok(localizer)
}

fn load_optional_b16(
    renderer: &mut Renderer,
    data_dir: &Path,
    file_name: &str,
) -> Result<Option<TextureId>, TextError> {
    let path = match find_file_case_insensitive(data_dir, file_name) {
        Ok(path) => path,
        Err(_) => return Ok(None),
    };
    let bytes =
        fs::read(&path).map_err(|err| TextError::io(&path, format!("read failed: {err}")))?;
    renderer
        .create_texture_b16_page(&bytes)
        .map(Some)
        .map_err(|err| TextError::Renderer(err.to_string()))
}

fn renderer_error(err: crate::renderer::RendererError) -> TextError {
    TextError::Renderer(err.to_string())
}

fn inset(rect: Rect, amount: f32) -> Rect {
    let width = (rect.width - amount * 2.0).max(0.0);
    let height = (rect.height - amount * 2.0).max(0.0);
    Rect::new(rect.x + amount, rect.y + amount, width, height)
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

fn draw_tile(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    tile: &HudTile,
    placeholder: Color,
) -> Result<(), TextError> {
    match assets.texture(tile.material) {
        Some(texture) => {
            let quad = Quad::textured(texture, tile.dest).with_uv(tile.uv());
            renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        }
        None => {
            renderer
                .draw_ui_rect(tile.dest, placeholder)
                .map_err(renderer_error)?;
        }
    }
    Ok(())
}

fn vcenter_rect(area: Rect, line_height: i32) -> Rect {
    let height = line_height.max(1) as f32;
    let y = area.y + ((area.height - height) * 0.5).max(0.0);
    Rect::new(area.x, y, area.width, height)
}

/// Draw text using a role-selected font. Returns the number of recorded glyph
/// quads; a missing role font records nothing and returns `Ok(0)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_role_text(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    role: FontRole,
    screen_width: u32,
    text: &str,
    rect: Rect,
    style: &TextStyle,
) -> Result<usize, TextError> {
    let Some(font) = assets.fonts.role(role, screen_width) else {
        return Ok(0);
    };
    let layout = layout_text(font, text, rect, style);
    draw_layout(renderer, &assets.atlas, &layout).map_err(renderer_error)
}

fn draw_centered_role_text(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    role: FontRole,
    screen_width: u32,
    text: &str,
    area: Rect,
    color: Color,
) -> Result<usize, TextError> {
    let Some(font) = assets.fonts.role(role, screen_width) else {
        return Ok(0);
    };
    let text_rect = vcenter_rect(area, font.line_height);
    let style = TextStyle::centered().with_color(color);
    let layout = layout_text(font, text, text_rect, &style);
    draw_layout(renderer, &assets.atlas, &layout).map_err(renderer_error)
}

/// Draw the six main-menu background tiles into their 213.33 x 240 cells.
fn draw_main_menu_tiles(renderer: &mut Renderer, assets: &TextUiAssets) -> Result<(), TextError> {
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgb(8, 8, 12))
        .map_err(renderer_error)?;
    for (index, &(material, _)) in MENU_TILE_PAGES.iter().enumerate() {
        let dest = MENU_TILE_CELLS[index];
        match assets.texture(material) {
            Some(texture) => {
                let quad = Quad::textured(texture, dest).with_uv(UvRect::FULL);
                renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
            }
            None => {
                renderer
                    .draw_ui_rect(dest, UI_PLACEHOLDER_BG)
                    .map_err(renderer_error)?;
            }
        }
    }
    Ok(())
}

/// Draw the main menu: tile background, five localized button labels,
/// copyright line, and the Quit confirmation prompt when open.
pub fn draw_main_menu_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    state: &MainMenuState,
) -> Result<(), TextError> {
    draw_main_menu_tiles(renderer, assets)?;
    let layout = UI_LAYOUT.main_menu;
    let screen_width = 640u32;
    let items = layout.items();
    for item in items {
        let text = assets.localizer.resolve(item.key);
        let active =
            state.selected_index() == Some(item.index) || state.hovered_index() == Some(item.index);
        let color = if active {
            UI_TEXT_SELECTED
        } else {
            UI_TEXT_NORMAL
        };
        draw_centered_role_text(
            renderer,
            assets,
            FontRole::MainMenu,
            screen_width,
            &text,
            item.rect,
            color,
        )?;
    }

    let copyright = assets.localizer.resolve("e_pancop");
    draw_role_text(
        renderer,
        assets,
        FontRole::MainMenu,
        screen_width,
        &copyright,
        layout.copyright,
        &TextStyle::right().with_color(UI_TEXT_NORMAL),
    )?;

    if state.quit_confirm_open() {
        let overlay = Rect::new(0.0, 0.0, 640.0, 480.0);
        renderer
            .draw_ui_rect(overlay, Color::rgba(0, 0, 0, 120))
            .map_err(renderer_error)?;
        let panel = Rect::from_min_max(200.0, 146.0, 440.0, 296.0);
        draw_box(
            renderer,
            panel,
            Color::rgba(12, 10, 16, 235),
            Some(UI_PLACEHOLDER_BORDER),
        )?;
        let prompt = assets.localizer.resolve("e_optqt2");
        draw_centered_role_text(
            renderer,
            assets,
            FontRole::MainMenu,
            screen_width,
            &prompt,
            layout.quit_prompt,
            UI_TEXT_NORMAL,
        )?;
        let yes_selected = state.quit_confirm_yes_selected();
        for (rect, key, selected) in [
            (layout.quit_yes, "e_optlso", yes_selected),
            (layout.quit_no, "e_optlsn", !yes_selected),
        ] {
            draw_box(
                renderer,
                rect,
                if selected {
                    Color::rgba(70, 56, 24, 235)
                } else {
                    UI_BOX_FILL
                },
                Some(if selected {
                    UI_TEXT_SELECTED
                } else {
                    UI_PLACEHOLDER_BORDER
                }),
            )?;
            let label = assets.localizer.resolve(key);
            draw_centered_role_text(
                renderer,
                assets,
                FontRole::MainMenu,
                screen_width,
                &label,
                rect,
                if selected {
                    UI_TEXT_SELECTED
                } else {
                    UI_TEXT_NORMAL
                },
            )?;
        }
    }
    Ok(())
}

/// Values for one HUD mock frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HudView {
    /// Player health fraction (`0.0..=1.0`).
    pub health: f32,
    /// Player mana fraction (`0.0..=1.0`).
    pub mana: f32,
    /// Optional enemy health fraction.
    pub enemy_health: Option<f32>,
    /// Optional one-line message shown in an `hbut` box above the HUD.
    pub message: Option<String>,
}

impl Default for HudView {
    fn default() -> Self {
        Self {
            health: 1.0,
            mana: 1.0,
            enemy_health: None,
            message: None,
        }
    }
}

impl HudView {
    /// HUD view with player health and mana fractions.
    pub fn new(health: f32, mana: f32) -> Self {
        Self {
            health,
            mana,
            enemy_health: None,
            message: None,
        }
    }
}

fn draw_hud_fill(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    fill: HudFill,
    fallback_color: Color,
) -> Result<(), TextError> {
    match assets.texture(fill.material) {
        Some(texture) => {
            let quad = Quad::textured(texture, fill.dest).with_uv(fill.uv);
            renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        }
        None => {
            renderer
                .draw_ui_rect(fill.dest, fallback_color)
                .map_err(renderer_error)?;
        }
    }
    Ok(())
}

/// Draw the HUD mock: right action column, bottom bar, orb caps, compass,
/// health/mana fills, documented column labels, and optional message box.
pub fn draw_hud_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &HudView,
) -> Result<(), TextError> {
    let layout = UI_LAYOUT.hud;
    let screen_width = 640u32;
    for tile in layout.tiles() {
        draw_tile(
            renderer,
            assets,
            &tile,
            if tile.material == 0x59 {
                Color::rgb(30, 34, 44)
            } else {
                Color::rgb(30, 26, 20)
            },
        )?;
    }

    if let Some(fill) = layout.health_fill_for(view.health) {
        draw_hud_fill(renderer, assets, fill, Color::rgb(190, 40, 32))?;
    }
    if let Some(fill) = layout.mana_fill_for(view.mana) {
        draw_hud_fill(renderer, assets, fill, Color::rgb(36, 64, 190))?;
    }
    if let Some(enemy) = view.enemy_health {
        if let Some(fill) = layout.enemy_health_fill_for(enemy) {
            draw_hud_fill(renderer, assets, fill, Color::rgb(190, 40, 32))?;
        }
    }

    draw_centered_role_text(
        renderer,
        assets,
        FontRole::Interface,
        screen_width,
        "CUT",
        layout.cut_row,
        UI_TEXT_NORMAL,
    )?;
    draw_centered_role_text(
        renderer,
        assets,
        FontRole::InterfaceAlt,
        screen_width,
        "CUT LOW",
        layout.cut_low_row,
        UI_TEXT_NORMAL,
    )?;
    let combo = assets
        .localizer
        .lookup("e_pan189")
        .map(str::to_owned)
        .unwrap_or_else(|| "COMBO".to_owned());
    draw_centered_role_text(
        renderer,
        assets,
        FontRole::Interface,
        screen_width,
        &combo,
        layout.combo_row,
        UI_TEXT_SELECTED,
    )?;

    if let Some(message) = &view.message {
        let fallback_width = 220.0f32;
        let box_width = assets
            .fonts
            .role(FontRole::Tooltip, screen_width)
            .map(|font| {
                measure_text(font, message, &TextStyle::left(), None)
                    .width
                    .min(560.0)
                    + 12.0
            })
            .unwrap_or(fallback_width)
            .max(40.0);
        let box_rect = Rect::new((640.0 - box_width) * 0.5, 390.0, box_width, 22.0);
        draw_box(renderer, box_rect, UI_BOX_FILL, Some(UI_PLACEHOLDER_BORDER))?;
        let text_rect = inset(box_rect, 2.0);
        draw_role_text(
            renderer,
            assets,
            FontRole::Tooltip,
            screen_width,
            message,
            text_rect,
            &TextStyle::centered().with_color(UI_TEXT_NORMAL),
        )?;
    }
    Ok(())
}

/// Presentation options for the windowed dialogue overlay.
///
/// The default value is the original layout/draw path and produces identical
/// quads. Headless replay always passes the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DialogueRenderOptions {
    /// Subtitle contrast treatment for the dialogue text.
    pub contrast: SubtitleContrast,
}

impl DialogueRenderOptions {
    /// Options for a subtitle contrast setting.
    pub fn with_contrast(contrast: SubtitleContrast) -> Self {
        Self { contrast }
    }

    /// True when every option matches the original draw path.
    pub fn is_default(&self) -> bool {
        self.contrast == SubtitleContrast::Original
    }
}

/// Pure draw plan for dialogue text contrast.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogueTextContrastPlan {
    /// Offsets for dark outline copies drawn before the normal glyphs.
    pub outline_offsets: Vec<(f32, f32)>,
    /// Optional backing rectangle drawn behind the dialogue box.
    pub backing: Option<Rect>,
    /// Fill color for the backing rectangle.
    pub backing_color: Option<Color>,
}

/// Build the contrast plan for `contrast` around `text_box`.
///
/// `Original` returns an empty plan so the caller keeps the exact original
/// draw sequence. `Outline` adds eight 1-pixel dark offsets. `Backing` extends
/// a dark rectangle around the dialogue text box.
pub fn dialogue_text_contrast_plan(
    contrast: SubtitleContrast,
    text_box: Rect,
) -> DialogueTextContrastPlan {
    match contrast {
        SubtitleContrast::Original => DialogueTextContrastPlan {
            outline_offsets: Vec::new(),
            backing: None,
            backing_color: None,
        },
        SubtitleContrast::Outline => DialogueTextContrastPlan {
            outline_offsets: vec![
                (1.0, 0.0),
                (-1.0, 0.0),
                (0.0, 1.0),
                (0.0, -1.0),
                (1.0, 1.0),
                (-1.0, 1.0),
                (1.0, -1.0),
                (-1.0, -1.0),
            ],
            backing: None,
            backing_color: None,
        },
        SubtitleContrast::Backing => DialogueTextContrastPlan {
            outline_offsets: Vec::new(),
            backing: Some(Rect::new(
                text_box.x - 4.0,
                text_box.y - 4.0,
                text_box.width + 8.0,
                text_box.height + 8.0,
            )),
            backing_color: Some(Color::rgba(0, 0, 0, 220)),
        },
    }
}

/// Prefix a choice row with its 1-based number when numbered choices are on.
/// With `numbered == false` the original text is returned unchanged.
pub fn choice_row_label(index: usize, text: &str, numbered: bool) -> String {
    if numbered {
        format!("{}. {}", index + 1, text)
    } else {
        text.to_owned()
    }
}

/// Number of dialogue history rows shown in the overlay.
pub const DIALOGUE_LOG_VISIBLE_ROWS: usize = 12;

/// Format the most recent history entries for the dialogue log overlay.
pub fn dialogue_log_lines(entries: &[DialogueHistoryEntry], max_rows: usize) -> Vec<String> {
    let start = entries.len().saturating_sub(max_rows);
    entries[start..]
        .iter()
        .map(|entry| match entry.speaker.as_deref() {
            Some(speaker) if !speaker.trim().is_empty() => format!("{speaker}: {}", entry.text),
            _ => entry.text.clone(),
        })
        .collect()
}

/// Draw the toggleable in-memory dialogue history panel over the game frame.
pub fn draw_dialogue_log_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    entries: &[DialogueHistoryEntry],
) -> Result<(), TextError> {
    let panel = Rect::new(24.0, 24.0, 592.0, 340.0);
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgba(0, 0, 0, 90))
        .map_err(renderer_error)?;
    draw_box(
        renderer,
        panel,
        Color::rgba(8, 8, 12, 230),
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    draw_role_text(
        renderer,
        assets,
        FontRole::MainMenu,
        640,
        "Dialogue Log",
        Rect::new(panel.x + 8.0, panel.y + 6.0, panel.width - 16.0, 20.0),
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    let lines = dialogue_log_lines(entries, DIALOGUE_LOG_VISIBLE_ROWS);
    if lines.is_empty() {
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            "(no dialogue yet)",
            Rect::new(panel.x + 8.0, panel.y + 30.0, panel.width - 16.0, 20.0),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
        return Ok(());
    }
    for (index, line) in lines.iter().enumerate() {
        let rect = Rect::new(
            panel.x + 8.0,
            panel.y + 30.0 + index as f32 * 19.0,
            panel.width - 16.0,
            19.0,
        );
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            line,
            rect,
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
    }
    Ok(())
}

/// Values for one dialogue mock frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DialogueView {
    /// Line key or literal text resolved through the assets localizer.
    pub text: String,
    /// Draw the portrait on the left (player speaks) when true.
    pub speaker_left: bool,
    /// Choice keys or literals, displayed below the dialogue box.
    pub choices: Vec<String>,
    /// Hovered choice row index.
    pub hovered_choice: Option<usize>,
    /// Optional already-uploaded portrait texture.
    pub portrait_texture: Option<TextureId>,
}

impl DialogueView {
    /// Build a view with a text key and no choices.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// Replace the choice list.
    pub fn with_choices(mut self, choices: &[&str]) -> Self {
        self.choices = choices.iter().map(|choice| (*choice).to_owned()).collect();
        self
    }
}

/// Draw the conversation overlay with the original (default) presentation.
pub fn draw_dialogue_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &DialogueView,
) -> Result<(), TextError> {
    draw_dialogue_screen_with_options(renderer, assets, view, &DialogueRenderOptions::default())
}

/// Draw the conversation overlay with presentation-only QoL options.
///
/// With [`DialogueRenderOptions::default`] this follows the exact original
/// draw sequence (overlay, bands, portrait, box, text, choices) and produces
/// byte-identical quads.
pub fn draw_dialogue_screen_with_options(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &DialogueView,
    options: &DialogueRenderOptions,
) -> Result<(), TextError> {
    let layout = UI_LAYOUT.dialogue;
    let screen_width = 640u32;

    renderer
        .draw_ui_rect(layout.overlay, Color::rgba(0, 0, 0, 140))
        .map_err(renderer_error)?;
    renderer
        .draw_ui_rect(layout.letterbox_top, Color::BLACK)
        .map_err(renderer_error)?;
    renderer
        .draw_ui_rect(layout.letterbox_bottom, Color::BLACK)
        .map_err(renderer_error)?;

    let portrait_rect = if view.speaker_left {
        layout.portrait_left
    } else {
        layout.portrait
    };
    match view.portrait_texture {
        Some(texture) => {
            let quad = Quad::textured(texture, portrait_rect).with_uv(UvRect::FULL);
            renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        }
        None => {
            draw_box(
                renderer,
                portrait_rect,
                Color::rgb(26, 24, 34),
                Some(UI_PLACEHOLDER_BORDER),
            )?;
        }
    }

    let text = assets.localizer.resolve(&view.text);
    let plan = dialogue_text_contrast_plan(options.contrast, layout.text_box);
    if let (Some(backing), Some(color)) = (plan.backing, plan.backing_color) {
        draw_box(renderer, backing, color, None)?;
    }
    draw_box(
        renderer,
        layout.text_box,
        UI_BOX_FILL,
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    let text_rect = inset(layout.text_box, 3.0);
    let text_style = TextStyle::right().with_color(UI_TEXT_NORMAL);
    if !plan.outline_offsets.is_empty() {
        let shadow_style = text_style.with_color(Color::BLACK);
        for (dx, dy) in &plan.outline_offsets {
            let shadow_rect = Rect::new(
                text_rect.x + dx,
                text_rect.y + dy,
                text_rect.width,
                text_rect.height,
            );
            draw_role_text(
                renderer,
                assets,
                FontRole::MainMenu,
                screen_width,
                &text,
                shadow_rect,
                &shadow_style,
            )?;
        }
    }
    draw_role_text(
        renderer,
        assets,
        FontRole::MainMenu,
        screen_width,
        &text,
        text_rect,
        &text_style,
    )?;

    let font = assets.fonts.role(FontRole::MainMenu, screen_width);
    for (index, key) in view.choices.iter().enumerate() {
        let row = layout.choice_row(index);
        let choice = assets.localizer.resolve(key);
        let style = TextStyle::left().with_color(UI_TEXT_NORMAL);
        let box_width = match font {
            Some(font) => {
                let metrics = measure_text(font, &choice, &style, Some((row.width - 8.0).max(1.0)));
                (metrics.width + 8.0).min(row.width).max(24.0)
            }
            None => 160.0f32.min(row.width),
        };
        let box_rect = Rect::new(row.x, row.y, box_width, row.height);
        let hovered = view.hovered_choice == Some(index);
        draw_box(
            renderer,
            box_rect,
            if hovered {
                Color::rgba(64, 50, 22, 235)
            } else {
                UI_BOX_FILL
            },
            Some(if hovered {
                UI_TEXT_SELECTED
            } else {
                UI_PLACEHOLDER_BORDER
            }),
        )?;
        // Keep the full row height for text: `magc` has a 19 px line box and
        // the 20 px row leaves no room for vertical padding.
        let text_rect = Rect::new(
            box_rect.x + 3.0,
            box_rect.y,
            (box_rect.width - 6.0).max(0.0),
            box_rect.height,
        );
        draw_role_text(
            renderer,
            assets,
            FontRole::MainMenu,
            screen_width,
            &choice,
            text_rect,
            &style,
        )?;
    }
    Ok(())
}

/// Convenience wrapper: draw a main-menu frame into a fresh headless renderer
/// frame and return the RGBA frame. The caller still owns frame lifecycle
/// elsewhere; this helper opens and closes one frame.
pub fn render_main_menu_frame(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    state: &MainMenuState,
) -> Result<crate::renderer::RgbaFrame, TextError> {
    renderer.begin_frame().map_err(renderer_error)?;
    renderer
        .clear(Color::rgb(8, 8, 12))
        .map_err(renderer_error)?;
    draw_main_menu_screen(renderer, assets, state)?;
    renderer.end_frame().map_err(renderer_error)
}

/// Convenience wrapper: draw one HUD frame and return it.
pub fn render_hud_frame(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &HudView,
) -> Result<crate::renderer::RgbaFrame, TextError> {
    renderer.begin_frame().map_err(renderer_error)?;
    renderer
        .clear(Color::rgb(12, 14, 20))
        .map_err(renderer_error)?;
    draw_hud_screen(renderer, assets, view)?;
    renderer.end_frame().map_err(renderer_error)
}

/// Convenience wrapper: draw one dialogue frame and return it.
pub fn render_dialogue_frame(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &DialogueView,
) -> Result<crate::renderer::RgbaFrame, TextError> {
    renderer.begin_frame().map_err(renderer_error)?;
    renderer
        .clear(Color::rgb(12, 14, 20))
        .map_err(renderer_error)?;
    draw_dialogue_screen(renderer, assets, view)?;
    renderer.end_frame().map_err(renderer_error)
}

/// Normalize a layout alignment helper for callers building their own text.
pub fn align_style(align: TextAlign) -> TextStyle {
    TextStyle::left().with_align(align)
}
