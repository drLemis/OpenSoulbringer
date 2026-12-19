//! Headless UI rendering helpers for the main menu, HUD, and dialogue view.
//!
//! The helpers draw through [`crate::renderer::Renderer`] in 640 x 480 canvas
//! coordinates. Loaded `.b16` pages and font-page atlases are used where they
//! are present; missing optional art falls back to documented placeholder
//! rectangles and labels.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::SubtitleContrast;
use crate::data::b16::{Pixel16, RawPage};
use crate::dialogue::DialogueHistoryEntry;
use crate::renderer::{Color, Quad, Rect, Renderer, TextureId, UvRect};

use super::TextError;
use super::fnt::{Font, FontRole, FontSet};
use super::layout::{TextAlign, TextStyle, draw_layout_with_options, layout_text, measure_text};
use super::localize::Localizer;
use super::page::{FontAtlas, GlyphPage, GlyphPages, QUAD_PIXEL_BIAS, find_file_case_insensitive};
use super::screens::choose_text_role;
use super::ui::{DialogueLayout, HudFill, HudTile, MainMenuState, UI_LAYOUT};

/// Width of the pre-composed main-menu background texture.
pub const MAIN_MENU_BACKGROUND_WIDTH: u32 = 640;
/// Height of the pre-composed main-menu background texture.
pub const MAIN_MENU_BACKGROUND_HEIGHT: u32 = 480;
/// Fractional canvas boundaries of the three tile columns.
const MENU_COLUMN_LEFT: [f32; 3] = [0.0, 640.0 / 3.0, 1280.0 / 3.0];
/// Canvas boundaries of the two tile rows.
const MENU_ROW_TOP: [f32; 2] = [0.0, 240.0];
/// Measured source texels per destination pixel for the six menu tiles.
const MENU_TILE_SCALE_X: f32 = 1.1972;
/// Measured vertical source texels per destination pixel for the menu tiles.
const MENU_TILE_SCALE_Y: f32 = 1.0625;

/// Font-page and optional UI page materials for the main-menu tiles.
pub const MENU_TILE_PAGES: [(u32, &str); 6] = [
    (0x66, "fetlu.b16"),
    (0x67, "fetmu.b16"),
    (0x68, "fetru.b16"),
    (0x69, "feblu.b16"),
    (0x6A, "febmu.b16"),
    (0x6B, "febru.b16"),
];

/// Tile pages for the original full-screen trade/shop background.
pub const TRADE_TILE_PAGES: [(u32, &str); 6] = [
    (0x66, "trdtlu.b16"),
    (0x67, "trdtmu.b16"),
    (0x68, "trdtru.b16"),
    (0x69, "trdblu.b16"),
    (0x6A, "trdbmu.b16"),
    (0x6B, "trdbru.b16"),
];

/// Tile pages for the original full-screen journal background.
pub const JOURNAL_TILE_PAGES: [(u32, &str); 6] = [
    (0x66, "qsttlu.b16"),
    (0x67, "qsttmu.b16"),
    (0x68, "qsttru.b16"),
    (0x69, "qstblu.b16"),
    (0x6A, "qstbmu.b16"),
    (0x6B, "qstbru.b16"),
];

/// Tile pages for the original full-screen spell screen background.
///
/// Unlike the main-menu, trade, and journal tiles, these are 256 x 256 8-bit
/// palette `.bin` pages decoded through the loaded palette.
pub const SPELL_TILE_PAGES: [(u32, &str); 6] = [
    (0x66, "speltlu.bin"),
    (0x67, "speltmu.bin"),
    (0x68, "speltru.bin"),
    (0x69, "spelblu.bin"),
    (0x6A, "spelbmu.bin"),
    (0x6B, "spelbru.bin"),
];

/// Optional 256 x 256 8-bit palette sprite sheet for spell examination.
pub const SPELLEX_PAGE_FILE: &str = "SPELLEX.BIN";

/// Full-screen tile background that can be composed lazily on first use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TileBackground {
    /// Journal screen background from the six `qst` `.b16` tile pages.
    Journal,
    /// Spell screen background from the six `spel` palette `.bin` tile pages.
    Spell,
}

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

/// Opt-in readability options applied to text/UI drawing.
///
/// The default (`scale = 1.0`, `contrast = false`) is the original draw path
/// and produces byte-identical frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRenderOptions {
    /// Global UI text scale in `1.0..=2.0`.
    pub scale: f32,
    /// Draw dark outline/shadow contrast treatment and related tints.
    pub contrast: bool,
}

impl Default for TextRenderOptions {
    fn default() -> Self {
        Self {
            scale: 1.0,
            contrast: false,
        }
    }
}

impl TextRenderOptions {
    /// Build normalized options from a scale and contrast flag.
    pub fn new(scale: f32, contrast: bool) -> Self {
        Self { scale, contrast }.normalized()
    }

