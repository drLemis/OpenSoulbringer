//! Gameplay HUD composition from the original `.b16` / `.bin` pages.
//!
//! Assets (from `docs/notes/render-parity.md` section 4 and `text-ui.md`):
//!
//! - `0x49` `data/tpage73.b16`: right column top and lower tiles.
//! - `0x4A` `data/tpage74.b16`: bottom bar thirds and orb caps.
//! - `0x4B` `data/tpage75.b16`: column dim / weapon-box selector piece.
//! - `0x4D` `data/tpage77.b16`: gauge fills (health/mana/enemy).
//! - `0x59` `data/tpage89.b16`: compass sprite overlay.
//! - `0x52` `data/tpage82.bin`: mouse cursor page (palette, index 0 clear).
//! - `0x4E..=0x51` `data/tpage78..81.bin` + `data/RPG.PAL`: label fonts via
//!   [`crate::text`].
//!
//! The reference frame state is health `1.0`, mana `1.0`, no enemy bar, no
//! message box, cyan `CUT LOW`, and yellow slot dots. HUD art is drawn as
//! full-screen textured quads in pixels; the final RGB565 quantization is done
//! by the scene composer.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, FilterMode, Quad, Rect, Renderer,
    TextureId, UvRect,
};
use crate::text::{FontAtlas, FontRole, FontSet, GlyphPages, TextStyle, draw_layout, layout_text};

use super::Render3dError;
use super::pages::{Palette, decode_b16_page_rgba};

/// HUD `.b16` pages keyed by material slot.
pub const HUD_B16_PAGES: [(u32, &str); 5] = [
    (0x49, "tpage73.b16"),
    (0x4A, "tpage74.b16"),
    (0x4B, "tpage75.b16"),
    (0x4D, "tpage77.b16"),
    (0x59, "tpage89.b16"),
];

/// One HUD background tile specification (inclusive source pixel endpoints).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudTileSpec {
    pub material: u32,
    pub uv_pixels: [f32; 4],
    /// Destination rectangle in 640x480 output pixels.
    pub dest: Rect,
}

/// Standard HUD background tiles in draw order.
pub fn standard_hud_tiles() -> Vec<HudTileSpec> {
    vec![
        HudTileSpec {
            material: 0x49,
            uv_pixels: [132.0, 0.0, 255.0, 255.0],
            dest: Rect::new(536.67, 1.0, 103.33, 240.0),
        },
        HudTileSpec {
            material: 0x49,
            uv_pixels: [0.0, 0.0, 123.0, 191.0],
            dest: Rect::new(536.67, 241.0, 103.33, 180.0),
        },
        HudTileSpec {
            material: 0x4B,
            uv_pixels: [140.0, 78.0, 172.0, 99.0],
            dest: Rect::new(543.33, 73.13, 27.50, 20.62),
        },
        HudTileSpec {
            material: 0x4A,
            uv_pixels: [0.0, 192.0, 255.0, 255.0],
            dest: Rect::new(0.0, 421.0, 213.33, 60.0),
        },
        HudTileSpec {
            material: 0x4A,
            uv_pixels: [0.0, 96.0, 255.0, 159.0],
            dest: Rect::new(213.33, 421.0, 213.34, 60.0),
        },
        HudTileSpec {
            material: 0x4A,
            uv_pixels: [0.0, 16.0, 255.0, 79.0],
            dest: Rect::new(426.67, 421.0, 213.33, 60.0),
        },
        HudTileSpec {
            material: 0x4A,
            uv_pixels: [33.0, 177.0, 93.0, 191.0],
            dest: Rect::new(27.50, 405.94, 50.83, 14.06),
        },
        HudTileSpec {
            material: 0x4A,
            uv_pixels: [161.0, 1.0, 221.0, 15.0],
            dest: Rect::new(560.83, 405.94, 50.84, 14.06),
        },
    ]
}

