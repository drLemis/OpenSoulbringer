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
//! full-screen textured quads in 640x480 canvas units through the renderer UI
//! path so it scales with the output frame; the final RGB565 quantization is
//! done by the scene composer.
//!
//! Dynamic gameplay feedback (P8.1.4) is carried by [`HudState`]: active script
//! messages, an enemy health bar, a compass needle angle, and the equipped
//! weapon/held-item silhouette. The model is read-only from session state; see
//! `docs/notes/hud-feedback.md`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::config::root::find_child_ci;
use crate::renderer::{
    AlphaTest, BlendState, Color, CompareFunction, DrawState, FilterMode, Quad, Rect, Renderer,
    TextureId, UvRect,
};
use crate::text::{
    FontAtlas, FontRole, FontSet, GlyphPages, Localizer, TextRenderOptions, TextStyle, UI_HEIGHT,
    UI_LAYOUT, UI_WIDTH, draw_layout_with_options, layout_text, measure_text,
};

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
    /// Destination rectangle in 640x480 canvas units.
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

/// Movement-click sparkle uses the original cursor page (`tpage82.bin`,
/// material slot `0x52`) 32x32 cell grid.
pub const CLICK_SPARKLE_PAGE: u32 = 0x52;
/// Number of frames in the ring sequence (two rows of eight 32x32 cells).
pub const CLICK_SPARKLE_FRAME_COUNT: usize = 16;
/// Source cell edge in `tpage82.bin` pixels.
pub const CLICK_SPARKLE_CELL_SIZE: f32 = 32.0;
/// First source row of the ring sequence in `tpage82.bin` (`192..=255`).
pub const CLICK_SPARKLE_FIRST_ROW: f32 = 192.0;
/// Rendered sparkle quad size in 640x480 canvas units.
pub const CLICK_SPARKLE_DEST_SIZE: f32 = 32.0;

/// Inclusive source pixel rectangle for one frame of the `tpage82.bin` ring
/// sequence (rows 6-7, frames ordered left-to-right then top-to-bottom).
pub fn click_sparkle_source_pixels(frame: usize) -> Option<[f32; 4]> {
    if frame >= CLICK_SPARKLE_FRAME_COUNT {
        return None;
    }
    let col = (frame % 8) as f32;
    let row = (frame / 8) as f32;
    let x = col * CLICK_SPARKLE_CELL_SIZE;
    let y = CLICK_SPARKLE_FIRST_ROW + row * CLICK_SPARKLE_CELL_SIZE;
    Some([
        x,
        y,
        x + CLICK_SPARKLE_CELL_SIZE - 1.0,
        y + CLICK_SPARKLE_CELL_SIZE - 1.0,
    ])
}

/// One active movement-click sparkle drawn by the HUD/cursor pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudClickSparkle {
    /// Center in 640x480 canvas units (projected clicked ground point).
    pub center: [f32; 2],
    /// Frame index in `0..CLICK_SPARKLE_FRAME_COUNT`.
    pub frame: usize,
}

/// Compass source rectangle in `data/tpage89.b16` (inclusive pixels).
pub const COMPASS_SOURCE_PIXELS: [f32; 4] = [12.0, 12.0, 51.0, 51.0];
/// Compass overlay destination rectangle in 640x480 pixels.
pub const COMPASS_DEST: Rect = Rect::new(30.44, 411.85, 46.02, 61.36);
/// Maximum width of one message box in 640x480 pixels.
pub const MESSAGE_BOX_MAX_WIDTH: f32 = 560.0;
/// Bottom edge of the lowest message box, just above the bottom HUD bar.
pub const MESSAGE_BOX_BOTTOM: f32 = 416.0;
/// Maximum number of active messages drawn at once (newest first).
pub const MAX_VISIBLE_HUD_MESSAGES: usize = 4;
/// Top-left compact status/affliction line. It sits away from the bottom
/// message-box stack (`MESSAGE_BOX_BOTTOM` / above the bottom HUD bar) and the
/// right-side action sidebar.
pub const HUD_STATUS_LINE_RECT: Rect = Rect::new(8.0, 6.0, 320.0, 14.0);

/// One active script HUD message exposed to the renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudMessageState {
    /// Message text or localization key.
    pub text: String,
    /// Ticks left before expiry; `None` keeps the message until cleared or
    /// replaced explicitly.
    pub remaining_ticks: Option<u32>,
}

impl HudMessageState {
    pub fn new(text: impl Into<String>, remaining_ticks: Option<u32>) -> Self {
        Self {
            text: text.into(),
            remaining_ticks,
        }
    }
}

/// Weapon/held-item family used to select the weapon-box silhouette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HudWeaponKind {
    Sword,
    Dagger,
    Axe,
    Blunt,
    Spear,
    Bow,
    Crossbow,
    Other,
}

impl HudWeaponKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sword => "sword",
            Self::Dagger => "dagger",
            Self::Axe => "axe",
            Self::Blunt => "blunt",
            Self::Spear => "spear",
            Self::Bow => "bow",
            Self::Crossbow => "crossbow",
            Self::Other => "other",
        }
    }
}

