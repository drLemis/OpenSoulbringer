//! Structured 640 x 480 UI layout rectangles and the main-menu model.
//!
//! All values come from `ghidra/notes/text-ui.md` sections 3.2-3.4. Rectangles
//! whose exact geometry remains open in the note are marked in their docs.

use crate::renderer::{Rect, UvRect};

use super::page::uv_from_inclusive_pixels;

/// Width of the virtual UI canvas.
pub const UI_WIDTH: f32 = 640.0;
/// Height of the virtual UI canvas.
pub const UI_HEIGHT: f32 = 480.0;

/// One drawable HUD tile or sprite rectangle with inclusive source texels.
///
/// `uv_pixels` is `[u0, v0, u1, v1]` where both endpoints are inclusive, as
/// listed in the note table (for example `0..=255` covers the full page).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudTile {
    /// Texture material slot (`0x49`, `0x4A`, `0x4B`, `0x4D`, `0x59`, ...).
    pub material: u32,
    /// Inclusive source texel endpoints `[u0, v0, u1, v1]`.
    pub uv_pixels: [f32; 4],
    /// Destination rectangle in 640 x 480 canvas units.
    pub dest: Rect,
}

impl HudTile {
    /// Normalized UV rectangle from the inclusive source endpoints.
    pub fn uv(&self) -> UvRect {
        uv_from_inclusive_pixels(
            self.uv_pixels[0],
            self.uv_pixels[1],
            self.uv_pixels[2],
            self.uv_pixels[3],
        )
    }
}

/// One scaled HUD gauge fill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudFill {
    /// Material slot, `0x4D` in the shipped HUD.
    pub material: u32,
    /// Source UV rectangle for the current value.
    pub uv: UvRect,
    /// Destination rectangle for the current value.
    pub dest: Rect,
}

/// 640 x 480 main-menu layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MainMenuLayout {
    /// Five button text/label rectangles in order New, Load, Options, Credits,
    /// Quit.
    pub buttons: [Rect; 5],
    /// Approximate copyright line box (right/bottom aligned). Exact measured
    /// placement is recorded as Reference in the note.
    pub copyright: Rect,
    /// Quit confirmation prompt box (approximate from note).
    pub quit_prompt: Rect,
    /// Quit confirmation "Yes" rectangle (approximate; exact rounding Open).
    pub quit_yes: Rect,
    /// Quit confirmation "No" rectangle (approximate; exact rounding Open).
    pub quit_no: Rect,
}

impl MainMenuLayout {
    /// Standard layout values from `text-ui.md` section 3.2.
    pub const fn standard() -> Self {
        Self {
            buttons: [
                Rect::from_min_max(240.83, 75.94, 398.33, 121.88),
                Rect::from_min_max(240.83, 146.25, 398.33, 192.19),
                Rect::from_min_max(240.83, 216.56, 398.33, 262.50),
                Rect::from_min_max(240.83, 286.88, 398.33, 332.81),
                Rect::from_min_max(240.83, 357.19, 398.33, 403.12),
            ],
            copyright: Rect::new(220.0, 460.0, 420.0, 19.0),
            quit_prompt: Rect::new(220.0, 159.0, 200.0, 19.0),
            quit_yes: Rect::from_min_max(213.0, 232.0, 319.0, 284.0),
            quit_no: Rect::from_min_max(321.0, 248.0, 427.0, 284.0),
        }
    }

    /// Return the menu item at `index` (0..5).
    pub fn item(&self, index: usize) -> Option<MainMenuItem> {
        let action = MainMenuAction::from_index(index)?;
        Some(MainMenuItem {
            action,
            index,
            key: action.label_key(),
            rect: self.buttons[index],
        })
    }

    /// Return all five menu items.
    pub fn items(&self) -> [MainMenuItem; 5] {
        let mut items = [MainMenuItem {
            action: MainMenuAction::NewGame,
            index: 0,
            key: MainMenuAction::NewGame.label_key(),
            rect: self.buttons[0],
        }; 5];
        for (index, item) in items.iter_mut().enumerate() {
            *item = self.item(index).expect("index in 0..5");
        }
        items
    }

    /// Hit-test the five menu rectangles.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        self.buttons.iter().position(|rect| rect.contains(x, y))
    }

    /// Return the menu rectangle for an action.
    pub fn rect_for(&self, action: MainMenuAction) -> Rect {
        self.buttons[action.index()]
    }
}