    /// Clamp the scale to the supported range and reject non-finite values.
    pub fn normalized(self) -> Self {
        let scale = if self.scale.is_finite() {
            self.scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        Self {
            scale,
            contrast: self.contrast,
        }
    }

    /// True when every option matches the original draw path.
    pub fn is_default(&self) -> bool {
        self.scale == 1.0 && !self.contrast
    }

    /// Replace the text scale.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self.normalized()
    }

    /// Replace the contrast flag.
    pub fn with_contrast(mut self, contrast: bool) -> Self {
        self.contrast = contrast;
        self
    }
}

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
    /// Pre-composed 640 x 480 main-menu background when the six menu tiles
    /// are present. It emulates the original 16-bit RGB565 output and
    /// vertex-anchored texel mapping of the full-screen tile quads.
    pub main_menu_background: Option<TextureId>,
    /// Pre-composed 640 x 480 trade/shop background when the six `trd` tiles
    /// are present. `None` leaves the shop screen on its clean fallback.
    pub trade_background: Option<TextureId>,
    /// Localized strings from optional `e_panel.uni` and `Stage1.uni`.
    pub localizer: Localizer,
    /// Game `data` directory containing `ports/` for dialogue portraits.
    data_dir: PathBuf,
    /// Uploaded portrait page textures keyed by lowercased file name.
    /// `None` records a missing optional portrait so each frame does not
    /// retry the file lookup.
    portrait_cache: RefCell<BTreeMap<String, Option<TextureId>>>,
    /// Lazy 640 x 480 tile backgrounds keyed by screen. `None` records a
    /// missing tile-set so each frame does not retry the file lookup.
    tile_background_cache: RefCell<BTreeMap<TileBackground, Option<TextureId>>>,
    /// Lazy 256 x 256 optional `SPELLEX.BIN` sheet. Outer `Some` records a
    /// completed lookup; inner `None` records a missing or malformed file.
    spell_examine_cache: RefCell<Option<Option<TextureId>>>,
    /// Opt-in readability options configured for this asset set.
    text_options: TextRenderOptions,
}

impl TextUiAssets {
    /// Load fonts, font pages, localization, and existing menu/HUD `.b16`
    /// pages from a game `data` directory. Missing optional art files are
    /// skipped so synthetic directories can render placeholders.
    pub fn load(renderer: &mut Renderer, data_dir: &Path) -> Result<Self, TextError> {
        Self::load_with_options(renderer, data_dir, TextRenderOptions::default())
    }

    /// Load UI assets with explicit opt-in text scale/contrast options.
    /// Defaults through [`Self::load`] keep the original metrics and pixels.
    pub fn load_with_options(
        renderer: &mut Renderer,
        data_dir: &Path,
        options: TextRenderOptions,
    ) -> Result<Self, TextError> {
        let options = options.normalized();
        let mut fonts = FontSet::load_dir(data_dir)?;
        fonts.apply_text_scale(options.scale);
        let pages = GlyphPages::load(data_dir)?;
        let localizer = load_optional_localizer(data_dir)?;
        let menu_background = compose_tiled_background(data_dir, &MENU_TILE_PAGES)?;
        let trade_background_rgba = compose_tiled_background(data_dir, &TRADE_TILE_PAGES)?;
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
        let main_menu_background = match menu_background {
            Some(rgba) => match renderer.create_texture_rgba(
                MAIN_MENU_BACKGROUND_WIDTH,
                MAIN_MENU_BACKGROUND_HEIGHT,
                &rgba,
            ) {
                Ok(texture) => Some(texture),
                Err(err) => {
                    for texture in textures.values().copied() {
                        let _ = renderer.release_texture(texture);
                    }
                    atlas.release(renderer);
                    return Err(renderer_error(err));
                }
            },
            None => None,
        };
        let trade_background = match trade_background_rgba {
            Some(rgba) => match renderer.create_texture_rgba(
                MAIN_MENU_BACKGROUND_WIDTH,
                MAIN_MENU_BACKGROUND_HEIGHT,
                &rgba,
            ) {
                Ok(texture) => Some(texture),
                Err(err) => {
                    if let Some(texture) = main_menu_background {
                        let _ = renderer.release_texture(texture);
                    }
                    for texture in textures.values().copied() {
                        let _ = renderer.release_texture(texture);
                    }
                    atlas.release(renderer);
                    return Err(renderer_error(err));
                }
            },
            None => None,
        };
        Ok(Self {
            fonts,
            atlas,
            pages,
            textures,
            main_menu_background,
            trade_background,
            localizer,
            data_dir: data_dir.to_path_buf(),
            portrait_cache: RefCell::new(BTreeMap::new()),
            tile_background_cache: RefCell::new(BTreeMap::new()),
            spell_examine_cache: RefCell::new(None),
            text_options: options,
        })
    }

    /// Configured opt-in text readability options.
    pub fn text_options(&self) -> TextRenderOptions {
        self.text_options
    }