/// Empty-slot dot positions `[x, y]` measured from the reference frame
/// (3x2 pixel dots, RGB565 yellow `(239, 182, 0)`).
pub const SLOT_DOT_POSITIONS: [[f32; 2]; 10] = [
    [585.0, 223.0],
    [585.0, 242.0],
    [585.0, 261.0],
    [585.0, 279.0],
    [585.0, 298.0],
    [585.0, 317.0],
    [585.0, 336.0],
    [585.0, 354.0],
    [585.0, 373.0],
    [585.0, 392.0],
];

/// Slot dot color.
pub const SLOT_DOT_COLOR: Color = Color::rgb(239, 182, 0);

/// Cursor source rectangle in `data/tpage82.bin` (inclusive pixels).
pub const CURSOR_SOURCE_PIXELS: [f32; 4] = [2.0, 130.0, 19.0, 147.0];
/// Reference cursor destination top-left in 640x480 pixels.
pub const CURSOR_DEST: [f32; 2] = [310.0, 93.0];

/// HUD view state for one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HudState {
    pub health: f32,
    pub mana: f32,
    pub enemy_health: Option<f32>,
    /// Draw the three slot labels (`CUT`, `CUT LOW`, `COMBO`).
    pub labels: bool,
    /// Draw the ten empty-slot dots.
    pub slot_dots: bool,
    /// Draw the weapon-box sword silhouette.
    pub weapon_sword: bool,
    /// Cursor top-left position in output pixels; `None` hides the cursor.
    pub cursor: Option<[f32; 2]>,
    /// Draw the `0x59` compass overlay sprite.
    pub compass: bool,
}

impl HudState {
    /// Arrival reference state: full health/mana, empty enemy bar, all HUD
    /// overlays enabled, cursor at the recorded reference position.
    pub fn reference_arrival() -> Self {
        Self {
            health: 1.0,
            mana: 1.0,
            enemy_health: None,
            labels: true,
            slot_dots: true,
            weapon_sword: true,
            cursor: Some(CURSOR_DEST),
            compass: true,
        }
    }

    /// HUD state with no dynamic overlays (tiles and gauges only).
    pub fn tiles_only() -> Self {
        Self {
            health: 1.0,
            mana: 1.0,
            enemy_health: None,
            labels: false,
            slot_dots: false,
            weapon_sword: false,
            cursor: None,
            compass: true,
        }
    }
}

impl Default for HudState {
    fn default() -> Self {
        Self::reference_arrival()
    }
}

/// Loaded HUD assets: textures, fonts, and cursor page.
pub struct HudAssets {
    textures: BTreeMap<u32, TextureId>,
    cursor_texture: Option<TextureId>,
    atlas: FontAtlas,
    fonts: FontSet,
    uploaded: Vec<TextureId>,
}

fn text_error(path: &Path, err: impl std::fmt::Display) -> Render3dError {
    Render3dError::InvalidData {
        path: path.to_path_buf(),
        message: err.to_string(),
    }
}