/// 640 x 480 gameplay HUD layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudLayout {
    /// Right action column upper tile (`0x49`, u 132..255, v 0..255).
    pub column_top: HudTile,
    /// Right action column lower tile (`0x49`, u 0..123, v 0..191).
    pub column_lower: HudTile,
    /// Column dim selector/weapon-box piece (`0x4B`, u 140..172, v 78..99).
    pub column_dim: HudTile,
    /// Bottom bar left third (`0x4A`, u 0..255, v 192..255).
    pub bar_left: HudTile,
    /// Bottom bar middle third (`0x4A`, u 0..255, v 96..159).
    pub bar_middle: HudTile,
    /// Bottom bar right third (`0x4A`, u 0..255, v 16..79).
    pub bar_right: HudTile,
    /// Left orb top cap (`0x4A`, u 33..93, v 177..191).
    pub orb_top_left: HudTile,
    /// Right orb top cap (`0x4A`, u 161..221, v 1..15).
    pub orb_top_right: HudTile,
    /// Compass sprite (`0x59`, u 12..51, v 12..51).
    pub compass: HudTile,
    /// Full-health destination rect, scaled horizontally by health fraction.
    pub health_fill: Rect,
    /// Full-mana destination rect, scaled horizontally by mana fraction.
    pub mana_fill: Rect,
    /// Full enemy-health destination rect, scaled horizontally.
    pub enemy_health_fill: Rect,
    /// Bottom bar compass hit rect.
    pub hit_compass: Rect,
    /// Bottom bar inventory hit rect.
    pub hit_inventory: Rect,
    /// Bottom bar hit-points hit rect.
    pub hit_hit_points: Rect,
    /// Bottom bar mana hit rect.
    pub hit_mana: Rect,
    /// Bottom bar options hit rect.
    pub hit_options: Rect,
    /// Bottom bar enemy hit rect.
    pub hit_enemy: Rect,
    /// Bottom bar enemy hit-points hit rect.
    pub hit_enemy_hp: Rect,
    /// Bottom bar character/portrait hit rect.
    pub hit_character: Rect,
    /// Bottom bar right orb hit rect.
    pub hit_right_orb: Rect,
    /// Right column weapon arrows/box hit rects: previous, weapon, next.
    pub hit_weapon: [Rect; 3],
    /// Six icon hit rects: potion, spell, ranged, melee, food, help.
    pub hit_icons: [Rect; 6],
    /// Move-slot hit rects: CUT, CUT LOW, and three following rows.
    pub hit_move_slots: [Rect; 5],
    /// COMBO row hit rect.
    pub hit_combo: Rect,
    /// Ten lower column slot hit rects.
    pub hit_slots: [Rect; 10],
    /// CUT label row (approximate label position; hit rects are from note).
    pub cut_row: Rect,
    /// CUT LOW label row.
    pub cut_low_row: Rect,
    /// COMBO label row.
    pub combo_row: Rect,
}