/// Equipped/held item exposed to the weapon box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudWeapon {
    /// Pool item ID used by the equipment reference, when present.
    pub item_id: Option<u32>,
    /// Item definition object ID (for example `longsword`).
    pub object_id: String,
    /// Definition display-name key (identified or unidentified).
    pub name_key: String,
    pub kind: HudWeaponKind,
    /// True when the item comes from the right-hand `held` slot rather than
    /// the equipped/drawn mirror.
    pub held: bool,
    /// Stable shape/tint variant derived from the item object ID so two items
    /// in the same weapon family still render differently.
    pub variant: u8,
}

impl HudWeapon {
    /// Arrival reference sword silhouette.
    pub fn reference_sword() -> Self {
        Self {
            item_id: None,
            object_id: "reference_sword".to_owned(),
            name_key: String::new(),
            kind: HudWeaponKind::Sword,
            held: true,
            variant: 0,
        }
    }
}

/// One action row in the live HUD sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudSidebarAction {
    pub slot: Option<u8>,
    pub name: String,
    pub markers: String,
    pub selected: bool,
    pub enabled: bool,
}

/// One round combo button along the top of the HUD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudComboButton {
    pub label: String,
    pub selected: bool,
    pub active: bool,
}

/// Live action sidebar overlay state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudSidebar {
    pub category: String,
    pub object: String,
    pub actions: Vec<HudSidebarAction>,
    pub combo_buttons: Vec<HudComboButton>,
}

/// One action row in the combo editor overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudComboEditorAction {
    pub index: usize,
    pub name: String,
    pub markers: String,
    pub selected: bool,
    pub loop_start: bool,
}

/// Combo editor overlay state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudComboEditor {
    pub title: String,
    pub combo_name: String,
    pub combo_names: Vec<String>,
    pub current_combo: usize,
    pub renaming: bool,
    pub name_buffer: Option<String>,
    pub actions: Vec<HudComboEditorAction>,
    pub loop_start: Option<usize>,
    pub footer: String,
}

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
    /// Draw the fallback weapon-box sword silhouette when [`Self::weapon`] is
    /// `None`.
    pub weapon_sword: bool,
    /// Equipped/held item driving the weapon-box display.
    pub weapon: Option<HudWeapon>,
    /// Active script HUD messages in script order (oldest first).
    pub messages: Vec<HudMessageState>,
    /// Cursor top-left position in 640x480 canvas units; `None` hides the cursor.
    pub cursor: Option<[f32; 2]>,
    /// Movement-click ring sparkle at the clicked ground point, when active.
    pub sparkle: Option<HudClickSparkle>,
    /// Draw the `0x59` compass overlay sprite.
    pub compass: bool,
    /// Compass needle heading in radians clockwise from screen up.
    pub compass_needle: f32,
    /// Optional live action sidebar / action slots / combo button bar.
    pub sidebar: Option<HudSidebar>,
    /// Optional open combo editor overlay.
    pub combo_editor: Option<HudComboEditor>,
    /// Active status names on the player (lowercase, deterministic slot
    /// order) rendered as a compact HUD status line.
    pub statuses: Vec<String>,
    /// Active affliction labels on the player (lowercase, deterministic
    /// order) rendered alongside statuses.
    pub afflictions: Vec<String>,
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
            weapon: Some(HudWeapon::reference_sword()),
            messages: Vec::new(),
            cursor: Some(CURSOR_DEST),
            sparkle: None,
            compass: true,
            compass_needle: 0.0,
            sidebar: None,
            combo_editor: None,
            statuses: Vec::new(),
            afflictions: Vec::new(),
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
            weapon: None,
            messages: Vec::new(),
            cursor: None,
            sparkle: None,
            compass: true,
            compass_needle: 0.0,
            sidebar: None,
            combo_editor: None,
            statuses: Vec::new(),
            afflictions: Vec::new(),
        }
    }
}

impl Default for HudState {
    fn default() -> Self {
        Self::reference_arrival()
    }
}

/// Live action-sidebar panel in 640x480 canvas units.
pub const HUD_SIDEBAR_PANEL: Rect = Rect::new(539.0, 38.0, 96.0, 348.0);

/// Combo editor overlay panel in 640x480 canvas units.
pub const HUD_COMBO_EDITOR_PANEL: Rect = Rect::new(64.0, 40.0, 512.0, 400.0);

/// One live combo button rectangle along the top center of the canvas.
pub fn hud_combo_button_rects(count: usize) -> Vec<Rect> {
    let count = count.min(10);
    if count == 0 {
        return Vec::new();
    }
    let button_w = 24.0;
    let gap = 4.0;
    let total = count as f32 * button_w + (count.saturating_sub(1)) as f32 * gap;
    let start_x = (UI_WIDTH - total) * 0.5;
    (0..count)
        .map(|index| {
            Rect::new(
                start_x + index as f32 * (button_w + gap),
                4.0,
                button_w,
                18.0,
            )
        })
        .collect()
}

/// Live sidebar action row rectangle; aligned to the source-backed move-slot
/// hit rectangles.
pub fn hud_sidebar_action_row_rect(index: usize) -> Rect {
    UI_LAYOUT.hud.hit_move_slots[index.min(UI_LAYOUT.hud.hit_move_slots.len() - 1)]
}