impl HudAssets {
    /// Load palettes, pages, fonts, and the cursor texture.
    pub fn load(renderer: &mut Renderer, data_root: &Path) -> Result<Self, Render3dError> {
        let data_dir = data_root.join("data");
        let mut textures = BTreeMap::new();
        let mut uploaded = Vec::new();
        for (material, file_name) in HUD_B16_PAGES {
            let path = data_dir.join(file_name);
            let bytes = fs::read(&path).map_err(|err| Render3dError::Io {
                path: path.clone(),
                message: err.to_string(),
            })?;
            let rgba = decode_b16_page_rgba(&bytes)
                .map_err(|message| Render3dError::InvalidData { path, message })?;
            let id = renderer.create_texture_rgba(256, 256, &rgba)?;
            textures.insert(material, id);
            uploaded.push(id);
        }
        // Cursor page (slot 0x52, 8-bit palette page, index 0 clear).
        let cursor_path = data_dir.join("tpage82.bin");
        let cursor_texture = match fs::read(&cursor_path) {
            Ok(bytes) => {
                let palette = Palette::load(data_root)?;
                let mut rgba = vec![0u8; 256 * 256 * 4];
                for (index, &pal_index) in bytes.iter().enumerate() {
                    if pal_index == 0 {
                        continue;
                    }
                    let color = palette.entries[pal_index as usize];
                    let at = index * 4;
                    rgba[at..at + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
                let id = renderer.create_texture_rgba(256, 256, &rgba)?;
                uploaded.push(id);
                Some(id)
            }
            Err(_) => None,
        };
        // Fonts and glyph pages.
        let fonts = FontSet::load_dir(&data_dir).map_err(|err| text_error(&data_dir, err))?;
        let pages = GlyphPages::load(&data_dir).map_err(|err| text_error(&data_dir, err))?;
        let atlas =
            FontAtlas::upload(renderer, &pages).map_err(|err| text_error(&data_dir, err))?;
        Ok(Self {
            textures,
            cursor_texture,
            atlas,
            fonts,
            uploaded,
        })
    }

    /// Borrow loaded textures.
    pub fn textures(&self) -> &BTreeMap<u32, TextureId> {
        &self.textures
    }

    /// Release all created GPU textures (font atlas and pages).
    pub fn release(mut self, renderer: &mut Renderer) {
        for id in self.uploaded.drain(..) {
            let _ = renderer.release_texture(id);
        }
        self.atlas.release(renderer);
    }
}

fn inclusive_uv(uv: [f32; 4]) -> UvRect {
    // Inclusive endpoints u0..=u1 on a 256px page -> [u0/256, (u1+1)/256].
    UvRect::new(
        uv[0] / 256.0,
        uv[1] / 256.0,
        (uv[2] + 1.0) / 256.0,
        (uv[3] + 1.0) / 256.0,
    )
}

fn draw_textured_pixel_quad(
    renderer: &mut Renderer,
    texture: TextureId,
    dest: Rect,
    uv: UvRect,
    state: DrawState,
) -> Result<(), Render3dError> {
    let quad = Quad::textured(texture, dest)
        .with_uv(uv)
        .with_filter(FilterMode::Nearest);
    renderer.draw_screen_quad_with_state(&quad, state)?;
    Ok(())
}

fn draw_gauge_fill(
    renderer: &mut Renderer,
    assets: &HudAssets,
    base: Rect,
    v0: f32,
    v1: f32,
    fraction: f32,
) -> Result<(), Render3dError> {
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return Ok(());
    }
    let Some(&texture) = assets.textures.get(&0x4D) else {
        return Ok(());
    };
    let dest = Rect::new(base.x, base.y, base.width * fraction, base.height);
    let uv = UvRect::new(
        0.0,
        v0 / 256.0,
        (147.0 * fraction) / 256.0,
        (v1 + 1.0) / 256.0,
    );
    // Source strip has 148 texels across uv 0..=147.
    draw_textured_pixel_quad(renderer, texture, dest, uv, DrawState::FLAT)
}

fn draw_label(
    renderer: &mut Renderer,
    assets: &HudAssets,
    role: FontRole,
    text: &str,
    rect: Rect,
    color: Color,
) -> Result<(), Render3dError> {
    let Some(font) = assets.fonts.role(role, 640) else {
        return Ok(());
    };
    let style = TextStyle::centered().with_color(color);
    let layout = layout_text(font, text, rect, &style);
    draw_layout(renderer, &assets.atlas, &layout).map_err(|err| Render3dError::InvalidData {
        path: std::path::PathBuf::new(),
        message: format!("HUD text draw failed: {err}"),
    })?;
    Ok(())
}

/// Draw the HUD in 640x480 pixel coordinates.
pub fn draw_hud(
    renderer: &mut Renderer,
    assets: &HudAssets,
    state: &HudState,
) -> Result<(), Render3dError> {
    // Background tiles.
    for tile in standard_hud_tiles() {
        let Some(&texture) = assets.textures.get(&tile.material) else {
            continue;
        };
        draw_textured_pixel_quad(
            renderer,
            texture,
            tile.dest,
            inclusive_uv(tile.uv_pixels),
            DrawState::FLAT,
        )?;
    }

    // Gauge fills: 15 source rows (0..=14 red, 17..=31 blue) scaled into
    // the measured 14/13-row reference interiors.
    let health_base = Rect::new(162.67, 432.0, 122.5, 14.0);
    let mana_base = Rect::new(162.67, 456.8, 122.5, 13.5);
    let enemy_base = Rect::new(355.17, 456.8, 122.16, 13.5);
    draw_gauge_fill(renderer, assets, health_base, 0.0, 14.0, state.health)?;
    draw_gauge_fill(renderer, assets, mana_base, 17.0, 31.0, state.mana)?;
    if let Some(enemy) = state.enemy_health {
        draw_gauge_fill(renderer, assets, enemy_base, 0.0, 14.0, enemy)?;
    }

    // Slot labels: preserve the font-page palette colors with a white tint.
    if state.labels {
        // Measured reference baselines are 3/3/5 px below the ui.rs rows.
        let cut_rect = Rect::from_min_max(540.0, 103.0, 633.3, 116.4);
        let cut_low_rect = Rect::from_min_max(540.0, 119.9, 633.3, 133.3);
        let combo_rect = Rect::from_min_max(540.0, 193.9, 633.3, 208.9);
        draw_label(
            renderer,
            assets,
            FontRole::Interface,
            "CUT",
            cut_rect,
            Color::WHITE,
        )?;
        draw_label(
            renderer,
            assets,
            FontRole::InterfaceSelected,
            "CUT LOW",
            cut_low_rect,
            Color::WHITE,
        )?;
        draw_label(
            renderer,
            assets,
            FontRole::Interface,
            "COMBO",
            combo_rect,
            Color::WHITE,
        )?;
    }

    // Empty-slot dots.
    if state.slot_dots {
        for [x, y] in SLOT_DOT_POSITIONS {
            renderer.draw_screen_rect(Rect::new(x, y, 3.0, 2.0), SLOT_DOT_COLOR)?;
        }
    }

    // Weapon-box sword silhouette (approximation of the bucket-4 UI model).
    if state.weapon_sword {
        let blade = Color::rgb(72, 70, 74);
        let hilt = Color::rgb(58, 52, 44);
        renderer.draw_screen_rect(Rect::new(578.0, 29.0, 3.0, 3.0), hilt)?;
        renderer.draw_screen_rect(Rect::new(576.0, 26.0, 2.0, 9.0), hilt)?;
        for step in 0..10 {
            let x = 580.0 + step as f32 * 2.0;
            let y = 29.0 - step as f32 * 0.62;
            renderer.draw_screen_rect(Rect::new(x, y, 2.2, 1.6), blade)?;
        }
    }

    // Cursor arrow.
    if let (Some(position), Some(texture)) = (state.cursor, assets.cursor_texture) {
        let dest = Rect::new(position[0], position[1], 18.0, 18.0);
        let uv = UvRect::new(
            CURSOR_SOURCE_PIXELS[0] / 256.0,
            CURSOR_SOURCE_PIXELS[1] / 256.0,
            (CURSOR_SOURCE_PIXELS[2] + 1.0) / 256.0,
            (CURSOR_SOURCE_PIXELS[3] + 1.0) / 256.0,
        );
        let state = DrawState::new(
            BlendState::STRAIGHT_ALPHA,
            CompareFunction::Always,
            false,
            AlphaTest::GREATER_ZERO,
        );
        draw_textured_pixel_quad(renderer, texture, dest, uv, state)?;
    }
    Ok(())
}