impl HudLayout {
    /// Standard HUD layout from `text-ui.md` section 3.3.
    pub const fn standard() -> Self {
        const HEALTH_WIDTH: f32 = 147.0 * 640.0 / 768.0;
        Self {
            column_top: HudTile {
                material: 0x49,
                uv_pixels: [132.0, 0.0, 255.0, 255.0],
                dest: Rect::new(536.67, 0.0, 103.33, 240.0),
            },
            column_lower: HudTile {
                material: 0x49,
                uv_pixels: [0.0, 0.0, 123.0, 191.0],
                dest: Rect::new(536.67, 240.0, 103.33, 180.0),
            },
            column_dim: HudTile {
                material: 0x4B,
                uv_pixels: [140.0, 78.0, 172.0, 99.0],
                dest: Rect::new(543.33, 73.13, 27.50, 20.62),
            },
            bar_left: HudTile {
                material: 0x4A,
                uv_pixels: [0.0, 192.0, 255.0, 255.0],
                dest: Rect::new(0.0, 420.0, 213.33, 60.0),
            },
            bar_middle: HudTile {
                material: 0x4A,
                uv_pixels: [0.0, 96.0, 255.0, 159.0],
                dest: Rect::new(213.33, 420.0, 213.34, 60.0),
            },
            bar_right: HudTile {
                material: 0x4A,
                uv_pixels: [0.0, 16.0, 255.0, 79.0],
                dest: Rect::new(426.67, 420.0, 213.33, 60.0),
            },
            orb_top_left: HudTile {
                material: 0x4A,
                uv_pixels: [33.0, 177.0, 93.0, 191.0],
                dest: Rect::from_min_max(27.50, 405.94, 78.33, 420.0),
            },
            orb_top_right: HudTile {
                material: 0x4A,
                uv_pixels: [161.0, 1.0, 221.0, 15.0],
                dest: Rect::from_min_max(560.83, 405.94, 611.67, 420.0),
            },
            compass: HudTile {
                material: 0x59,
                uv_pixels: [12.0, 12.0, 51.0, 51.0],
                dest: Rect::from_min_max(30.44, 411.85, 76.46, 473.21),
            },
            health_fill: Rect::new(162.67, 431.33, HEALTH_WIDTH, 15.56),
            mana_fill: Rect::new(162.67, 455.78, HEALTH_WIDTH, 15.55),
            enemy_health_fill: Rect::new(355.17, 455.78, 122.16, 15.55),
            hit_compass: Rect::from_min_max(22.2, 408.9, 85.6, 473.3),
            hit_inventory: Rect::from_min_max(94.4, 420.0, 144.4, 474.4),
            hit_hit_points: Rect::from_min_max(162.7, 431.3, 288.9, 446.9),
            hit_mana: Rect::from_min_max(162.7, 455.8, 288.9, 471.3),
            hit_options: Rect::from_min_max(297.8, 420.0, 346.7, 474.4),
            hit_enemy: Rect::from_min_max(348.9, 427.8, 483.3, 447.8),
            hit_enemy_hp: Rect::from_min_max(348.9, 452.2, 483.3, 472.2),
            hit_character: Rect::from_min_max(496.7, 420.0, 547.8, 474.4),
            hit_right_orb: Rect::from_min_max(555.6, 408.9, 618.9, 473.3),
            hit_weapon: [
                Rect::from_min_max(547.8, 8.9, 566.7, 41.1),
                Rect::from_min_max(566.7, 8.9, 612.2, 41.1),
                Rect::from_min_max(612.2, 8.9, 631.1, 41.1),
            ],
            hit_icons: [
                Rect::from_min_max(545.6, 51.1, 572.2, 71.1),
                Rect::from_min_max(575.6, 51.1, 602.2, 71.1),
                Rect::from_min_max(606.7, 51.1, 633.3, 71.1),
                Rect::from_min_max(545.6, 74.4, 572.2, 94.4),
                Rect::from_min_max(575.6, 74.4, 602.2, 94.4),
                Rect::from_min_max(606.7, 74.4, 633.3, 94.4),
            ],
            hit_move_slots: [
                Rect::from_min_max(540.0, 100.0, 633.3, 116.4),
                Rect::from_min_max(540.0, 116.9, 633.3, 133.3),
                Rect::from_min_max(540.0, 134.2, 633.3, 150.2),
                Rect::from_min_max(540.0, 151.1, 633.3, 167.1),
                Rect::from_min_max(540.0, 168.0, 633.3, 184.0),
            ],
            hit_combo: Rect::from_min_max(540.0, 188.9, 633.3, 208.9),
            hit_slots: [
                Rect::new(540.0, 215.6, 93.3, 18.6),
                Rect::new(540.0, 234.2, 93.3, 18.6),
                Rect::new(540.0, 252.9, 93.3, 18.6),
                Rect::new(540.0, 271.6, 93.3, 18.6),
                Rect::new(540.0, 290.2, 93.3, 18.6),
                Rect::new(540.0, 308.9, 93.3, 18.6),
                Rect::new(540.0, 327.6, 93.3, 18.6),
                Rect::new(540.0, 346.2, 93.3, 18.6),
                Rect::new(540.0, 364.9, 93.3, 18.6),
                Rect::new(540.0, 383.6, 93.3, 18.6),
            ],
            cut_row: Rect::from_min_max(540.0, 100.0, 633.3, 116.4),
            cut_low_row: Rect::from_min_max(540.0, 116.9, 633.3, 133.3),
            combo_row: Rect::from_min_max(540.0, 188.9, 633.3, 208.9),
        }
    }

    /// Background tiles in draw order.
    pub fn tiles(&self) -> [HudTile; 9] {
        [
            self.column_top,
            self.column_lower,
            self.column_dim,
            self.bar_left,
            self.bar_middle,
            self.bar_right,
            self.orb_top_left,
            self.orb_top_right,
            self.compass,
        ]
    }

    /// Player health fill from a `0.0..=1.0` fraction.
    pub fn health_fill_for(&self, value: f32) -> Option<HudFill> {
        gauge_fill(self.health_fill, 0.0, 13.0, value)
    }