/// Combo editor name display/edit row.
pub fn hud_combo_editor_name_rect() -> Rect {
    Rect::new(
        HUD_COMBO_EDITOR_PANEL.x + 12.0,
        HUD_COMBO_EDITOR_PANEL.y + 28.0,
        HUD_COMBO_EDITOR_PANEL.width - 24.0,
        18.0,
    )
}

/// Combo editor combo-name list row.
pub fn hud_combo_editor_names_rect() -> Rect {
    Rect::new(
        HUD_COMBO_EDITOR_PANEL.x + 12.0,
        HUD_COMBO_EDITOR_PANEL.y + 48.0,
        HUD_COMBO_EDITOR_PANEL.width - 24.0,
        16.0,
    )
}

/// One combo editor action row.
pub fn hud_combo_editor_action_row_rect(index: usize) -> Rect {
    Rect::new(
        HUD_COMBO_EDITOR_PANEL.x + 10.0,
        HUD_COMBO_EDITOR_PANEL.y + 70.0 + index as f32 * 19.0,
        HUD_COMBO_EDITOR_PANEL.width - 20.0,
        18.0,
    )
}

/// Clickable loop-marker rect beside one combo editor action row.
pub fn hud_combo_editor_loop_rect(index: usize) -> Rect {
    Rect::new(
        HUD_COMBO_EDITOR_PANEL.x + 2.0,
        HUD_COMBO_EDITOR_PANEL.y + 71.0 + index as f32 * 19.0,
        8.0,
        14.0,
    )
}

/// Semantic HUD button or panel action under a pointer click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudClickAction {
    Compass,
    Inventory,
    HitPointsGauge,
    ManaGauge,
    Options,
    EnemyGauge,
    EnemyHitPointsGauge,
    Character,
    RightOrb,
    WeaponPrev,
    WeaponBox,
    WeaponNext,
    Category(usize),
    ActionSlot(usize),
    ComboEditor,
    ComboButton(usize),
    SidebarCategoryPrev,
    SidebarCategoryNext,
    SidebarObjectPrev,
    SidebarObjectNext,
    ComboEditorName,
    ComboEditorPrevCombo,
    ComboEditorNextCombo,
    ComboEditorAction(usize),
    ComboEditorLoop(usize),
}

/// Result of HUD pointer hit testing. `Consumed` means the click is on a HUD
/// area that has no action but must not reach world click handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudHit {
    Action(HudClickAction),
    Consumed,
}

/// Source-backed coarse HUD test (`0x5171E8`): right column `x > 5/6 W` or
/// bottom bar `y > 7/8 H` in 640x480 canvas units.
pub fn hud_coarse_contains(pointer: (f32, f32)) -> bool {
    pointer.0 > UI_WIDTH * 5.0 / 6.0 || pointer.1 > UI_HEIGHT * 7.0 / 8.0
}

fn combo_editor_hit(x: f32, y: f32, editor: &HudComboEditor) -> HudHit {
    if !HUD_COMBO_EDITOR_PANEL.contains(x, y) {
        return HudHit::Consumed;
    }
    if hud_combo_editor_name_rect().contains(x, y) {
        return HudHit::Action(HudClickAction::ComboEditorName);
    }
    let names = hud_combo_editor_names_rect();
    if names.contains(x, y) {
        return HudHit::Action(if x < names.x + names.width * 0.5 {
            HudClickAction::ComboEditorPrevCombo
        } else {
            HudClickAction::ComboEditorNextCombo
        });
    }
    for row_index in 0..editor.actions.len().min(15) {
        if hud_combo_editor_loop_rect(row_index).contains(x, y) {
            return HudHit::Action(HudClickAction::ComboEditorLoop(row_index));
        }
        if hud_combo_editor_action_row_rect(row_index).contains(x, y) {
            return HudHit::Action(HudClickAction::ComboEditorAction(row_index));
        }
    }
    HudHit::Consumed
}