    /// Configured global UI text scale (`1.0` by default).
    pub fn text_scale(&self) -> f32 {
        self.text_options.scale
    }

    /// True when the opt-in contrast treatment is enabled.
    pub fn text_contrast(&self) -> bool {
        self.text_options.contrast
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
            atlas,
            textures,
            main_menu_background,
            trade_background,
            portrait_cache,
            tile_background_cache,
            spell_examine_cache,
            ..
        } = self;
        atlas.release(renderer);
        if let Some(texture) = main_menu_background {
            let _ = renderer.release_texture(texture);
        }
        if let Some(texture) = trade_background {
            let _ = renderer.release_texture(texture);
        }
        for texture in textures.values().copied() {
            let _ = renderer.release_texture(texture);
        }
        for texture in portrait_cache.into_inner().into_values().flatten() {
            let _ = renderer.release_texture(texture);
        }
        for texture in tile_background_cache.into_inner().into_values().flatten() {
            let _ = renderer.release_texture(texture);
        }
        if let Some(Some(texture)) = spell_examine_cache.into_inner() {
            let _ = renderer.release_texture(texture);
        }
    }

    /// Resolve and upload a dialogue portrait from `data/ports/` (cached by
    /// case-insensitive file name). Returns `None` when the requested file is
    /// absent or malformed so the dialogue view keeps its placeholder box.
    pub fn portrait_texture(
        &self,
        renderer: &mut Renderer,
        file: Option<&str>,
    ) -> Option<TextureId> {
        let file = file?.trim();
        if file.is_empty() {
            return None;
        }
        let key = file.to_ascii_lowercase();
        if let Some(cached) = self.portrait_cache.borrow().get(&key) {
            return *cached;
        }
        let texture = self.load_portrait_texture(renderer, file);
        self.portrait_cache.borrow_mut().insert(key, texture);
        texture
    }

    fn load_portrait_texture(&self, renderer: &mut Renderer, file: &str) -> Option<TextureId> {
        let file_name = Path::new(file).file_name()?.to_str()?;
        let ports_dir = self.data_dir.join("ports");
        let path = find_file_case_insensitive(&ports_dir, file_name).ok()?;
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("b16"))
        {
            let bytes = fs::read(&path).ok()?;
            return renderer.create_texture_b16_page(&bytes).ok();
        }
        self.upload_palette_page(renderer, &path).ok()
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

    /// Lazily compose and upload a 640 x 480 background from the original
    /// journal (`qst` `.b16`) or spell (`spel` palette `.bin`) tile pages.
    ///
    /// Returns `Some` once all six pages exist and decode, or `None` when any
    /// page is absent. Hits and misses are cached; decode and renderer errors
    /// propagate to the caller without populating the cache.
    pub fn tile_background(
        &self,
        renderer: &mut Renderer,
        background: TileBackground,
    ) -> Result<Option<TextureId>, TextError> {
        if let Some(cached) = self.tile_background_cache.borrow().get(&background) {
            return Ok(*cached);
        }
        let texture = self.load_tile_background(renderer, background)?;
        self.tile_background_cache
            .borrow_mut()
            .insert(background, texture);
        Ok(texture)
    }

    fn load_tile_background(
        &self,
        renderer: &mut Renderer,
        background: TileBackground,
    ) -> Result<Option<TextureId>, TextError> {
        let rgba = match background {
            TileBackground::Journal => {
                compose_tiled_background(&self.data_dir, &JOURNAL_TILE_PAGES)?
            }
            TileBackground::Spell => {
                compose_palette_tiled_background(&self.data_dir, &SPELL_TILE_PAGES, self.palette())?
            }
        };
        let Some(rgba) = rgba else {
            return Ok(None);
        };
        renderer
            .create_texture_rgba(
                MAIN_MENU_BACKGROUND_WIDTH,
                MAIN_MENU_BACKGROUND_HEIGHT,
                &rgba,
            )
            .map(Some)
            .map_err(renderer_error)
    }

    /// Lazily load and upload the optional 256 x 256 `SPELLEX.BIN` spell
    /// examine sprite sheet through the loaded palette.
    ///
    /// Returns `None` when the file is absent or malformed. The result,
    /// including a miss, is cached until [`Self::release`].
    pub fn spell_examine_sheet(&self, renderer: &mut Renderer) -> Option<TextureId> {
        if let Some(cached) = *self.spell_examine_cache.borrow() {
            return cached;
        }
        let texture = (|| {
            let path = find_file_case_insensitive(&self.data_dir, SPELLEX_PAGE_FILE).ok()?;
            self.upload_palette_page(renderer, &path).ok()
        })();
        *self.spell_examine_cache.borrow_mut() = Some(texture);
        texture
    }
}