    /// Player mana fill from a `0.0..=1.0` fraction.
    pub fn mana_fill_for(&self, value: f32) -> Option<HudFill> {
        gauge_fill(self.mana_fill, 17.0, 30.0, value)
    }

    /// Enemy health fill from a `0.0..=1.0` fraction.
    pub fn enemy_health_fill_for(&self, value: f32) -> Option<HudFill> {
        gauge_fill(self.enemy_health_fill, 0.0, 13.0, value)
    }
}

fn gauge_fill(base: Rect, v0: f32, v1: f32, value: f32) -> Option<HudFill> {
    let fraction = value.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return None;
    }
    let dest = Rect::new(base.x, base.y, base.width * fraction, base.height);
    let uv = uv_from_inclusive_pixels(0.0, v0, 147.0 * fraction, v1);
    Some(HudFill {
        material: 0x4D,
        uv,
        dest,
    })
}

/// 640 x 480 conversation/dialogue layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DialogueLayout {
    /// Legacy full-screen overlay rect. Retained for layout compatibility; the
    /// original conversation screen draws no dimming overlay, so this rect is
    /// not drawn.
    pub overlay: Rect,
    /// Top letterbox band.
    pub letterbox_top: Rect,
    /// Bottom letterbox band.
    pub letterbox_bottom: Rect,
    /// Right-hand speaker portrait rect (`(470.5, 19.1)` to `(614.5, 163.1)`).
    pub portrait: Rect,
    /// Mirrored left-hand speaker portrait rect.
    pub portrait_left: Rect,
    /// Minimum/example one-line dialogue box `(353.0, 65.8)` to
    /// `(467.2, 116.4)`. Real boxes keep the right edge at `467.2`, wrap to
    /// at most [`DialogueLayout::TEXT_WRAP_WIDTH`], and grow left/vertically to
    /// fit all wrapped lines.
    pub text_box: Rect,
    /// Left x of choice rows (`1.0` per note).
    pub choice_x: f32,
    /// Top y of the first choice row. Placeholder approximation below the
    /// dialogue box; exact geometry is Open in the note.
    pub choice_top: f32,
    /// Minimum height of one choice row. Placeholder approximation.
    pub choice_row_height: f32,
    /// Vertical step between minimum-height choice rows.
    pub choice_row_step: f32,
    /// Width of the choice row area. Placeholder approximation.
    pub choice_row_width: f32,
}

impl DialogueLayout {
    /// Maximum wrapped dialogue text width before the box extends further
    /// left. Fits the three-line reference ferryman line
    /// (`Right. I've marked your map / with where the inn and the / road to
    /// your uncle's cabin.`) at the original layout.
    pub const TEXT_WRAP_WIDTH: f32 = 200.0;
    /// Inset between the dialogue box edge and its text on each side.
    pub const TEXT_PADDING: f32 = 3.0;

    /// Standard dialogue layout from `text-ui.md` section 3.4.
    pub const fn standard() -> Self {
        Self {
            overlay: Rect::new(0.0, 0.0, 640.0, 480.0),
            letterbox_top: Rect::new(0.0, 0.0, 640.0, 60.0),
            letterbox_bottom: Rect::new(0.0, 420.0, 640.0, 60.0),
            portrait: Rect::from_min_max(470.5, 19.1, 614.5, 163.1),
            portrait_left: Rect::from_min_max(25.5, 19.1, 169.5, 163.1),
            text_box: Rect::from_min_max(353.0, 65.8, 467.2, 116.4),
            choice_x: 1.0,
            choice_top: 122.0,
            choice_row_height: 20.0,
            choice_row_step: 21.0,
            choice_row_width: 320.0,
        }
    }

    /// Compute the dialogue box for wrapped text of `content_width` by
    /// `content_height` (the measured `TextMetrics` of the wrapped text).
    ///
    /// The right edge stays at the example box right edge (`467.2`). Width and
    /// height never shrink below the example one-line box. Taller boxes grow
    /// around the example box's vertical center but clamp their top edge just
    /// above the top letterbox band so long lines stay readable.
    pub fn text_box_for_content(&self, content_width: f32, content_height: f32) -> Rect {
        let width = (content_width + Self::TEXT_PADDING * 2.0).max(self.text_box.width);
        let height = (content_height + Self::TEXT_PADDING * 2.0).max(self.text_box.height);
        let center_y = self.text_box.y + self.text_box.height * 0.5;
        let min_top = self.letterbox_top.bottom() - 2.0;
        let y = (center_y - height * 0.5).max(min_top);
        Rect::new(self.text_box.right() - width, y, width, height)
    }