/// Hit-test a pointer in 640x480 canvas units against the visible HUD,
/// live action sidebar, combo buttons, combo editor, and the source-backed
/// right-column/bottom-bar hit rectangles.
///
/// Returns `None` only when the pointer is outside every HUD region, which is
/// the only case where world click-to-move/interact/attack may handle it.
pub fn hud_hit_test(pointer: (f32, f32), state: Option<&HudState>) -> Option<HudHit> {
    let (x, y) = pointer;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    if let Some(editor) = state.and_then(|state| state.combo_editor.as_ref()) {
        return Some(combo_editor_hit(x, y, editor));
    }

    // Bottom bar: interactive buttons first, then non-interactive gauges.
    let hud = UI_LAYOUT.hud;
    for (rect, action) in [
        (hud.hit_compass, HudClickAction::Compass),
        (hud.hit_inventory, HudClickAction::Inventory),
        (hud.hit_hit_points, HudClickAction::HitPointsGauge),
        (hud.hit_mana, HudClickAction::ManaGauge),
        (hud.hit_options, HudClickAction::Options),
        (hud.hit_enemy, HudClickAction::EnemyGauge),
        (hud.hit_enemy_hp, HudClickAction::EnemyHitPointsGauge),
        (hud.hit_character, HudClickAction::Character),
        (hud.hit_right_orb, HudClickAction::RightOrb),
    ] {
        if rect.contains(x, y) {
            return Some(HudHit::Action(action));
        }
    }

    // Live combo buttons along the top center.
    if let Some(sidebar) = state.and_then(|state| state.sidebar.as_ref()) {
        for (index, rect) in hud_combo_button_rects(sidebar.combo_buttons.len())
            .into_iter()
            .enumerate()
        {
            if rect.contains(x, y) {
                return Some(HudHit::Action(HudClickAction::ComboButton(index)));
            }
        }
    }

    // Right-column weapon selector arrows and weapon box.
    for (rect, action) in [
        (hud.hit_weapon[0], HudClickAction::WeaponPrev),
        (hud.hit_weapon[1], HudClickAction::WeaponBox),
        (hud.hit_weapon[2], HudClickAction::WeaponNext),
    ] {
        if rect.contains(x, y) {
            return Some(HudHit::Action(action));
        }
    }

    // Live sidebar action rows and source-backed move slots share geometry.
    for (index, rect) in hud.hit_move_slots.iter().copied().enumerate() {
        if rect.contains(x, y) {
            return Some(HudHit::Action(HudClickAction::ActionSlot(index)));
        }
    }

    // Six category icons (two rows of three, in SidebarCategory::ALL order).
    for (index, rect) in hud.hit_icons.iter().copied().enumerate() {
        if rect.contains(x, y) {
            return Some(HudHit::Action(HudClickAction::Category(index)));
        }
    }

    // COMBO row opens the combo editor; ten lower slots map to combo buttons.
    if hud.hit_combo.contains(x, y) {
        return Some(HudHit::Action(HudClickAction::ComboEditor));
    }
    for (index, rect) in hud.hit_slots.iter().copied().enumerate() {
        if rect.contains(x, y) {
            return Some(HudHit::Action(HudClickAction::ComboButton(index)));
        }
    }

    // Live sidebar category/object header rows (the portions not covered by
    // the icon hit grid are still clickable for prev/next selection).
    if state.and_then(|state| state.sidebar.as_ref()).is_some() {
        let category_row = Rect::new(
            HUD_SIDEBAR_PANEL.x + 4.0,
            HUD_SIDEBAR_PANEL.y + 3.0,
            HUD_SIDEBAR_PANEL.width - 8.0,
            16.0,
        );
        if category_row.contains(x, y) {
            return Some(HudHit::Action(
                if x < category_row.x + category_row.width * 0.5 {
                    HudClickAction::SidebarCategoryPrev
                } else {
                    HudClickAction::SidebarCategoryNext
                },
            ));
        }
        let object_row = Rect::new(
            HUD_SIDEBAR_PANEL.x + 4.0,
            HUD_SIDEBAR_PANEL.y + 20.0,
            HUD_SIDEBAR_PANEL.width - 8.0,
            16.0,
        );
        if object_row.contains(x, y) {
            return Some(HudHit::Action(
                if x < object_row.x + object_row.width * 0.5 {
                    HudClickAction::SidebarObjectPrev
                } else {
                    HudClickAction::SidebarObjectNext
                },
            ));
        }
    }

    hud_coarse_contains(pointer).then_some(HudHit::Consumed)
}

/// Loaded HUD assets: textures, fonts, localized UI strings, and cursor page.
pub struct HudAssets {
    textures: BTreeMap<u32, TextureId>,
    cursor_texture: Option<TextureId>,
    atlas: FontAtlas,
    fonts: FontSet,
    localizer: Localizer,
    uploaded: Vec<TextureId>,
    text_options: TextRenderOptions,
}

fn load_optional_localizer(data_dir: &Path) -> Result<Localizer, Render3dError> {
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
            if let Some(path) = find_child_ci(&lang_dir, candidate) {
                localizer
                    .load_optional_uni(&path)
                    .map_err(|err| text_error(&path, err))?;
            }
        }
    }
    Ok(localizer)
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
        Self::load_with_options(renderer, data_root, TextRenderOptions::default())
    }

    /// Load HUD assets with opt-in text scale/contrast options. Defaults keep
    /// the original HUD text metrics and draw path byte-identical.
    pub fn load_with_options(
        renderer: &mut Renderer,
        data_root: &Path,
        text_options: TextRenderOptions,
    ) -> Result<Self, Render3dError> {
        let text_options = text_options.normalized();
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
        let mut fonts = FontSet::load_dir(&data_dir).map_err(|err| text_error(&data_dir, err))?;
        fonts.apply_text_scale(text_options.scale);
        let pages = GlyphPages::load(&data_dir).map_err(|err| text_error(&data_dir, err))?;
        let atlas =
            FontAtlas::upload(renderer, &pages).map_err(|err| text_error(&data_dir, err))?;
        let localizer = load_optional_localizer(&data_dir)?;
        Ok(Self {
            textures,
            cursor_texture,
            atlas,
            fonts,
            localizer,
            uploaded,
            text_options,
        })
    }

    /// Configured opt-in HUD text readability options.
    pub fn text_options(&self) -> TextRenderOptions {
        self.text_options
    }

    /// Borrow loaded textures.
    pub fn textures(&self) -> &BTreeMap<u32, TextureId> {
        &self.textures
    }

    /// Borrow the loaded UI localizer.
    pub fn localizer(&self) -> &Localizer {
        &self.localizer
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
    renderer.draw_ui_quad_with_state(&quad, state)?;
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
    let rect = if assets.text_options.scale > 1.0 {
        Rect::new(
            rect.x,
            rect.y,
            rect.width,
            rect.height.max(font.scaled_line_height()),
        )
    } else {
        rect
    };
    let layout = layout_text(font, text, rect, &style);
    draw_layout_with_options(
        renderer,
        &assets.atlas,
        &layout,
        assets.text_options.contrast,
    )
    .map_err(|err| Render3dError::InvalidData {
        path: std::path::PathBuf::new(),
        message: format!("HUD text draw failed: {err}"),
    })?;
    Ok(())
}