fn load_optional_localizer(data_dir: &Path) -> Result<Localizer, TextError> {
    let mut localizer = Localizer::new();
    let lang_dir = data_dir.join("lang").join("english");
    if lang_dir.is_dir() {
        for candidate in [
            "e_panel.uni",
            "e_stage1.uni",
            "stage1.uni",
            "e_obj.uni",
            "e_objact.uni",
            "e_qltext.uni",
        ] {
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

/// Compose a 640 x 480 full-screen background from six 256 x 256 tile pages
/// with the measured vertex-anchored nearest sampling of the original
/// screen-space tile quads and RGB565 green-channel quantization. Returns
/// `None` when any of the six tile pages is absent so synthetic fixtures keep
/// their placeholder path.
fn compose_tiled_background(
    data_dir: &Path,
    tile_pages: &[(u32, &str)],
) -> Result<Option<Vec<u8>>, TextError> {
    compose_tiled_background_with(data_dir, tile_pages, |path, file_name| {
        let bytes =
            fs::read(path).map_err(|err| TextError::io(path, format!("read failed: {err}")))?;
        let page = RawPage::from_bytes(&bytes)
            .map_err(|message| TextError::MalformedPage(format!("{file_name}: {message}")))?;
        Ok(page
            .pixels
            .iter()
            .map(|&pixel| b16_tile_pixel(pixel))
            .collect())
    })
}

/// Compose a 640 x 480 full-screen background from six 256 x 256 8-bit
/// palette tile pages through `palette`, using the same sampling and RGB565
/// quantization as [`compose_tiled_background`]. Palette index 0 becomes
/// opaque black like the transparent `.b16` tile path.
fn compose_palette_tiled_background(
    data_dir: &Path,
    tile_pages: &[(u32, &str)],
    palette: &super::page::Palette,
) -> Result<Option<Vec<u8>>, TextError> {
    compose_tiled_background_with(data_dir, tile_pages, |path, file_name| {
        let bytes =
            fs::read(path).map_err(|err| TextError::io(path, format!("read failed: {err}")))?;
        let page = GlyphPage::decode(0x4E, &bytes, palette).map_err(|err| match err {
            TextError::MalformedPage(message) => {
                TextError::MalformedPage(format!("{file_name}: {message}"))
            }
            other => other,
        })?;
        Ok(page
            .indices()
            .iter()
            .map(|&index| palette_tile_pixel(palette, index))
            .collect())
    })
}

fn compose_tiled_background_with(
    data_dir: &Path,
    tile_pages: &[(u32, &str)],
    decode_page: impl Fn(&Path, &str) -> Result<Vec<[u8; 4]>, TextError>,
) -> Result<Option<Vec<u8>>, TextError> {
    debug_assert_eq!(tile_pages.len(), 6);
    let mut pages = Vec::with_capacity(tile_pages.len());
    for &(_material, file_name) in tile_pages {
        let path = match find_file_case_insensitive(data_dir, file_name) {
            Ok(path) => path,
            Err(_) => return Ok(None),
        };
        let pixels = decode_page(&path, file_name)?;
        debug_assert_eq!(pixels.len(), 256 * 256);
        pages.push(pixels);
    }
    let mut rgba =
        vec![0u8; (MAIN_MENU_BACKGROUND_WIDTH * MAIN_MENU_BACKGROUND_HEIGHT * 4) as usize];
    for y in 0..MAIN_MENU_BACKGROUND_HEIGHT {
        let row = usize::from((y as f32) >= MENU_ROW_TOP[1]);
        let ly = y as f32 - MENU_ROW_TOP[row];
        let v = ((ly * MENU_TILE_SCALE_Y).floor() as i32).clamp(0, 255) as usize;
        for x in 0..MAIN_MENU_BACKGROUND_WIDTH {
            let xf = x as f32;
            let col = if xf < MENU_COLUMN_LEFT[1] {
                0
            } else if xf < MENU_COLUMN_LEFT[2] {
                1
            } else {
                2
            };
            let lx = xf - MENU_COLUMN_LEFT[col];
            let u = ((lx * MENU_TILE_SCALE_X).floor() as i32).clamp(0, 255) as usize;
            let pixel = pages[row * 3 + col][v * 256 + u];
            let offset = ((y * MAIN_MENU_BACKGROUND_WIDTH + x) * 4) as usize;
            rgba[offset..offset + 4].copy_from_slice(&pixel);
        }
    }
    Ok(Some(rgba))
}

fn b16_tile_pixel(pixel: Pixel16) -> [u8; 4] {
    if pixel.alpha_bit() == 0 {
        return [0, 0, 0, 255];
    }
    // Source-page texels are expanded to 8-bit, pass through the
    // measured 8-bit scaling stage (factor 256/255 with rounding, as
    // from the original 0x80 diffuse modulate-2x path), and then are
    // quantized to the RGB565 output surface with truncation before
    // the screenshot bit-replication expansion. This reproduces the
    // +1-step bright-channel variants seen in the original capture.
    let expand5 = |v: u8| ((v << 3) | (v >> 2)) as u32;
    let expand6 = |v: u8| ((v << 2) | (v >> 4)) as u32;
    let g5 = pixel.g5();
    let g6_src = ((g5 << 1) | (g5 >> 4)) as u8;
    let r8 = scale8(expand5(pixel.r5())) as u8;
    let g8 = scale8(expand6(g6_src)) as u8;
    let b8 = scale8(expand5(pixel.b5())) as u8;
    let [r, g, b] = rgb565_quantized(r8, g8, b8);
    [r, g, b, 255]
}

fn palette_tile_pixel(palette: &super::page::Palette, index: u8) -> [u8; 4] {
    if index == 0 {
        return [0, 0, 0, 255];
    }
    let [r, g, b] = palette.rgb(index);
    let r8 = scale8(u32::from(r)) as u8;
    let g8 = scale8(u32::from(g)) as u8;
    let b8 = scale8(u32::from(b)) as u8;
    let [r, g, b] = rgb565_quantized(r8, g8, b8);
    [r, g, b, 255]
}

fn scale8(v: u32) -> u32 {
    ((v * 256 + 127) / 255).min(255)
}

fn rgb565_quantized(r8: u8, g8: u8, b8: u8) -> [u8; 3] {
    let r5_out = r8 >> 3;
    let g6_out = g8 >> 2;
    let b5_out = b8 >> 3;
    [
        (r5_out << 3) | (r5_out >> 2),
        (g6_out << 2) | (g6_out >> 4),
        (b5_out << 3) | (b5_out >> 2),
    ]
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

fn vcenter_rect(area: Rect, line_height: f32) -> Rect {
    let height = line_height.max(1.0);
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
    draw_layout_with_options(renderer, &assets.atlas, &layout, assets.text_contrast())
        .map_err(renderer_error)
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
    let text_rect = vcenter_rect(area, font.scaled_line_height());
    let style = TextStyle::centered().with_color(color);
    let layout = layout_text(font, text, text_rect, &style);
    draw_layout_with_options(renderer, &assets.atlas, &layout, assets.text_contrast())
        .map_err(renderer_error)
}

/// Draw the six main-menu background tiles into their 213.33 x 240 cells.
fn draw_main_menu_tiles(renderer: &mut Renderer, assets: &TextUiAssets) -> Result<(), TextError> {
    if let Some(texture) = assets.main_menu_background {
        let quad = Quad::textured(texture, Rect::new(0.0, 0.0, 640.0, 480.0)).with_uv(UvRect::FULL);
        renderer.draw_ui_quad(&quad).map_err(renderer_error)?;
        return Ok(());
    }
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

/// Convert one palette texel to the original 16-bit RGB565 output colour
/// expanded to 8-bit with bit replication.
fn menu_glyph_color(palette: &super::page::Palette, index: u8) -> Color {
    let [r, g, b] = palette.rgb(index);
    let r5 = ((r as u16 + 4) >> 3).min(31) as u8;
    let g6 = ((g as u16 + 2) >> 2).min(63) as u8;
    let b5 = ((b as u16 + 4) >> 3).min(31) as u8;
    Color::rgb(
        (r5 << 3) | (r5 >> 2),
        (g6 << 2) | (g6 >> 4),
        (b5 << 3) | (b5 >> 2),
    )
}

/// Draw a laid-out main-menu glyph run the way the original 16-bit path
/// rasterizes glyph quads: each glyph covers `width + 1` by `height + 1`
/// destination pixels with first/last source texel centres aligned, and
/// palette colours pass through RGB565 quantization.
fn draw_menu_glyphs(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    font: &super::fnt::Font,
    layout: &super::layout::TextLayout,
) -> Result<(), TextError> {
    let palette = assets.pages.palette();
    let scale = font.scale();
    for glyph in &layout.glyphs {
        let Some(record) = font.glyph(glyph.glyph_code) else {
            continue;
        };
        if record.is_blank() || record.width <= 0 || record.height <= 0 {
            continue;
        }
        let Some(page) = assets.pages.page(record.material as u32) else {
            continue;
        };
        let pen_x = glyph.dest.x + QUAD_PIXEL_BIAS;
        let glyph_y0 = glyph.dest.y + QUAD_PIXEL_BIAS;
        let gx = (pen_x + 0.5).floor() as i32;
        let gy = glyph_y0.floor() as i32 - 1;
        let width = (record.width as f32 * scale).round().max(1.0) as i64;
        let height = (record.height as f32 * scale).round().max(1.0) as i64;
        let src_w = i64::from(record.width);
        let src_h = i64::from(record.height);
        for ky in 0..=height {
            let sy = if src_h > 1 {
                (((ky * (src_h - 1) + height / 2) / height).clamp(0, src_h - 1)) as i32
            } else {
                0
            };
            let v = record.v + sy;
            if !(0..256).contains(&v) {
                continue;
            }
            for kx in 0..=width {
                let sx = if src_w > 1 {
                    (((kx * (src_w - 1) + width / 2) / width).clamp(0, src_w - 1)) as i32
                } else {
                    0
                };
                let u = record.u + sx;
                if !(0..256).contains(&u) {
                    continue;
                }
                let index = page.indices()[(v as usize) * 256 + u as usize];
                if index == 0 {
                    continue;
                }
                let color = menu_glyph_color(palette, index);
                renderer
                    .draw_ui_rect(
                        Rect::new((gx + kx as i32) as f32, (gy + ky as i32) as f32, 1.0, 1.0),
                        color,
                    )
                    .map_err(renderer_error)?;
            }
        }
    }
    Ok(())
}

/// Compute the scaled main-menu copyright rectangle. The height uses the
/// actual wrapped content height `(lines - 1) * line_step + line_height` so
/// every wrapped line fits. At scale `1.0` the original layout rectangle is
/// returned unchanged.
pub fn main_menu_copyright_rect(font: &Font, text: &str, scale: f32) -> Rect {
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 2.0)
    } else {
        1.0
    };
    if scale == 1.0 {
        return UI_LAYOUT.main_menu.copyright;
    }
    let max_width = 600.0f32;
    let metrics = measure_text(font, text, &TextStyle::right(), Some(max_width));
    let line_h = font.scaled_line_height();
    let line_count = metrics.line_count.max(1) as f32;
    let height = if line_count <= 1.0 {
        line_h
    } else {
        (line_count - 1.0) * metrics.scaled_line_step + line_h
    };
    let bottom = 478.0f32;
    Rect::new(20.0, (bottom - height).max(0.0), max_width, height)
}

/// Draw the main menu: tile background, five localized button labels with
/// selected/hovered highlights, copyright line, and the Quit confirmation
/// prompt when open.
pub fn draw_main_menu_screen(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    state: &MainMenuState,
) -> Result<(), TextError> {
    draw_main_menu_tiles(renderer, assets)?;
    let menu_layout = UI_LAYOUT.main_menu;
    let screen_width = 640u32;
    let scale = assets.text_scale();
    if let Some(font) = assets.fonts.role(FontRole::MainMenu, screen_width) {
        let contrast = assets.text_contrast();
        for item in menu_layout.items() {
            let selected = state.selected_index() == Some(item.index);
            let hovered = state.hovered_index() == Some(item.index);
            if selected || hovered {
                draw_box(
                    renderer,
                    item.rect,
                    if selected {
                        Color::rgba(86, 70, 28, 220)
                    } else {
                        Color::rgba(52, 44, 30, 190)
                    },
                    Some(if selected {
                        UI_TEXT_SELECTED
                    } else {
                        UI_PLACEHOLDER_BORDER
                    }),
                )?;
            } else if contrast {
                draw_box(renderer, item.rect, Color::rgba(8, 8, 12, 176), None)?;
            }
            let text = assets.localizer.resolve(item.key);
            let style = TextStyle::centered();
            let role = if scale == 1.0 {
                FontRole::MainMenu
            } else {
                choose_text_role(
                    assets,
                    FontRole::MainMenu,
                    FontRole::Interface,
                    &text,
                    item.rect,
                    &style,
                )
            };
            let item_font = assets.fonts.role(role, screen_width).unwrap_or(font);
            let text_rect = vcenter_rect(item.rect, item_font.scaled_line_height());
            let text_layout = layout_text(item_font, &text, text_rect, &style);
            draw_menu_glyphs(renderer, assets, item_font, &text_layout)?;
        }
        let copyright = assets.localizer.resolve("e_pancop");
        let copyright_rect = main_menu_copyright_rect(font, &copyright, scale);
        if contrast {
            draw_box(renderer, copyright_rect, Color::rgba(8, 8, 12, 150), None)?;
        }
        let copyright_layout = layout_text(font, &copyright, copyright_rect, &TextStyle::right());
        draw_menu_glyphs(renderer, assets, font, &copyright_layout)?;
    }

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
        if scale == 1.0 {
            draw_centered_role_text(
                renderer,
                assets,
                FontRole::MainMenu,
                screen_width,
                &prompt,
                menu_layout.quit_prompt,
                UI_TEXT_NORMAL,
            )?;
        } else {
            let prompt_rect = Rect::new(
                panel.x + 8.0,
                panel.y + 8.0,
                panel.width - 16.0,
                (menu_layout.quit_yes.y - 4.0 - (panel.y + 8.0)).max(20.0),
            );
            let prompt_style = TextStyle::centered().with_color(UI_TEXT_NORMAL);
            let role = choose_text_role(
                assets,
                FontRole::MainMenu,
                FontRole::Interface,
                &prompt,
                prompt_rect,
                &prompt_style,
            );
            draw_role_text(
                renderer,
                assets,
                role,
                screen_width,
                &prompt,
                prompt_rect,
                &prompt_style,
            )?;
        }
        let yes_selected = state.quit_confirm_yes_selected();
        for (rect, key, selected) in [
            (menu_layout.quit_yes, "e_optlso", yes_selected),
            (menu_layout.quit_no, "e_optlsn", !yes_selected),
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
            let color = if selected {
                UI_TEXT_SELECTED
            } else {
                UI_TEXT_NORMAL
            };
            if scale == 1.0 {
                draw_centered_role_text(
                    renderer,
                    assets,
                    FontRole::MainMenu,
                    screen_width,
                    &label,
                    rect,
                    color,
                )?;
            } else {
                let style = TextStyle::centered().with_color(color);
                let role = choose_text_role(
                    assets,
                    FontRole::MainMenu,
                    FontRole::Interface,
                    &label,
                    rect,
                    &style,
                );
                draw_role_text(renderer, assets, role, screen_width, &label, rect, &style)?;
            }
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

/// Compute wrapped message box and text rectangles for the scaled HUD/message
/// overlays. The box grows with wrapped metrics inside the requested width and
/// keeps its bottom edge at `bottom`, so multi-line messages stay visible.
pub fn scaled_hud_message_box_rects(
    assets: &TextUiAssets,
    message: &str,
    box_width: f32,
    bottom: f32,
) -> (Rect, Rect) {
    let style = TextStyle::centered().with_color(UI_TEXT_NORMAL);
    let text_width = (box_width - 8.0).max(1.0);
    let metrics = assets
        .fonts
        .role(FontRole::Tooltip, 640)
        .map(|font| measure_text(font, message, &style, Some(text_width)))
        .map(|metrics| metrics.height)
        .unwrap_or(17.0 * assets.text_scale());
    let height = (metrics + 8.0).max(22.0);
    let box_rect = Rect::new(
        (640.0 - box_width) * 0.5,
        bottom - height,
        box_width,
        height,
    );
    let text_rect = Rect::new(
        box_rect.x + 4.0,
        box_rect.y + 4.0,
        (box_rect.width - 8.0).max(0.0),
        (box_rect.height - 8.0).max(0.0),
    );
    (box_rect, text_rect)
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
        let scale = assets.text_scale();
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
        let (box_rect, text_rect) = if scale == 1.0 {
            let rect = Rect::new((640.0 - box_width) * 0.5, 390.0, box_width, 22.0);
            (rect, inset(rect, 2.0))
        } else {
            scaled_hud_message_box_rects(assets, message, box_width, 412.0)
        };
        draw_box(renderer, box_rect, UI_BOX_FILL, Some(UI_PLACEHOLDER_BORDER))?;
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

/// Scaled geometry for the dialogue history overlay.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogueLogLayout {
    /// Title rectangle inside the panel.
    pub title_rect: Rect,
    /// First visible history row top edge.
    pub body_top: f32,
    /// History row vertical step.
    pub row_step: f32,
    /// History row line height.
    pub line_height: f32,
    /// Number of history rows that fit in the panel.
    pub visible_rows: usize,
}

/// Compute the dialogue log layout for a text scale. At scale `1.0` this
/// matches the original fixed 12-row overlay geometry.
pub fn dialogue_log_layout(scale: f32) -> DialogueLogLayout {
    let panel = Rect::new(24.0, 24.0, 592.0, 340.0);
    let scale = if scale.is_finite() {
        scale.clamp(1.0, 2.0)
    } else {
        1.0
    };
    if scale == 1.0 {
        return DialogueLogLayout {
            title_rect: Rect::new(panel.x + 8.0, panel.y + 6.0, panel.width - 16.0, 20.0),
            body_top: panel.y + 30.0,
            row_step: 19.0,
            line_height: 19.0,
            visible_rows: DIALOGUE_LOG_VISIBLE_ROWS,
        };
    }
    let title_lh = 19.0 * scale;
    let line_lh = 10.0 * scale;
    let row_step = line_lh + 2.0;
    let title_rect = Rect::new(panel.x + 8.0, panel.y + 6.0, panel.width - 16.0, title_lh);
    let body_top = title_rect.bottom() + 4.0;
    let capacity = (((panel.bottom() - 8.0 - body_top) / row_step).floor() as usize)
        .clamp(1, DIALOGUE_LOG_VISIBLE_ROWS);
    DialogueLogLayout {
        title_rect,
        body_top,
        row_step,
        line_height: line_lh,
        visible_rows: capacity,
    }
}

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
    if assets.text_scale() == 1.0 {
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
        return Ok(());
    }

    let layout = dialogue_log_layout(assets.text_scale());
    draw_role_text(
        renderer,
        assets,
        FontRole::MainMenu,
        640,
        "Dialogue Log",
        layout.title_rect,
        &TextStyle::left().with_color(UI_TEXT_SELECTED),
    )?;
    let lines = dialogue_log_lines(entries, layout.visible_rows);
    if lines.is_empty() {
        draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            "(no dialogue yet)",
            Rect::new(
                panel.x + 8.0,
                layout.body_top,
                panel.width - 16.0,
                layout.line_height,
            ),
            &TextStyle::left().with_color(UI_TEXT_NORMAL),
        )?;
        return Ok(());
    }
    for (index, line) in lines.iter().enumerate() {
        let rect = Rect::new(
            panel.x + 8.0,
            layout.body_top + index as f32 * layout.row_step,
            panel.width - 16.0,
            layout.line_height,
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

/// Measured rectangles for one dialogue screen frame.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogueScreenRects {
    /// Dialogue box rectangle sized to the wrapped text.
    pub text_box: Rect,
    /// Text layout rectangle inset from [`Self::text_box`].
    pub text_rect: Rect,
    /// One box rectangle per choice row, stacked below the dialogue box.
    pub choice_rects: Vec<Rect>,
}

/// Compute the dialogue box, text rect, and per-choice row rectangles for
/// `view` using the loaded font metrics. Wrapped lines never shrink the box
/// below the reference one-line box, and long lines/choices grow the box
/// instead of clipping content.
pub fn dialogue_screen_rects(assets: &TextUiAssets, view: &DialogueView) -> DialogueScreenRects {
    let layout = UI_LAYOUT.dialogue;
    let screen_width = 640u32;
    let text = assets.localizer.resolve(&view.text);
    let choices: Vec<String> = view
        .choices
        .iter()
        .map(|key| assets.localizer.resolve(key).into_owned())
        .collect();
    let font = assets.fonts.role(FontRole::MainMenu, screen_width);
    let text_style = TextStyle::right().with_color(UI_TEXT_NORMAL);
    let (text_box, text_rect) = match font {
        Some(font) => {
            let metrics = measure_text(
                font,
                &text,
                &text_style,
                Some(DialogueLayout::TEXT_WRAP_WIDTH),
            );
            let box_rect = layout.text_box_for_content(metrics.width, metrics.height);
            let text_rect = inset(box_rect, DialogueLayout::TEXT_PADDING);
            (box_rect, text_rect)
        }
        None => (layout.text_box, inset(layout.text_box, 3.0)),
    };
    let choice_rects = match font {
        Some(font) => {
            let style = TextStyle::left().with_color(UI_TEXT_NORMAL);
            let wrap_width = (layout.choice_row_width - 8.0).max(1.0);
            let mut y = layout.choice_top.max(text_box.bottom() + 1.0);
            choices
                .iter()
                .map(|choice| {
                    let metrics = measure_text(font, choice, &style, Some(wrap_width));
                    let box_width = (metrics.width + 8.0).min(layout.choice_row_width).max(24.0);
                    let box_height = (metrics.height + 1.0).max(layout.choice_row_height);
                    let rect = Rect::new(layout.choice_x, y, box_width, box_height);
                    y += box_height + (layout.choice_row_step - layout.choice_row_height);
                    rect
                })
                .collect()
        }
        None => (0..choices.len())
            .map(|index| layout.choice_row(index))
            .collect(),
    };
    DialogueScreenRects {
        text_box,
        text_rect,
        choice_rects,
    }
}

/// Draw the conversation overlay with presentation-only QoL options.
///
/// With [`DialogueRenderOptions::default`] this follows the original draw
/// sequence (letterbox bands, portrait, sized box, text, choices) and draws no
/// full-screen dimming overlay.
pub fn draw_dialogue_screen_with_options(
    renderer: &mut Renderer,
    assets: &TextUiAssets,
    view: &DialogueView,
    options: &DialogueRenderOptions,
) -> Result<(), TextError> {
    let layout = UI_LAYOUT.dialogue;
    let screen_width = 640u32;
    let rects = dialogue_screen_rects(assets, view);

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
    let plan = dialogue_text_contrast_plan(options.contrast, rects.text_box);
    if let (Some(backing), Some(color)) = (plan.backing, plan.backing_color) {
        draw_box(renderer, backing, color, None)?;
    }
    draw_box(
        renderer,
        rects.text_box,
        UI_BOX_FILL,
        Some(UI_PLACEHOLDER_BORDER),
    )?;
    let text_rect = rects.text_rect;
    let text_style = TextStyle::right().with_color(UI_TEXT_NORMAL);
    if !plan.outline_offsets.is_empty() && !assets.text_contrast() {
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

    for (index, key) in view.choices.iter().enumerate() {
        let row = rects
            .choice_rects
            .get(index)
            .copied()
            .unwrap_or_else(|| layout.choice_row(index));
        let choice = assets.localizer.resolve(key);
        let style = TextStyle::left().with_color(UI_TEXT_NORMAL);
        let box_rect = row;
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
        // the 20 px minimum row leaves no room for vertical padding.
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