    /// Return the row area for choice `index` (0-based, up to 16 choices).
    ///
    /// This uses the fixed minimum-height rows. The renderer uses measured
    /// per-row boxes so wrapped choices grow instead of clipping.
    pub fn choice_row(&self, index: usize) -> Rect {
        Rect::new(
            self.choice_x,
            self.choice_top + index as f32 * self.choice_row_step,
            self.choice_row_width,
            self.choice_row_height,
        )
    }
}

/// Complete structured layout for the 640 x 480 canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiLayout {
    /// Main menu rectangles.
    pub main_menu: MainMenuLayout,
    /// Gameplay HUD rectangles.
    pub hud: HudLayout,
    /// Conversation rectangles.
    pub dialogue: DialogueLayout,
}

impl UiLayout {
    /// Build the standard layout from the note constants.
    pub const fn standard() -> Self {
        Self {
            main_menu: MainMenuLayout::standard(),
            hud: HudLayout::standard(),
            dialogue: DialogueLayout::standard(),
        }
    }
}

impl Default for UiLayout {
    fn default() -> Self {
        Self::standard()
    }
}

/// Standard document layout constant.
pub const UI_LAYOUT: UiLayout = UiLayout::standard();

/// Main-menu actions in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MainMenuAction {
    /// New Game (`opt0ng`).
    NewGame,
    /// Load Game (`opt0lg`).
    LoadGame,
    /// Options (`optopt`).
    Options,
    /// Credits (`optcrd`).
    Credits,
    /// Quit (`optqut`).
    Quit,
}

impl MainMenuAction {
    /// Actions in display order.
    pub const ALL: [Self; 5] = [
        Self::NewGame,
        Self::LoadGame,
        Self::Options,
        Self::Credits,
        Self::Quit,
    ];

    /// Zero-based display index.
    pub const fn index(self) -> usize {
        match self {
            Self::NewGame => 0,
            Self::LoadGame => 1,
            Self::Options => 2,
            Self::Credits => 3,
            Self::Quit => 4,
        }
    }

    /// Convert a display index to an action.
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::NewGame),
            1 => Some(Self::LoadGame),
            2 => Some(Self::Options),
            3 => Some(Self::Credits),
            4 => Some(Self::Quit),
            _ => None,
        }
    }

    /// Localization key for the button label in `e_panel.uni`.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::NewGame => "e_opt0ng",
            Self::LoadGame => "e_opt0lg",
            Self::Options => "e_optopt",
            Self::Credits => "e_optcrd",
            Self::Quit => "e_optqut",
        }
    }
}

/// One main-menu item with its layout rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MainMenuItem {
    /// Action returned when the item is activated.
    pub action: MainMenuAction,
    /// Zero-based display index.
    pub index: usize,
    /// Localization key.
    pub key: &'static str,
    /// Button rectangle on the 640 x 480 canvas.
    pub rect: Rect,
}

/// Keyboard and mouse selection state for the main menu.
///
/// The model performs no session integration: activating New Game, Load Game,
/// Options, or Credits returns the action directly. Activating Quit opens a
/// confirmation prompt; only confirming Yes returns [`MainMenuAction::Quit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MainMenuState {
    selected: Option<usize>,
    hovered: Option<usize>,
    quit_confirm: bool,
    quit_yes: bool,
}

impl MainMenuState {
    /// Fresh menu state with no selection or hover.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return state with an initial selected index (0..5).
    pub fn with_selected(index: usize) -> Self {
        let mut state = Self::default();
        state.set_selected(Some(index));
        state
    }

    /// Selected item index, if any.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// Hovered item index, if any.
    pub fn hovered_index(&self) -> Option<usize> {
        self.hovered
    }

    /// Selected action, if any.
    pub fn selected_action(&self) -> Option<MainMenuAction> {
        self.selected.and_then(MainMenuAction::from_index)
    }

    /// Hovered action, if any.
    pub fn hovered_action(&self) -> Option<MainMenuAction> {
        self.hovered.and_then(MainMenuAction::from_index)
    }

    /// Hovered button rectangle using the standard layout.
    pub fn hover_rect(&self) -> Option<Rect> {
        self.hovered.map(|index| UI_LAYOUT.main_menu.buttons[index])
    }

    /// Selected button rectangle using the standard layout.
    pub fn selected_rect(&self) -> Option<Rect> {
        self.selected
            .map(|index| UI_LAYOUT.main_menu.buttons[index])
    }