fn draw_ui_box(
    renderer: &mut Renderer,
    rect: Rect,
    fill: Color,
    border: Color,
) -> Result<(), Render3dError> {
    if rect.is_empty() {
        return Ok(());
    }
    renderer.draw_ui_rect(rect, border)?;
    if rect.width > 2.0 && rect.height > 2.0 {
        renderer.draw_ui_rect(
            Rect::new(
                rect.x + 1.0,
                rect.y + 1.0,
                rect.width - 2.0,
                rect.height - 2.0,
            ),
            fill,
        )?;
    }
    Ok(())
}

fn draw_weapon_box(
    renderer: &mut Renderer,
    kind: HudWeaponKind,
    variant: u8,
) -> Result<(), Render3dError> {
    let variant = variant % 4;
    let blade = Color::rgb(
        72u8.saturating_add(variant.saturating_mul(6)),
        70u8.saturating_add(variant.saturating_mul(4)),
        74u8.saturating_add(variant.saturating_mul(3)),
    );
    let hilt = Color::rgb(58, 52, 44);
    match kind {
        HudWeaponKind::Sword => {
            renderer.draw_ui_rect(Rect::new(578.0, 29.0, 3.0, 3.0), hilt)?;
            renderer.draw_ui_rect(Rect::new(576.0, 26.0, 2.0, 9.0), hilt)?;
            let steps = 10 - i32::from(variant);
            for step in 0..steps {
                let x = 580.0 + step as f32 * 2.0;
                let y = 29.0 - step as f32 * 0.62;
                renderer.draw_ui_rect(Rect::new(x, y, 2.2, 1.6), blade)?;
            }
        }
        HudWeaponKind::Dagger => {
            renderer.draw_ui_rect(Rect::new(578.0, 30.0, 3.0, 3.0), hilt)?;
            renderer.draw_ui_rect(Rect::new(576.0, 27.0, 2.0, 8.0), hilt)?;
            for step in 0..6 {
                let x = 580.0 + step as f32 * 1.8;
                let y = 30.0 - step as f32 * 0.7;
                renderer.draw_ui_rect(Rect::new(x, y, 1.8, 1.6), blade)?;
            }
        }
        HudWeaponKind::Axe => {
            renderer.draw_ui_rect(Rect::new(582.0, 13.0, 2.0, 25.0), hilt)?;
            renderer.draw_ui_rect(Rect::new(584.0, 13.0, 8.0, 8.0), blade)?;
            renderer.draw_ui_rect(Rect::new(590.0, 16.0, 4.0, 6.0), blade)?;
        }
        HudWeaponKind::Blunt => {
            renderer.draw_ui_rect(Rect::new(581.0, 15.0, 2.0, 23.0), hilt)?;
            renderer.draw_ui_rect(Rect::new(576.0, 11.0, 12.0, 8.0), blade)?;
            renderer.draw_ui_rect(Rect::new(578.0, 9.0, 8.0, 2.0), blade)?;
        }
        HudWeaponKind::Spear => {
            for step in 0..14 {
                let x = 572.0 + step as f32 * 2.2;
                let y = 37.0 - step as f32 * 1.6;
                renderer.draw_ui_rect(Rect::new(x, y, 2.0, 1.4), hilt)?;
            }
            renderer.draw_ui_rect(Rect::new(600.0, 10.0, 4.0, 3.0), blade)?;
            renderer.draw_ui_rect(Rect::new(602.0, 8.0, 3.0, 3.0), blade)?;
        }
        HudWeaponKind::Bow | HudWeaponKind::Crossbow => {
            // Curved limbs approximated by short segments plus a string line.
            for (dx, y) in [
                (0.0, 13.0),
                (2.0, 17.0),
                (3.0, 22.0),
                (3.0, 27.0),
                (2.0, 32.0),
                (0.0, 36.0),
            ] {
                renderer.draw_ui_rect(Rect::new(596.0 - dx, y, 2.0, 3.0), hilt)?;
            }
            for y in 13..37 {
                renderer.draw_ui_rect(Rect::new(593.0, y as f32, 1.0, 1.0), blade)?;
            }
            if kind == HudWeaponKind::Crossbow {
                renderer.draw_ui_rect(Rect::new(582.0, 23.0, 14.0, 2.0), hilt)?;
                renderer.draw_ui_rect(Rect::new(590.0, 21.0, 2.0, 7.0), blade)?;
            }
        }
        HudWeaponKind::Other => {
            // Generic held item marker.
            renderer.draw_ui_rect(Rect::new(584.0, 15.0, 12.0, 16.0), hilt)?;
            renderer.draw_ui_rect(Rect::new(586.0, 13.0, 8.0, 20.0), blade)?;
            renderer.draw_ui_rect(Rect::new(589.0, 19.0, 2.0, 8.0), hilt)?;
        }
    }
    Ok(())
}

fn draw_compass(
    renderer: &mut Renderer,
    assets: &HudAssets,
    needle_angle: f32,
) -> Result<(), Render3dError> {
    if let Some(&texture) = assets.textures.get(&0x59) {
        draw_textured_pixel_quad(
            renderer,
            texture,
            COMPASS_DEST,
            inclusive_uv(COMPASS_SOURCE_PIXELS),
            DrawState::FLAT,
        )?;
    }
    let angle = if needle_angle.is_finite() {
        needle_angle
    } else {
        0.0
    };
    let cx = COMPASS_DEST.x + COMPASS_DEST.width * 0.5;
    let cy = COMPASS_DEST.y + COMPASS_DEST.height * 0.5;
    let dir = (angle.sin(), -angle.cos());
    let radius_x = COMPASS_DEST.width * 0.30;
    let radius_y = COMPASS_DEST.height * 0.30;
    for step in -2..=6 {
        let t = step as f32 * 0.16;
        let x = cx + dir.0 * radius_x * t;
        let y = cy + dir.1 * radius_y * t;
        let color = if step >= 0 {
            Color::rgb(255, 238, 176)
        } else {
            Color::rgb(70, 48, 22)
        };
        renderer.draw_ui_rect(Rect::new(x - 1.0, y - 1.0, 2.0, 2.0), color)?;
    }
    Ok(())
}

fn draw_hud_message_box(
    renderer: &mut Renderer,
    assets: &HudAssets,
    text: &str,
    bottom_y: f32,
) -> Result<f32, Render3dError> {
    let resolved = assets.localizer.resolve(text.trim());
    if resolved.trim().is_empty() {
        return Ok(bottom_y);
    }
    let Some(font) = assets.fonts.role(FontRole::Tooltip, 640) else {
        return Ok(bottom_y);
    };
    let style = TextStyle::centered().with_color(Color::WHITE);
    let metrics = measure_text(
        font,
        &resolved,
        &style,
        Some((MESSAGE_BOX_MAX_WIDTH - 16.0).max(1.0)),
    );
    let box_width = (metrics.width + 16.0).clamp(40.0, MESSAGE_BOX_MAX_WIDTH);
    let box_height = (metrics.height + 8.0).max(font.scaled_line_height() + 8.0);
    let top = (bottom_y - box_height).max(4.0);
    let rect = Rect::new((640.0 - box_width) * 0.5, top, box_width, box_height);
    draw_ui_box(
        renderer,
        rect,
        Color::rgba(0, 0, 0, 235),
        Color::rgb(168, 138, 72),
    )?;
    let text_rect = Rect::new(
        rect.x + 6.0,
        rect.y + 4.0,
        rect.width - 12.0,
        rect.height - 8.0,
    );
    let layout = layout_text(font, &resolved, text_rect, &style);
    draw_layout_with_options(
        renderer,
        &assets.atlas,
        &layout,
        assets.text_options.contrast,
    )
    .map_err(|err| Render3dError::InvalidData {
        path: std::path::PathBuf::new(),
        message: format!("HUD message draw failed: {err}"),
    })?;
    Ok(top)
}

fn draw_hud_text_left(
    renderer: &mut Renderer,
    assets: &HudAssets,
    role: FontRole,
    text: &str,
    rect: Rect,
    color: Color,
) -> Result<(), Render3dError> {
    if text.trim().is_empty() || rect.is_empty() {
        return Ok(());
    }
    let Some(font) = assets.fonts.role(role, 640) else {
        return Ok(());
    };
    let style = TextStyle::left().with_color(color);
    let rect = if assets.text_options.scale > 1.0 {
        Rect::new(
            rect.x,
            rect.y,
            rect.width,
            rect.height.max(font.scaled_line_height()),
        )
    } else {
        rect
    };
    let layout = layout_text(font, text, rect, &style);
    draw_layout_with_options(
        renderer,
        &assets.atlas,
        &layout,
        assets.text_options.contrast,
    )
    .map_err(|err| Render3dError::InvalidData {
        path: std::path::PathBuf::new(),
        message: format!("HUD text draw failed: {err}"),
    })?;
    Ok(())
}

fn resolve_hud_action_label(localizer: &Localizer, label: &str) -> String {
    localizer.resolve(label).into_owned()
}