    /// Set the selected index; out-of-range indices clear the selection.
    pub fn set_selected(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&value| value < MainMenuAction::ALL.len());
    }

    /// Clear hover and selection.
    pub fn reset(&mut self) {
        self.selected = None;
        self.hovered = None;
        self.quit_confirm = false;
        self.quit_yes = true;
    }

    /// True when the Quit confirmation prompt is open.
    pub fn quit_confirm_open(&self) -> bool {
        self.quit_confirm
    }

    /// True when "Yes" is selected in the open Quit prompt.
    pub fn quit_confirm_yes_selected(&self) -> bool {
        self.quit_confirm && self.quit_yes
    }

    /// Update hover state from a pointer position. Hover is cleared while the
    /// Quit prompt is open.
    pub fn pointer_move(&mut self, x: f32, y: f32) -> Option<usize> {
        if self.quit_confirm {
            self.hovered = None;
            return None;
        }
        let hit = UI_LAYOUT.main_menu.hit_test(x, y);
        self.hovered = hit;
        hit
    }

    /// Click the pointer at `(x, y)`.
    ///
    /// While the Quit prompt is open, clicking Yes returns
    /// `Some(MainMenuAction::Quit)` and clicking No closes the prompt. On the
    /// menu, clicking a button selects it and activates it; Quit only opens
    /// the prompt on first activation.
    pub fn pointer_click(&mut self, x: f32, y: f32) -> Option<MainMenuAction> {
        if self.quit_confirm {
            if UI_LAYOUT.main_menu.quit_yes.contains(x, y) {
                return self.confirm_quit_yes();
            }
            if UI_LAYOUT.main_menu.quit_no.contains(x, y) {
                self.cancel_quit();
            }
            return None;
        }
        let hit = UI_LAYOUT.main_menu.hit_test(x, y)?;
        self.selected = Some(hit);
        self.hovered = Some(hit);
        self.activate_selected()
    }

    /// Move the keyboard selection down (wrapping); selects item 0 from none.
    pub fn key_down(&mut self) -> Option<usize> {
        if self.quit_confirm {
            self.quit_yes = false;
            return self.selected;
        }
        let next = match self.selected {
            Some(index) => (index + 1) % MainMenuAction::ALL.len(),
            None => 0,
        };
        self.selected = Some(next);
        Some(next)
    }

    /// Move the keyboard selection up (wrapping); selects the last item from
    /// none.
    pub fn key_up(&mut self) -> Option<usize> {
        if self.quit_confirm {
            self.quit_yes = true;
            return self.selected;
        }
        let next = match self.selected {
            Some(index) => (index + MainMenuAction::ALL.len() - 1) % MainMenuAction::ALL.len(),
            None => MainMenuAction::ALL.len() - 1,
        };
        self.selected = Some(next);
        Some(next)
    }

    /// Switch the Quit prompt selection between Yes and No. Returns the new
    /// Yes-selected value when the prompt is open.
    pub fn key_left_right(&mut self) -> Option<bool> {
        if !self.quit_confirm {
            return None;
        }
        self.quit_yes = !self.quit_yes;
        Some(self.quit_yes)
    }

    /// Activate the selected menu item, or the selected Quit prompt choice.
    pub fn key_enter(&mut self) -> Option<MainMenuAction> {
        if self.quit_confirm {
            return if self.quit_yes {
                self.confirm_quit_yes()
            } else {
                self.cancel_quit();
                None
            };
        }
        self.activate_selected()
    }

    /// Activate the currently selected main-menu item.
    pub fn activate_selected(&mut self) -> Option<MainMenuAction> {
        let index = self.selected?;
        let action = MainMenuAction::from_index(index)?;
        if action == MainMenuAction::Quit {
            self.quit_confirm = true;
            self.quit_yes = true;
            return None;
        }
        Some(action)
    }

    /// Confirm the open Quit prompt and return the Quit action.
    pub fn confirm_quit_yes(&mut self) -> Option<MainMenuAction> {
        if !self.quit_confirm {
            return None;
        }
        self.quit_confirm = false;
        self.quit_yes = true;
        self.selected = None;
        self.hovered = None;
        Some(MainMenuAction::Quit)
    }

    /// Close the Quit prompt without quitting. Returns true when it was open.
    pub fn cancel_quit(&mut self) -> bool {
        let was_open = self.quit_confirm;
        self.quit_confirm = false;
        self.quit_yes = true;
        was_open
    }
}