fn draw_hud_sidebar(
    renderer: &mut Renderer,
    assets: &HudAssets,
    sidebar: &HudSidebar,
) -> Result<(), Render3dError> {
    // Round combo buttons along the top center (keys 1..9 then 0).
    if !sidebar.combo_buttons.is_empty() {
        let rects = hud_combo_button_rects(sidebar.combo_buttons.len());
        for (button, rect) in sidebar.combo_buttons.iter().take(10).zip(rects) {
            let fill = if button.active {
                Color::rgb(40, 150, 72)
            } else if button.selected {
                Color::rgb(112, 88, 28)
            } else {
                Color::rgba(18, 16, 12, 220)
            };
            draw_ui_box(
                renderer,
                rect,
                fill,
                if button.selected || button.active {
                    Color::rgb(255, 220, 120)
                } else {
                    Color::rgb(120, 100, 58)
                },
            )?;
            draw_label(
                renderer,
                assets,
                FontRole::Interface,
                &button.label,
                rect,
                Color::WHITE,
            )?;
        }
    }

    // Right-column action panel.
    let panel = HUD_SIDEBAR_PANEL;
    draw_ui_box(
        renderer,
        panel,
        Color::rgba(12, 12, 18, 215),
        Color::rgb(168, 138, 72),
    )?;
    let inner_x = panel.x + 4.0;
    let inner_w = panel.width - 8.0;
    draw_hud_text_left(
        renderer,
        assets,
        FontRole::Interface,
        &sidebar.category,
        Rect::new(inner_x, panel.y + 3.0, inner_w, 16.0),
        Color::rgb(255, 220, 140),
    )?;
    draw_hud_text_left(
        renderer,
        assets,
        FontRole::Interface,
        &sidebar.object,
        Rect::new(inner_x, panel.y + 20.0, inner_w, 16.0),
        Color::WHITE,
    )?;
    for (index, action) in sidebar.actions.iter().take(5).enumerate() {
        let row = hud_sidebar_action_row_rect(index);
        if action.selected {
            renderer.draw_ui_rect(row, Color::rgb(42, 98, 204))?;
        } else if action.enabled {
            renderer.draw_ui_rect(row, Color::rgba(30, 28, 34, 180))?;
        }
        let slot = action
            .slot
            .and_then(|slot| "QWERT".chars().nth(usize::from(slot)))
            .map(|ch| format!("[{ch}] "))
            .unwrap_or_default();
        let color = if action.selected {
            Color::WHITE
        } else if action.enabled {
            Color::rgb(224, 220, 200)
        } else {
            Color::rgb(110, 110, 110)
        };
        // Resolve localization keys at draw time. Missing keys, synthetic test
        // names, and literal action labels stay unchanged.
        let resolved_name = resolve_hud_action_label(&assets.localizer, &action.name);
        let text = if action.markers.is_empty() {
            format!("{slot}{resolved_name}")
        } else {
            format!("{slot}{resolved_name} ({})", action.markers)
        };
        draw_hud_text_left(
            renderer,
            assets,
            FontRole::Interface,
            &text,
            Rect::new(row.x + 2.0, row.y + 1.0, row.width - 4.0, row.height - 2.0),
            color,
        )?;
    }
    Ok(())
}

fn draw_hud_combo_editor(
    renderer: &mut Renderer,
    assets: &HudAssets,
    editor: &HudComboEditor,
) -> Result<(), Render3dError> {
    renderer.draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgba(0, 0, 0, 170))?;
    let panel = HUD_COMBO_EDITOR_PANEL;
    draw_ui_box(
        renderer,
        panel,
        Color::rgba(14, 12, 18, 245),
        Color::rgb(196, 164, 88),
    )?;
    draw_hud_text_left(
        renderer,
        assets,
        FontRole::Interface,
        &editor.title,
        Rect::new(panel.x + 12.0, panel.y + 8.0, 200.0, 18.0),
        Color::rgb(255, 220, 140),
    )?;
    let combo_display = if editor.renaming {
        format!(
            "Name: {}_",
            editor.name_buffer.as_deref().unwrap_or_default()
        )
    } else {
        format!(
            "Combo {}/{}: {}",
            editor.current_combo + 1,
            editor.combo_names.len(),
            editor.combo_name
        )
    };
    draw_hud_text_left(
        renderer,
        assets,
        FontRole::Interface,
        &combo_display,
        hud_combo_editor_name_rect(),
        Color::WHITE,
    )?;
    let names = editor.combo_names.join("  ");
    draw_hud_text_left(
        renderer,
        assets,
        FontRole::Interface,
        &names,
        hud_combo_editor_names_rect(),
        Color::rgb(190, 184, 160),
    )?;
    if editor.actions.is_empty() {
        draw_hud_text_left(
            renderer,
            assets,
            FontRole::Interface,
            "(empty: select a sidebar action, then press A)",
            Rect::new(panel.x + 12.0, panel.y + 78.0, panel.width - 24.0, 18.0),
            Color::rgb(180, 180, 180),
        )?;
    }
    for (row_index, action) in editor.actions.iter().take(15).enumerate() {
        let row = hud_combo_editor_action_row_rect(row_index);
        if action.selected {
            renderer.draw_ui_rect(row, Color::rgb(42, 98, 204))?;
        }
        let loop_prefix = if action.loop_start { "LOOP " } else { "" };
        let markers = if action.markers.is_empty() {
            String::new()
        } else {
            format!(" [{}]", action.markers)
        };
        let text = format!(
            "{}. {}{}{}{}",
            action.index + 1,
            loop_prefix,
            action.name,
            markers,
            if action.loop_start { " <- loop" } else { "" }
        );
        draw_hud_text_left(
            renderer,
            assets,
            FontRole::Interface,
            &text,
            Rect::new(row.x + 3.0, row.y + 1.0, row.width - 6.0, 16.0),
            Color::WHITE,
        )?;
    }
    if let Some(loop_start) = editor.loop_start {
        let marker = hud_combo_editor_loop_rect(loop_start);
        renderer.draw_ui_rect(
            Rect::new(marker.x + 2.0, marker.y + 3.0, 3.0, 11.0),
            Color::rgb(236, 190, 64),
        )?;
    }
    draw_hud_text_left(
        renderer,
        assets,
        FontRole::Tooltip,
        &editor.footer,
        Rect::new(
            panel.x + 12.0,
            panel.y + panel.height - 32.0,
            panel.width - 24.0,
            26.0,
        ),
        Color::rgb(220, 214, 190),
    )?;
    Ok(())
}

/// Draw the HUD in 640x480 virtual canvas coordinates (scaled to the output
/// frame by the renderer).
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
            renderer.draw_ui_rect(Rect::new(x, y, 3.0, 2.0), SLOT_DOT_COLOR)?;
        }
    }

    // Weapon-box silhouette driven by the equipped/held item state.
    if let Some(weapon) = &state.weapon {
        draw_weapon_box(renderer, weapon.kind, weapon.variant)?;
    } else if state.weapon_sword {
        // Fallback synthetic sword silhouette for callers that only set the
        // legacy boolean flag.
        draw_weapon_box(renderer, HudWeaponKind::Sword, 0)?;
    }

    // Compass orb and needle (own pass after the HUD tiles).
    if state.compass {
        draw_compass(renderer, assets, state.compass_needle)?;
    }

    if let Some(sidebar) = state.sidebar.as_ref() {
        draw_hud_sidebar(renderer, assets, sidebar)?;
    }

    // Compact status/affliction line at the top-left, clear of the bottom
    // message-box stack. Uses the existing interface font path; missing
    // fonts/assets leave the line blank.
    if !state.statuses.is_empty() || !state.afflictions.is_empty() {
        let mut labels: Vec<&str> = state.statuses.iter().map(String::as_str).collect();
        labels.extend(state.afflictions.iter().map(String::as_str));
        let text = format!("Status: {}", labels.join(", "));
        draw_hud_text_left(
            renderer,
            assets,
            FontRole::Interface,
            &text,
            HUD_STATUS_LINE_RECT,
            Color::rgb(224, 220, 200),
        )?;
    }

    // Active script HUD messages, newest at the bottom above the bottom bar.
    let mut bottom_y = MESSAGE_BOX_BOTTOM;
    for message in state
        .messages
        .iter()
        .rev()
        .filter(|message| message.remaining_ticks.unwrap_or(1) > 0)
        .take(MAX_VISIBLE_HUD_MESSAGES)
    {
        let top = draw_hud_message_box(renderer, assets, &message.text, bottom_y)?;
        if top < bottom_y {
            bottom_y = (top - 3.0).max(4.0);
        }
    }

    if let Some(editor) = state.combo_editor.as_ref() {
        draw_hud_combo_editor(renderer, assets, editor)?;
    }

    // Movement-click ring sparkle from the cursor page (drawn under the
    // cursor arrow so the pointer stays readable over the effect).
    if let (Some(sparkle), Some(texture)) = (state.sparkle, assets.cursor_texture) {
        if let Some(source) = click_sparkle_source_pixels(sparkle.frame) {
            let half = CLICK_SPARKLE_DEST_SIZE * 0.5;
            let dest = Rect::new(
                sparkle.center[0] - half,
                sparkle.center[1] - half,
                CLICK_SPARKLE_DEST_SIZE,
                CLICK_SPARKLE_DEST_SIZE,
            );
            let state = DrawState::new(
                BlendState::STRAIGHT_ALPHA,
                CompareFunction::Always,
                false,
                AlphaTest::GREATER_ZERO,
            );
            draw_textured_pixel_quad(renderer, texture, dest, inclusive_uv(source), state)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_localizer_loads_objact_spell_labels_and_status_line_stays_clear() {
        let dir =
            std::env::temp_dir().join(format!("opensoulbringer-hud-objact-{}", std::process::id()));
        let data_dir = dir.join("data");
        let lang_dir = data_dir.join("lang").join("english");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&lang_dir).expect("create lang dir");
        let text = "e_act044 \"Fire Bolt\"\r\n";
        let mut bytes = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        fs::write(lang_dir.join("e_objact.uni"), bytes).expect("write objact uni");
        let localizer = load_optional_localizer(&data_dir).expect("load localizer");
        assert_eq!(
            resolve_hud_action_label(&localizer, "e_act044"),
            "Fire Bolt"
        );
        assert_eq!(
            resolve_hud_action_label(&localizer, "literal_action"),
            "literal_action"
        );
        assert!(
            HUD_STATUS_LINE_RECT.y + HUD_STATUS_LINE_RECT.height <= MESSAGE_BOX_BOTTOM,
            "status line must not overlap the bottom message area"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
