//! Phase 6 P6.3 render3d scene integration for the game loop and replays.
//!
//! The app keeps one [`TerrainView`] per loaded map. It owns the level-aware
//! texture cache, terrain and `.ob` object meshes, cached character sprites,
//! loaded render3d HUD assets, and the selected camera for the renderer output
//! size. Rendering reuses the caller's [`Renderer`] so text UI overlays draw
//! on top of the full wave-2 scene in the same frame.
//!
//! Camera selection is deterministic:
//! - `--camera capture` selects `render3d::capture_camera()` for parity work;
//! - a loaded save `CAM` section supplies eye/target/roll when usable;
//! - otherwise the verified default new-level camera (`default_camera`) is
//!   used, including when an explicit save camera was requested but no usable
//!   save `CAM` is loaded.
//!
//! Explicit static preferences (`save`, `default`, `capture`, `auto`) keep
//! the selected pose for the lifetime of the loaded map. `follow` views are
//! updated from the app camera arbiter (`src/app/camera.rs`), including script
//! camera cuts/pans/centres and player controls.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::dialogue::ProfileRegistry;
use crate::entity::{Character, CharacterId, DoorId, DoorState, WorldPosition};
use crate::render3d::terrain::{fade_distance, signed_faded_shade};
use crate::render3d::{
    Camera, CharacterAnimationPose, CharacterPages, CharacterProfile, HudAssets, HudClickSparkle,
    HudComboButton, HudComboEditor, HudComboEditorAction, HudSidebar, HudSidebarAction, HudState,
    ObModel, ObjectMesh, ObjectRenderOptions, Projection, SpriteCache, SpriteQuad, TerrainMesh,
    TerrainRenderOptions, TerrainRenderStats, TextureCache, WATER_DRAW_STATE, WATER_PAGE,
    build_objects_with_models, build_objects_with_placements, build_terrain, build_water_mesh,
    capture_camera, compose_character_sprites_animated, default_camera, draw_hud, draw_object_mesh,
    draw_snow_overlay, load_models,
};
use crate::renderer::{
    Color, Rect, Renderer, TriangleBatch, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH, output_to_ui_point,
};
use crate::save::CameraSection;
use crate::session::GameSession;
use crate::text::TextRenderOptions;
use crate::world::{ObjectPlacement, PlayerStart, WorldMap};

use super::common::{
    compass_needle_from_session, hud_messages_from_session, hud_view_from_session,
    hud_visible_from_session, hud_weapon_from_session, world_markers_visible_from_session,
};
use super::interpolation::PresentationSample;
use super::parity::{action_sidebar_view, combo_editor_view};
use super::presentation::{
    EffectivePlacements, PresentationOverrides, draw_rain_overlay, draw_world_presentation_markers,
    effective_object_placements_with_overrides, snow_options_for_session, unmatched_door_markers,
    unmatched_door_markers_with_overrides,
};

/// Distance in world units (24.8 fixed units, 256 per cell) the follow
/// camera target must move before terrain/object meshes are rebuilt.
pub const FOLLOW_REBUILD_THRESHOLD: f32 = 128.0;

/// CLI camera preference (`--camera save|default|capture|follow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraPreference {
    /// Replay/headless default: use the loaded save `CAM` when present and
    /// usable, otherwise the default new-level camera.
    #[default]
    Auto,
    /// Prefer the loaded save `CAM`. Falls back to the default new-level
    /// camera when no usable save `CAM` is loaded.
    Save,
    /// Always use the default new-level camera, even when a save is loaded.
    Default,
    /// Use the calibrated wave-2 capture camera for parity checkpoints.
    Capture,
    /// Windowed-play follow camera centered on the player, built from the
    /// default camera geometry.
    Follow,
}

impl CameraPreference {
    /// Parse a CLI `--camera` value (`save`, `default`, `capture`, or `follow`).
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "save" => Some(Self::Save),
            "default" => Some(Self::Default),
            "capture" => Some(Self::Capture),
            "follow" => Some(Self::Follow),
            _ => None,
        }
    }
}

/// Where the active camera came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraSource {
    /// Camera built from the loaded save `CAM` section.
    Save,
    /// Verified default new-level camera (`default_camera`).
    Default,
    /// Explicit `--camera save` fallback because no usable `CAM` is loaded.
    DefaultNoSaveCamera,
    /// Calibrated `render3d::capture_camera()` parity pose.
    Capture,
    /// Default camera geometry translated to follow the player.
    Follow,
    /// Script camera pose resolved from `cam.dat` presets or named targets.
    Script,
}

/// Result of camera selection for one map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraDecision {
    /// Selected camera pose.
    pub camera: Camera,
    /// Source of the selected pose.
    pub source: CameraSource,
}

/// Build a usable camera from a save `CAM` section.
///
/// Returns `None` for non-finite/degenerate poses, including the all-zero
/// default section written by minimal synthetic saves.
pub fn camera_from_save_section(section: &CameraSection) -> Option<Camera> {
    let camera = Camera::from_camera_section(section);
    if !camera.is_valid() {
        return None;
    }
    let dx = camera.target[0] - camera.eye[0];
    let dy = camera.target[1] - camera.eye[1];
    let dz = camera.target[2] - camera.eye[2];
    if dx * dx + dy * dy + dz * dz <= 1e-8 {
        return None;
    }
    Some(camera)
}

/// Translate a base camera so its target sits at `player` world position
/// `(x, y, z)` in renderer world units, preserving the base eye-target
/// offset, orientation, height, roll, and zoom.
///
/// Formula: `offset = base.eye - base.target`; `target = player`;
/// `eye = target + offset`. Non-finite base fields are returned unchanged so
/// callers keep their safe fallback; non-finite player coordinates use the
/// base target component instead. Preserves yaw/pitch for player rotation.
pub fn follow_camera(base: Camera, player: [f32; 3]) -> Camera {
    if !base.is_valid() {
        return base;
    }
    let target = [
        if player[0].is_finite() {
            player[0]
        } else {
            base.target[0]
        },
        if player[1].is_finite() {
            player[1]
        } else {
            base.target[1]
        },
        if player[2].is_finite() {
            player[2]
        } else {
            base.target[2]
        },
    ];
    let eye = [
        target[0] + (base.eye[0] - base.target[0]),
        target[1] + (base.eye[1] - base.target[1]),
        target[2] + (base.eye[2] - base.target[2]),
    ];
    Camera {
        eye,
        target,
        roll: base.roll,
        zoom: base.zoom,
        yaw: base.yaw,
        pitch: base.pitch,
    }
}

/// Clamp a player follow point to the map's world rectangle and sample the
/// terrain height when available. Player `WorldPosition` X/Y are raw 24.8
/// fixed world units (`world coordinate = raw / 256 tiles * 256 units`), so
/// the raw values map directly to renderer world units.
pub fn follow_camera_for_position(base: Camera, world: &WorldMap, player: [f32; 3]) -> Camera {
    let (width, height) = world.dimensions();
    let max_x = width as f32 * 256.0;
    let max_y = height as f32 * 256.0;
    let x = if player[0].is_finite() {
        player[0].clamp(0.0, max_x)
    } else {
        base.target[0]
    };
    let y = if player[1].is_finite() {
        player[1].clamp(0.0, max_y)
    } else {
        base.target[1]
    };
    let z = world
        .height_at(x.round() as i32, y.round() as i32)
        .map(|height| height as f32)
        .or_else(|| player[2].is_finite().then_some(player[2]))
        .unwrap_or(base.target[2]);
    follow_camera(base, [x, y, z])
}

fn position_from_start(world: &WorldMap, start: &PlayerStart) -> [f32; 3] {
    let x = start
        .x
        .saturating_add(i32::from(start.size_a) / 2)
        .clamp(0, i32::from(u16::MAX));
    let y = start
        .y
        .saturating_add(i32::from(start.size_b) / 2)
        .clamp(0, i32::from(u16::MAX));
    let z = world.height_at(x, y).unwrap_or(0);
    [x as f32, y as f32, z as f32]
}

fn default_follow_position(world: &WorldMap) -> [f32; 3] {
    if let Some(start) = world.player_start() {
        return position_from_start(world, start);
    }
    if let Some(start) = world.entry_start() {
        return position_from_start(world, start);
    }
    let default = default_camera(world);
    default.target
}

fn character_world_position(world: &WorldMap, position: WorldPosition) -> [f32; 3] {
    let x = f32::from(position.x);
    let y = f32::from(position.y);
    let z = world
        .height_at(i32::from(position.x), i32::from(position.y))
        .map(|height| height as f32)
        .unwrap_or(position.z as f32);
    [x, y, z]
}

/// Signed character shade byte from `0x00543acc`: clamp the faded world-cell
/// lighting plus the signed ambient byte at `char+0xa9` (`unknown_a8 >> 8`).
/// `-128` suppresses the whole character in the original renderer.
fn character_world_shade(
    world: &WorldMap,
    camera: Camera,
    position: [f32; 3],
    unknown_a8: u32,
    fade: bool,
) -> i32 {
    let cx = (position[0] / 256.0).floor();
    let cy = (position[1] / 256.0).floor();
    let world_light = if cx >= 0.0 && cy >= 0.0 {
        world
            .cell(cx as u32, cy as u32)
            .map(|cell| {
                signed_faded_shade(
                    cell.lighting,
                    fade_distance(camera, position[0], position[1]),
                    fade,
                )
            })
            .unwrap_or(0)
    } else {
        0
    };
    let ambient = (((unknown_a8 >> 8) & 0xff) as u8 as i8) as i32;
    (world_light + ambient).clamp(-128, 127)
}

/// World position used to center the follow camera for `session`, or `None`
/// when no map/player `P` is available.
pub fn follow_position_for_session(world: &WorldMap, session: &GameSession) -> Option<[f32; 3]> {
    let player = session.entities().find_character_by_name("P")?;
    Some(character_world_position(world, player.position))
}

/// Follow pose centered on the session player using default camera geometry.
pub fn follow_camera_for_session(base: Camera, world: &WorldMap, session: &GameSession) -> Camera {
    match follow_position_for_session(world, session) {
        Some(position) => follow_camera_for_position(base, world, position),
        None => follow_camera_for_position(base, world, default_follow_position(world)),
    }
}

/// Screen-space hit radius for pointer target hover/click in 640x480 canvas
/// units.
pub const TARGET_SCREEN_RADIUS: f32 = 30.0;
/// Vertical offset from the projected feet anchor to the body center in
/// 640x480 canvas units.
pub const TARGET_SCREEN_Y_OFFSET: f32 = 28.0;

/// Resolve the living non-player character nearest to `pointer` in the 640x480
/// virtual canvas. Characters are projected from their world positions through
/// `camera` at the output `size` and converted back to canvas units, matching
/// [`super::common::cursor_to_canvas`] pointers. `radius` and
/// [`TARGET_SCREEN_Y_OFFSET`] are canvas units; tie-break is pixel distance
/// then character id.
///
/// This is an app-level approximation: the original uses cursor state and
/// world click tests (`docs/reference/manual-parity.md`), and exact screen
/// hit shapes are not decoded.
pub fn target_character_at_screen_position(
    session: &GameSession,
    world: Option<&WorldMap>,
    camera: Camera,
    size: (u32, u32),
    pointer: (f32, f32),
    radius: f32,
) -> Option<CharacterId> {
    target_character_at_screen_position_with_visuals(
        session, world, camera, size, pointer, radius, None,
    )
}

/// Same as [`target_character_at_screen_position`] with optional interpolated
/// character positions from the visual presentation sample. Exact/default
/// calls pass `None` and keep original behavior.
pub fn target_character_at_screen_position_with_visuals(
    session: &GameSession,
    world: Option<&WorldMap>,
    camera: Camera,
    size: (u32, u32),
    pointer: (f32, f32),
    radius: f32,
    visuals: Option<&PresentationSample>,
) -> Option<CharacterId> {
    if !pointer.0.is_finite() || !pointer.1.is_finite() || !radius.is_finite() || radius < 0.0 {
        return None;
    }
    let visuals = visuals.filter(|visuals| {
        world.is_none_or(|world| world.entry().level.eq_ignore_ascii_case(&visuals.map_key))
    });
    let mut best: Option<(f32, CharacterId)> = None;
    for character in session.entities().characters() {
        if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
            continue;
        }
        let position = visuals
            .and_then(|visuals| visuals.characters.get(&character.id))
            .map(|sample| sample.position)
            .unwrap_or_else(|| match world {
                Some(world) => character_world_position(world, character.position),
                None => [
                    f32::from(character.position.x),
                    f32::from(character.position.y),
                    character.position.z as f32,
                ],
            });
        let Some(anchor) = project_world_position(camera, size, position) else {
            continue;
        };
        let anchor = output_to_ui_point(anchor[0], anchor[1], size.0, size.1);
        let dx = anchor.0 - pointer.0;
        let dy = anchor.1 - TARGET_SCREEN_Y_OFFSET - pointer.1;
        let distance_sq = dx * dx + dy * dy;
        if distance_sq > radius * radius {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_distance, best_id)) => {
                distance_sq < best_distance
                    || (distance_sq == best_distance && character.id < best_id)
            }
        };
        if better {
            best = Some((distance_sq, character.id));
        }
    }
    best.map(|(_, id)| id)
}

/// Project one character ground position through `camera` for output `size`.
/// Returns `None` behind the near clip or for non-finite poses.
pub fn project_world_position(
    camera: Camera,
    size: (u32, u32),
    position: [f32; 3],
) -> Option<[f32; 2]> {
    if size.0 == 0 || size.1 == 0 || !camera.is_valid() {
        return None;
    }
    let camera = camera.rotated();
    let projection = Projection::for_output(camera, size.0, size.1);
    let point = projection.project(position[0], position[1], position[2])?;
    (point.sx.is_finite() && point.sy.is_finite()).then_some([point.sx, point.sy])
}

/// Screen-space margin outside the output rectangle where projected
/// characters are still drawn (their sprites extend above the feet anchor),
/// in 640x480 canvas units.
pub const CHARACTER_DRAW_MARGIN_X: f32 = 96.0;
/// Vertical draw margin for projected characters in 640x480 canvas units.
pub const CHARACTER_DRAW_MARGIN_Y: f32 = 128.0;

/// True when a projected feet anchor is within the draw margins for `size`.
pub fn projected_anchor_visible(size: (u32, u32), anchor: [f32; 2]) -> bool {
    let scale_x = size.0 as f32 / UI_CANVAS_WIDTH as f32;
    let scale_y = size.1 as f32 / UI_CANVAS_HEIGHT as f32;
    let margin_x = CHARACTER_DRAW_MARGIN_X * scale_x;
    let margin_y = CHARACTER_DRAW_MARGIN_Y * scale_y;
    anchor[0].is_finite()
        && anchor[1].is_finite()
        && anchor[0] >= -margin_x
        && anchor[0] <= size.0 as f32 + margin_x
        && anchor[1] >= -margin_y
        && anchor[1] <= size.1 as f32 + margin_y
}

/// True when a projected quad screen-space bounding rectangle intersects the
/// output rectangle expanded by the character draw margins.
pub fn projected_rect_visible(size: (u32, u32), bounds: Rect) -> bool {
    if !bounds.x.is_finite()
        || !bounds.y.is_finite()
        || !bounds.width.is_finite()
        || !bounds.height.is_finite()
    {
        return false;
    }
    let scale_x = size.0 as f32 / UI_CANVAS_WIDTH as f32;
    let scale_y = size.1 as f32 / UI_CANVAS_HEIGHT as f32;
    let margin_x = CHARACTER_DRAW_MARGIN_X * scale_x;
    let margin_y = CHARACTER_DRAW_MARGIN_Y * scale_y;
    bounds.right() >= -margin_x
        && bounds.x <= size.0 as f32 + margin_x
        && bounds.bottom() >= -margin_y
        && bounds.y <= size.1 as f32 + margin_y
}

/// Select the camera pose for `world` from the preference and optional save
/// `CAM` section. Pure and deterministic for tests.
pub fn select_camera(
    world: &WorldMap,
    save_camera: Option<&CameraSection>,
    preference: CameraPreference,
) -> CameraDecision {
    let saved = save_camera.and_then(camera_from_save_section);
    match preference {
        CameraPreference::Default => CameraDecision {
            camera: default_camera(world),
            source: CameraSource::Default,
        },
        CameraPreference::Capture => CameraDecision {
            camera: capture_camera(),
            source: CameraSource::Capture,
        },
        CameraPreference::Follow => CameraDecision {
            camera: follow_camera_for_position(
                default_camera(world),
                world,
                default_follow_position(world),
            ),
            source: CameraSource::Follow,
        },
        CameraPreference::Auto => match saved {
            Some(camera) => CameraDecision {
                camera,
                source: CameraSource::Save,
            },
            None => CameraDecision {
                camera: default_camera(world),
                source: CameraSource::Default,
            },
        },
        CameraPreference::Save => match saved {
            Some(camera) => CameraDecision {
                camera,
                source: CameraSource::Save,
            },
            None => CameraDecision {
                camera: default_camera(world),
                source: CameraSource::DefaultNoSaveCamera,
            },
        },
    }
}

/// Build the render3d HUD state from the live session.
///
/// Health and mana come from the player character. The enemy bar follows the
/// player's combat target or nearest engaged enemy, messages mirror active
/// `presentation.hud_messages`, the weapon box follows the held/equipped
/// inventory item, and the compass needle follows the player heading. All
/// lookups are read-only; `cursor` selects the software cursor position in
/// 640x480 canvas units (replay parity uses `CURSOR_DEST`).
pub fn hud_state_from_session(session: &GameSession, cursor: Option<[f32; 2]>) -> HudState {
    hud_state_from_session_with_sparkle(session, cursor, None)
}

/// Build the render3d HUD state with an optional movement-click sparkle. The
/// sparkle shares the HUD/cursor visibility gate: PhotoOn, `HideMouse`,
/// widescreen cutscenes, and dialogue speech/choices hide both.
pub fn hud_state_from_session_with_sparkle(
    session: &GameSession,
    cursor: Option<[f32; 2]>,
    sparkle: Option<HudClickSparkle>,
) -> HudState {
    let view = hud_view_from_session(session);
    let presentation = session.presentation();
    let weapon = hud_weapon_from_session(session);
    let active_combo = session.active_combo();
    let sidebar_view = action_sidebar_view(session.action_sidebar());
    let active_index = active_combo
        .as_ref()
        .map(|run| run.combo_index)
        .or_else(|| session.action_sidebar().selected_combo());
    let combo_buttons = session
        .combo_editor()
        .combos()
        .iter()
        .take(10)
        .enumerate()
        .map(|(index, _)| HudComboButton {
            label: if index == 9 {
                "0".to_owned()
            } else {
                (index + 1).to_string()
            },
            selected: active_index == Some(index),
            active: active_combo
                .as_ref()
                .is_some_and(|run| run.combo_index == index),
        })
        .collect();
    let sidebar = HudSidebar {
        category: sidebar_view.current_category.label().to_owned(),
        object: sidebar_view
            .current_object
            .clone()
            .unwrap_or_else(|| "-".to_owned()),
        actions: sidebar_view
            .actions
            .iter()
            .enumerate()
            .map(|(index, action)| HudSidebarAction {
                slot: (index < 5).then_some(index as u8),
                name: action.name.clone(),
                markers: action.markers.join(", "),
                selected: action.selected,
                enabled: action.enabled,
            })
            .collect(),
        combo_buttons,
    };
    let combo_editor = if session.combo_editor().open() {
        let editor = combo_editor_view(session.combo_editor());
        Some(HudComboEditor {
            title: editor.title,
            combo_name: editor.name,
            combo_names: editor.combo_names,
            current_combo: editor.current_combo,
            renaming: editor.renaming,
            name_buffer: editor.name_buffer,
            actions: editor
                .actions
                .into_iter()
                .map(|action| HudComboEditorAction {
                    index: action.index,
                    name: action.name,
                    markers: action.markers.join(", "),
                    selected: action.selected,
                    loop_start: action.loop_start,
                })
                .collect(),
            loop_start: editor.loop_start,
            footer: editor.footer,
        })
    } else {
        None
    };
    let cursor_visible = presentation.ui_toggles.mouse_visible && hud_visible_from_session(session);
    HudState {
        health: view.health,
        mana: view.mana,
        enemy_health: view.enemy_health,
        labels: true,
        slot_dots: true,
        weapon_sword: presentation.sword.presented_drawn(),
        weapon,
        messages: hud_messages_from_session(session),
        cursor: if cursor_visible { cursor } else { None },
        sparkle: if cursor_visible { sparkle } else { None },
        compass: true,
        compass_needle: compass_needle_from_session(session),
        sidebar: Some(sidebar),
        combo_editor,
        statuses: session
            .active_statuses("P")
            .into_iter()
            .map(|status| status.name)
            .collect(),
        afflictions: session.active_afflictions("P"),
    }
}

struct CharacterSetup {
    profile_dir: PathBuf,
    rotation: f32,
    elevation: f32,
    /// Reference capture feet anchor in 640x480 canvas units, converted to a
    /// world ground point for static camera modes.
    anchor: [f32; 2],
}

/// Pick the profile for the visible static-camera character. Prefers the
/// reference capture player model (`data/PCStage1/PCStage1`, matching
/// `captures/original/map-eriv.png`), then the level's `Brigand1` profile and
/// finally `Hammer`. Returns `None` when no profile exists (for example
/// synthetic fixtures).
fn default_character_setup(world: &WorldMap) -> Option<CharacterSetup> {
    let level_dir = world.level_dir();
    if let Some(data_dir) = level_dir
        .ancestors()
        .map(|ancestor| ancestor.join("data"))
        .find(|candidate| candidate.is_dir())
    {
        let pc_profile = data_dir.join("PCStage1").join("PCStage1");
        if pc_profile.is_dir() {
            return Some(CharacterSetup {
                profile_dir: pc_profile,
                // The reference capture camera looks east from the player's
                // front; the visible player faces the camera (west).
                rotation: std::f32::consts::PI,
                elevation: 1.9635,
                anchor: [267.0, 293.0],
            });
        }
    }
    let mut subdirs: Vec<PathBuf> = fs::read_dir(level_dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    subdirs.sort();
    for subdir in subdirs {
        for profile in ["Brigand1", "Hammer"] {
            let profile_dir = subdir.join(profile);
            if !profile_dir.is_dir() {
                continue;
            }
            return Some(CharacterSetup {
                profile_dir,
                // Static reference camera sees the character's front.
                rotation: std::f32::consts::PI,
                elevation: 1.9635,
                anchor: [267.0, 293.0],
            });
        }
    }
    None
}

/// Legacy `.ty7` lookup elevation constant retained for the animation pose
/// input interface; world-space frame elevation derives from the part bone
/// direction and camera eye.
pub const FOLLOW_CHARACTER_ELEVATION: f32 = 1.9635;

/// One resolved `.ty7` profile directory and its page source directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterProfileLocation {
    /// Profile folder name as stored on disk (for example `AllisHam`).
    pub folder: String,
    /// Directory containing the profile `.ty7` parts and parameter files.
    pub dir: PathBuf,
    /// Directory containing `b16s.b16` or `tpageNN.b16` pages for the profile.
    pub pages_dir: PathBuf,
}

/// Case-insensitive index of the `.ty7` profile directories available to one
/// map (level code folders under `levels/<level>/`) and the global player
/// model folders under `data/PCStage*`.
#[derive(Debug, Clone, Default)]
pub struct CharacterProfileIndex {
    entries: BTreeMap<String, CharacterProfileLocation>,
}

impl CharacterProfileIndex {
    /// Scan profile directories for `world`'s level directory and global
    /// `data/PCStage*` model folders. Duplicate folder names prefer the first
    /// code directory whose name starts with `level_code`, else sorted order
    /// (`ER1` before `ER2` for `eriv`).
    pub fn scan(data_root: &Path, level_dir: &Path, level_code: &str) -> Self {
        let mut entries = BTreeMap::new();
        let code_lower = level_code.trim().to_ascii_lowercase();
        let mut code_dirs: Vec<PathBuf> = fs::read_dir(level_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        code_dirs.sort_by(|left, right| {
            let left_name = left
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let right_name = right
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let left_preferred = !code_lower.is_empty() && left_name.starts_with(&code_lower);
            let right_preferred = !code_lower.is_empty() && right_name.starts_with(&code_lower);
            right_preferred
                .cmp(&left_preferred)
                .then_with(|| left_name.cmp(&right_name))
        });
        for code_dir in code_dirs {
            let mut profile_dirs: Vec<PathBuf> = fs::read_dir(&code_dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| is_ty7_profile_dir(path))
                .collect();
            profile_dirs.sort();
            for profile_dir in profile_dirs {
                insert_profile_location(&mut entries, &profile_dir, &code_dir);
            }
        }
        let data_dir = data_root.join("data");
        let mut global_dirs: Vec<PathBuf> = fs::read_dir(&data_dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.to_ascii_lowercase().starts_with("pcstage"))
            })
            .collect();
        global_dirs.sort();
        for outer in global_dirs {
            let mut profile_dirs = Vec::new();
            if is_ty7_profile_dir(&outer) {
                profile_dirs.push(outer.clone());
            }
            if let Ok(children) = fs::read_dir(&outer) {
                for child in children.flatten() {
                    let path = child.path();
                    if path.is_dir() && is_ty7_profile_dir(&path) {
                        profile_dirs.push(path);
                    }
                }
            }
            profile_dirs.sort();
            for profile_dir in profile_dirs {
                insert_profile_location(&mut entries, &profile_dir, &outer);
            }
        }
        Self { entries }
    }

    /// Number of indexed profile directories.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no profiles were indexed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Indexed profile folders in case-folded order.
    pub fn profiles(&self) -> impl Iterator<Item = &CharacterProfileLocation> {
        self.entries.values()
    }

    /// Exact case-insensitive profile folder lookup.
    pub fn lookup(&self, name: &str) -> Option<&CharacterProfileLocation> {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        self.entries.get(&key)
    }
}

fn is_ty7_profile_dir(dir: &Path) -> bool {
    let Ok(read) = fs::read_dir(dir) else {
        return false;
    };
    read.flatten().any(|entry| {
        let path = entry.path();
        path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ty7"))
    })
}

fn insert_profile_location(
    entries: &mut BTreeMap<String, CharacterProfileLocation>,
    profile_dir: &Path,
    pages_dir: &Path,
) {
    let Some(folder) = profile_dir
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
    else {
        return;
    };
    let key = folder.to_ascii_lowercase();
    entries
        .entry(key)
        .or_insert_with(|| CharacterProfileLocation {
            folder,
            dir: profile_dir.to_path_buf(),
            pages_dir: pages_dir.to_path_buf(),
        });
}

fn profile_for_suffix<'a>(
    index: &'a CharacterProfileIndex,
    model: &str,
) -> Option<&'a CharacterProfileLocation> {
    let (_, suffix) = model.rsplit_once('_')?;
    index.lookup(suffix)
}

fn profile_for_category<'a>(
    index: &'a CharacterProfileIndex,
    model: &str,
) -> Option<&'a CharacterProfileLocation> {
    let (prefix, _) = model.split_once('_')?;
    let lower = prefix.trim().to_ascii_lowercase();
    let mut keys = vec![lower.clone()];
    if lower.len() > 1 {
        keys.push(lower[1..].to_owned());
    }
    for key in keys {
        if key.len() < 4 {
            continue;
        }
        let mut matches: Vec<&CharacterProfileLocation> = index
            .entries
            .values()
            .filter(|location| {
                location
                    .folder
                    .to_ascii_lowercase()
                    .starts_with(key.as_str())
            })
            .collect();
        if matches.is_empty() {
            continue;
        }
        let preferred = format!("{key}1");
        if let Some(found) = matches
            .iter()
            .find(|location| location.folder.eq_ignore_ascii_case(&preferred))
        {
            return Some(*found);
        }
        matches.sort_by(|left, right| {
            left.folder
                .to_ascii_lowercase()
                .cmp(&right.folder.to_ascii_lowercase())
        });
        return Some(matches[0]);
    }
    None
}

fn profile_for_prefix<'a>(
    index: &'a CharacterProfileIndex,
    model: &str,
) -> Option<&'a CharacterProfileLocation> {
    let lower = model.trim().to_ascii_lowercase();
    if lower.len() < 5 {
        return None;
    }
    index
        .entries
        .values()
        .filter(|location| {
            let folder = location.folder.to_ascii_lowercase();
            folder.starts_with(&lower) || (folder.len() >= 5 && lower.starts_with(&folder))
        })
        .min_by(|left, right| {
            left.folder
                .to_ascii_lowercase()
                .cmp(&right.folder.to_ascii_lowercase())
        })
}

/// Resolve the `.ty7` profile location for one character.
///
/// The player (`P`) prefers `player_model` (`SetPCModel`) before character
/// data. Other characters use their character profile name, actor-model
/// profile name, and script ID. Each candidate is matched by exact folder
/// name, then by the suffix after `_` (`Mcitizen_AllisHam` -> `AllisHam`),
/// then through `cinfo.dat` profile speaker/model mappings (`mbrigand_wuss`
/// -> `Brigand1`), then deterministic category/prefix matches.
pub fn resolve_character_profile(
    index: &CharacterProfileIndex,
    profiles: &ProfileRegistry,
    script_id: &str,
    profile: &str,
    actor_model_profile: &str,
    player_model: Option<&str>,
) -> Option<CharacterProfileLocation> {
    let is_player = script_id.eq_ignore_ascii_case("P");
    let mut direct = Vec::new();
    let mut push_direct = |value: &str| {
        let value = value.trim();
        if !value.is_empty()
            && !direct
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(value))
        {
            direct.push(value.to_owned());
        }
    };
    if is_player {
        if let Some(model) = player_model {
            push_direct(model);
        }
    }
    push_direct(profile);
    push_direct(actor_model_profile);
    push_direct(script_id);

    let mut speakers = Vec::new();
    let mut push_speaker = |key: &str| {
        let key = key.trim();
        if key.is_empty() {
            return;
        }
        let Some(profile) = profiles
            .profile_for_character(key)
            .or_else(|| profiles.profile(key))
        else {
            return;
        };
        let Some(speaker) = profile.speaker.as_deref() else {
            return;
        };
        let speaker = speaker.trim();
        if !speaker.is_empty()
            && speaker != "#"
            && !speakers
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(speaker))
        {
            speakers.push(speaker.to_owned());
        }
    };
    push_speaker(script_id);
    push_speaker(profile);
    push_speaker(actor_model_profile);
    if is_player {
        if let Some(model) = player_model {
            push_speaker(model);
        }
    }

    let candidates: Vec<&String> = direct.iter().chain(speakers.iter()).collect();
    for candidate in &candidates {
        if let Some(found) = index.lookup(candidate) {
            return Some(found.clone());
        }
    }
    for candidate in &candidates {
        if let Some(found) = profile_for_suffix(index, candidate) {
            return Some(found.clone());
        }
    }
    for candidate in direct.iter().chain(speakers.iter()) {
        if let Some(found) = profile_for_category(index, candidate) {
            return Some(found.clone());
        }
    }
    for candidate in &candidates {
        if let Some(found) = profile_for_prefix(index, candidate) {
            return Some(found.clone());
        }
    }
    None
}

/// Resolve the `.ty7` profile location for a live session character, honoring
/// the session `SetPCModel`/`player_model` override for the player `P`.
pub fn resolve_profile_for_character(
    index: &CharacterProfileIndex,
    session: &GameSession,
    character: &Character,
) -> Option<CharacterProfileLocation> {
    resolve_character_profile(
        index,
        session.dialogue().profiles(),
        &character.script_id,
        &character.profile,
        &character.actor_model.profile_name,
        session.presentation().player_model.as_deref(),
    )
}

/// Per-map wave-2 scene resources built from the active [`WorldMap`] and data
/// root.
///
/// Reuses the app's [`Renderer`] and retains uploaded page, sprite, and HUD
/// textures for every frame until [`TerrainView::release`] is called or the
/// map changes. Terrain failure is reported as `Err` for the caller's
/// fallback. Object, sprite, and HUD failures degrade to terrain-only or
/// text-HUD behavior and are listed by [`TerrainView::warnings`].
pub struct TerrainView {
    data_root: PathBuf,
    camera: Camera,
    camera_source: CameraSource,
    size: (u32, u32),
    terrain_mesh: TerrainMesh,
    object_mesh: ObjectMesh,
    object_mesh_is_dynamic: bool,
    object_options: ObjectRenderOptions,
    object_models: Option<BTreeMap<String, ObModel>>,
    dynamic_object_mesh: Option<ObjectMesh>,
    dynamic_object_key: Option<u64>,
    scene_used_visuals: bool,
    cart_origins: BTreeMap<i32, (i32, i32)>,
    unmatched_door_baseline: BTreeMap<String, (DoorState, f32)>,
    cache: TextureCache,
    character_cache: Option<SpriteCache>,
    character_quads: Vec<SpriteQuad>,
    /// Follow mode resolves and caches per-character `.ty7` profiles.
    profile_index: Option<CharacterProfileIndex>,
    follow_profile_cache: BTreeMap<PathBuf, Result<CharacterProfile, String>>,
    follow_sprite_caches: BTreeMap<PathBuf, SpriteCache>,
    follow_page_errors: BTreeMap<PathBuf, String>,
    hud_assets: Option<HudAssets>,
    warnings: Vec<String>,
    follow_rebuilds: u32,
    last_rebuild_micros: u64,
    /// Player-controlled camera rotation (yaw/pitch in radians).
    /// Applied to the base camera when rebuilding the follow view.
    camera_yaw: f32,
    camera_pitch: f32,
}

impl TerrainView {
    /// Build/load wave-2 scene resources for `world` into `renderer`'s current
    /// output size. Terrain failures (missing palette, unreadable/invalid
    /// level or global page, renderer upload error) return a clear message and
    /// release partial uploads so callers can fall back to the old world
    /// preview.
    pub fn prepare(
        renderer: &mut Renderer,
        data_root: &Path,
        world: &WorldMap,
        save_camera: Option<&CameraSection>,
        preference: CameraPreference,
    ) -> Result<Self, String> {
        Self::prepare_with_options(
            renderer,
            data_root,
            world,
            save_camera,
            preference,
            TextRenderOptions::default(),
        )
    }

    /// Build a terrain view with explicit opt-in HUD text readability options.
    pub fn prepare_with_options(
        renderer: &mut Renderer,
        data_root: &Path,
        world: &WorldMap,
        save_camera: Option<&CameraSection>,
        preference: CameraPreference,
        text_options: TextRenderOptions,
    ) -> Result<Self, String> {
        let decision = select_camera(world, save_camera, preference);
        Self::prepare_with_camera(
            renderer,
            data_root,
            world,
            decision.camera,
            decision.source,
            text_options,
        )
    }

    /// Build a windowed follow-camera view centered on the session player.
    /// Uses default camera geometry translated to the player world position.
    pub fn prepare_following(
        renderer: &mut Renderer,
        data_root: &Path,
        world: &WorldMap,
        session: &GameSession,
    ) -> Result<Self, String> {
        Self::prepare_following_with_options(
            renderer,
            data_root,
            world,
            session,
            TextRenderOptions::default(),
        )
    }

    /// Build a follow-camera view with explicit HUD text readability options.
    pub fn prepare_following_with_options(
        renderer: &mut Renderer,
        data_root: &Path,
        world: &WorldMap,
        session: &GameSession,
        text_options: TextRenderOptions,
    ) -> Result<Self, String> {
        let camera = follow_camera_for_session(default_camera(world), world, session);
        Self::prepare_with_camera(
            renderer,
            data_root,
            world,
            camera,
            CameraSource::Follow,
            text_options,
        )
    }

    fn prepare_with_camera(
        renderer: &mut Renderer,
        data_root: &Path,
        world: &WorldMap,
        camera: Camera,
        camera_source: CameraSource,
        text_options: TextRenderOptions,
    ) -> Result<Self, String> {
        let (width, height) = renderer.output_size();
        if width == 0 || height == 0 {
            return Err(format!("invalid terrain output size {width}x{height}"));
        }
        let terrain_options = TerrainRenderOptions {
            width,
            height,
            rgb565_output: false,
            ..TerrainRenderOptions::default()
        };
        let terrain_mesh = build_terrain(world, camera, (width, height), &terrain_options);
        let mut cache = TextureCache::for_level(data_root, world.level_dir(), false)
            .map_err(|error| format!("cannot load terrain palette or level pages: {error}"))?;
        for batch in &terrain_mesh.batches {
            if let Err(error) = cache.upload_page(renderer, data_root, batch.page) {
                cache.release(renderer);
                return Err(format!(
                    "cannot load terrain texture page {}: {error}",
                    batch.page
                ));
            }
        }

        let mut warnings = Vec::new();

        // Wave-2 `.ob` object pass (best effort: a missing model keeps the
        // terrain view playable and reports one warning).
        let object_options = ObjectRenderOptions {
            width,
            height,
            shade: terrain_options.shade,
            ..ObjectRenderOptions::default()
        };
        let mut object_models = None;
        let object_mesh = match load_models(world.level_dir(), world.objects(), &BTreeMap::new()) {
            Ok(models) => {
                let mesh = build_objects_with_models(world, camera, &models, &object_options);
                let mut pages_ok = true;
                for batch in &mesh.batches {
                    if let Err(error) = cache.upload_page(renderer, data_root, batch.page) {
                        warnings.push(format!(
                            "render3d object texture page {} unavailable: {error}; objects skipped",
                            batch.page
                        ));
                        pages_ok = false;
                        break;
                    }
                }
                if pages_ok {
                    object_models = Some(models);
                    mesh
                } else {
                    ObjectMesh::default()
                }
            }
            Err(error) => {
                warnings.push(format!(
                    "render3d objects unavailable: {error}; objects skipped"
                ));
                ObjectMesh::default()
            }
        };

        // Static/replay camera modes keep the documented fixed Brigand1
        // placeholder composition byte-identical. Follow mode resolves each
        // living character's own `.ty7` profile lazily during draw.
        let mut character_cache = None;
        let mut character_quads = Vec::new();
        let mut profile_index = None;
        if camera_source == CameraSource::Follow {
            profile_index = Some(CharacterProfileIndex::scan(
                data_root,
                world.level_dir(),
                &world.entry().code,
            ));
        } else if let Some(setup) = default_character_setup(world) {
            match CharacterProfile::load(&setup.profile_dir) {
                Ok(profile) => {
                    // Convert the reference capture feet anchor from 640x480
                    // canvas units to a world ground point. Character part
                    // size then follows the world-space skeleton and camera
                    // projection instead of a fixed screen pixel height.
                    let rotated_camera = camera.rotated();
                    let projection = Projection::for_output(rotated_camera, width, height);
                    let ground_z = world
                        .height_at(
                            camera.target[0].round() as i32,
                            camera.target[1].round() as i32,
                        )
                        .map(|height| height as f32)
                        .unwrap_or(camera.target[2]);
                    let anchor_x = setup.anchor[0] * width as f32 / UI_CANVAS_WIDTH as f32;
                    let anchor_y = setup.anchor[1] * height as f32 / UI_CANVAS_HEIGHT as f32;
                    let world_position = projection
                        .invert_on_height_plane(anchor_x, anchor_y, ground_z)
                        .unwrap_or(camera.target);
                    let mut pose = CharacterAnimationPose::idle(setup.rotation, setup.elevation);
                    pose.shade = character_world_shade(world, camera, world_position, 0, true);
                    let quads = compose_character_sprites_animated(
                        &profile,
                        &pose,
                        world_position,
                        camera,
                        (width, height),
                    );
                    if !quads.is_empty() {
                        match CharacterPages::load_for_profile(&setup.profile_dir) {
                            Ok(pages) => {
                                character_quads = quads;
                                character_cache = Some(SpriteCache::from_pages(pages));
                            }
                            Err(error) => warnings.push(format!(
                                "render3d character pages unavailable: {error}; character sprites skipped"
                            )),
                        }
                    }
                }
                Err(error) => warnings.push(format!(
                    "render3d character profile unavailable: {error}; character sprites skipped"
                )),
            }
        }

        // Wave-2 HUD/cursor. When unavailable, callers draw the existing text
        // HUD overlay instead so the screen does not double-draw.
        let hud_assets = match HudAssets::load_with_options(renderer, data_root, text_options) {
            Ok(assets) => Some(assets),
            Err(error) => {
                warnings.push(format!(
                    "render3d HUD assets unavailable: {error}; using text HUD overlay"
                ));
                None
            }
        };

        Ok(Self {
            data_root: data_root.to_path_buf(),
            camera,
            camera_source,
            size: (width, height),
            terrain_mesh,
            object_mesh,
            object_mesh_is_dynamic: false,
            object_options: object_options.clone(),
            object_models,
            dynamic_object_mesh: None,
            dynamic_object_key: None,
            scene_used_visuals: false,
            cart_origins: BTreeMap::new(),
            unmatched_door_baseline: BTreeMap::new(),
            cache,
            character_cache,
            character_quads,
            profile_index,
            follow_profile_cache: BTreeMap::new(),
            follow_sprite_caches: BTreeMap::new(),
            follow_page_errors: BTreeMap::new(),
            hud_assets,
            warnings,
            follow_rebuilds: 0,
            last_rebuild_micros: 0,
            camera_yaw: 0.0,
            camera_pitch: 0.0,
        })
    }

    /// Re-center the follow camera on the session player and rebuild terrain
    /// and object meshes when the camera target moved by at least
    /// [`FOLLOW_REBUILD_THRESHOLD`] world units. Existing cached texture pages
    /// are reused; only pages needed by the new mesh are uploaded. On failure
    /// the previous meshes/camera stay active and a warning is logged.
    /// Returns `true` when a rebuild happened.
    pub fn update_follow_camera(
        &mut self,
        renderer: &mut Renderer,
        world: &WorldMap,
        session: &GameSession,
    ) -> bool {
        if self.camera_source != CameraSource::Follow {
            return false;
        }
        let target_camera = follow_camera_for_session(default_camera(world), world, session);
        // Preserve and apply player camera rotation.
        let target_camera = target_camera
            .with_yaw(self.camera_yaw)
            .with_pitch(self.camera_pitch);
        let dx = target_camera.target[0] - self.camera.target[0];
        let dy = target_camera.target[1] - self.camera.target[1];
        let moved = dx * dx + dy * dy >= FOLLOW_REBUILD_THRESHOLD * FOLLOW_REBUILD_THRESHOLD;
        let rotated = (target_camera.yaw - self.camera.yaw).abs() > 1e-6
            || (target_camera.pitch - self.camera.pitch).abs() > 1e-6
            || (target_camera.roll - self.camera.roll).abs() > 1e-6
            || (target_camera.zoom - self.camera.zoom).abs() > 1e-6;
        if !moved && !rotated {
            return false;
        }
        self.rebuild_camera_mesh(renderer, world, target_camera)
    }

    /// Apply a presentation-interpolated camera pose without the follow
    /// 128-unit threshold. Used only by the windowed interpolated draw path
    /// so the terrain/object meshes match the visual camera every frame.
    pub fn apply_presentation_camera(
        &mut self,
        renderer: &mut Renderer,
        world: &WorldMap,
        target_camera: Camera,
        source: CameraSource,
    ) -> bool {
        self.apply_presentation_camera_with_placements(renderer, world, target_camera, source, None)
    }

    fn apply_presentation_camera_with_placements(
        &mut self,
        renderer: &mut Renderer,
        world: &WorldMap,
        target_camera: Camera,
        source: CameraSource,
        dynamic_placements: Option<&[ObjectPlacement]>,
    ) -> bool {
        if self.camera == target_camera {
            if self.camera_source != source {
                self.camera_source = source;
                return true;
            }
            return false;
        }
        if self.rebuild_camera_mesh_with_placements(
            renderer,
            world,
            target_camera,
            dynamic_placements,
        ) {
            self.camera_source = source;
            return true;
        }
        false
    }

    /// True when the last scene draw used the interpolated presentation path
    /// (false after a camera rebuild failure fallback to exact cached state).
    pub fn last_scene_used_visuals(&self) -> bool {
        self.scene_used_visuals
    }

    /// Apply an arbiter-resolved camera pose. Follow poses keep the existing
    /// 128-unit movement threshold and rotation/zoom rebuild triggers; script
    /// camera changes rebuild immediately so cuts and pan interpolation render.
    pub fn apply_camera(
        &mut self,
        renderer: &mut Renderer,
        world: &WorldMap,
        target_camera: Camera,
        source: CameraSource,
    ) -> bool {
        let same_source = self.camera_source == source;
        let same_pose = self.camera == target_camera;
        if same_source && same_pose {
            return false;
        }
        if source == CameraSource::Follow && same_source {
            let dx = target_camera.target[0] - self.camera.target[0];
            let dy = target_camera.target[1] - self.camera.target[1];
            let moved = dx * dx + dy * dy >= FOLLOW_REBUILD_THRESHOLD * FOLLOW_REBUILD_THRESHOLD;
            let rotated = (target_camera.yaw - self.camera.yaw).abs() > 1e-6
                || (target_camera.pitch - self.camera.pitch).abs() > 1e-6
                || (target_camera.roll - self.camera.roll).abs() > 1e-6
                || (target_camera.zoom - self.camera.zoom).abs() > 1e-6;
            if !moved && !rotated {
                return false;
            }
            return self.rebuild_camera_mesh(renderer, world, target_camera);
        }
        if same_pose {
            self.camera_source = source;
            return false;
        }
        if self.rebuild_camera_mesh(renderer, world, target_camera) {
            self.camera_source = source;
            return true;
        }
        false
    }

    fn rebuild_camera_mesh(
        &mut self,
        renderer: &mut Renderer,
        world: &WorldMap,
        target_camera: Camera,
    ) -> bool {
        self.rebuild_camera_mesh_with_placements(renderer, world, target_camera, None)
    }

    fn rebuild_camera_mesh_with_placements(
        &mut self,
        renderer: &mut Renderer,
        world: &WorldMap,
        target_camera: Camera,
        dynamic_placements: Option<&[ObjectPlacement]>,
    ) -> bool {
        let started = Instant::now();
        let (width, height) = self.size;
        let terrain_options = TerrainRenderOptions {
            width,
            height,
            rgb565_output: false,
            ..TerrainRenderOptions::default()
        };
        let terrain_mesh = build_terrain(world, target_camera, self.size, &terrain_options);
        let object_options = ObjectRenderOptions {
            width,
            height,
            shade: terrain_options.shade,
            ..ObjectRenderOptions::default()
        };
        let object_mesh = if let Some(models) = self.object_models.as_ref() {
            match dynamic_placements {
                Some(placements) => build_objects_with_placements(
                    world,
                    target_camera,
                    models,
                    placements,
                    &object_options,
                ),
                None => build_objects_with_models(world, target_camera, models, &object_options),
            }
        } else {
            ObjectMesh::default()
        };
        for page in terrain_mesh
            .batches
            .iter()
            .map(|batch| batch.page)
            .chain(object_mesh.batches.iter().map(|batch| batch.page))
        {
            if let Err(error) = self.cache.upload_page(renderer, &self.data_root, page) {
                let message = format!(
                    "render3d follow camera rebuild skipped: cannot upload texture page {page}: {error}"
                );
                eprintln!("warning: {message}");
                self.warnings.push(message);
                return false;
            }
        }
        self.camera = target_camera;
        self.terrain_mesh = terrain_mesh;
        self.object_mesh = object_mesh;
        self.object_mesh_is_dynamic = dynamic_placements.is_some();
        self.dynamic_object_mesh = None;
        self.dynamic_object_key = dynamic_placements.map(presentation_placement_key);
        self.follow_rebuilds = self.follow_rebuilds.saturating_add(1);
        self.last_rebuild_micros = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        true
    }

    /// Rebuild only the attached base object mesh at the cached camera when a
    /// previously dynamic object mesh no longer matches current placements.
    fn rebuild_base_object_mesh_at_camera(&mut self, world: &WorldMap) -> bool {
        let Some(models) = self.object_models.as_ref() else {
            self.object_mesh = ObjectMesh::default();
            self.object_mesh_is_dynamic = false;
            return true;
        };
        self.object_mesh =
            build_objects_with_models(world, self.camera, models, &self.object_options);
        self.object_mesh_is_dynamic = false;
        true
    }

    /// Number of completed follow-camera rebuilds since preparation.
    pub fn follow_rebuilds(&self) -> u32 {
        self.follow_rebuilds
    }

    /// Duration of the most recent follow-camera rebuild in microseconds.
    pub fn last_rebuild_micros(&self) -> u64 {
        self.last_rebuild_micros
    }

    /// Number of terrain/object texture pages currently uploaded in the
    /// level cache (pages are reused across follow rebuilds).
    pub fn uploaded_terrain_pages(&self) -> usize {
        self.cache.len()
    }

    /// Active terrain camera.
    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Where the active camera came from.
    pub fn camera_source(&self) -> CameraSource {
        self.camera_source
    }

    /// Current camera yaw (horizontal rotation around target, radians).
    pub fn camera_yaw(&self) -> f32 {
        self.camera_yaw
    }

    /// Current camera pitch (vertical rotation around target, radians).
    pub fn camera_pitch(&self) -> f32 {
        self.camera_pitch
    }

    /// Add to camera yaw (radians). Triggers a follow-camera rebuild on next
    /// update if the camera source is Follow.
    pub fn add_camera_yaw(&mut self, delta: f32) {
        self.camera_yaw += delta;
    }

    /// Add to camera pitch (radians). Triggers a follow-camera rebuild on next
    /// update if the camera source is Follow.
    pub fn add_camera_pitch(&mut self, delta: f32) {
        self.camera_pitch = (self.camera_pitch + delta).clamp(-1.5, 1.5);
    }

    /// Renderer output size the scene was built for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Terrain mesh coverage statistics.
    pub fn stats(&self) -> &TerrainRenderStats {
        &self.terrain_mesh.stats
    }

    /// True when render3d HUD assets loaded and the scene draws the original
    /// HUD/cursor composition.
    pub fn render3d_hud_enabled(&self) -> bool {
        self.hud_assets.is_some()
    }

    /// Non-fatal degradation warnings collected during preparation.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Draw the wave-2 scene (terrain, objects, character sprites, snow, and
    /// render3d HUD/cursor when available) into the current renderer frame.
    ///
    /// Snow uses the session tick for deterministic variation; replay capture
    /// at tick 100 matches the reference `SnowOptions::default()` tick.
    pub fn draw_scene(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
        cursor: Option<[f32; 2]>,
    ) -> Result<(), String> {
        self.draw_scene_with_sparkle(renderer, session, cursor, None)
    }

    /// Same as [`Self::draw_scene`], with an optional movement-click sparkle
    /// drawn at the clicked ground point by the HUD/cursor pass.
    pub fn draw_scene_with_sparkle(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
        cursor: Option<[f32; 2]>,
        sparkle: Option<HudClickSparkle>,
    ) -> Result<(), String> {
        self.draw_scene_impl(renderer, session, cursor, sparkle, None)
    }

    /// Additive window-only draw path that renders characters, camera, doors,
    /// and carts from an interpolated [`PresentationSample`]. The exact
    /// [`Self::draw_scene`] and [`Self::draw_scene_with_sparkle`] paths stay
    /// unchanged for replay, headless, and parity frames.
    pub fn draw_scene_interpolated(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
        cursor: Option<[f32; 2]>,
        sparkle: Option<HudClickSparkle>,
        visuals: &PresentationSample,
    ) -> Result<(), String> {
        self.draw_scene_impl(renderer, session, cursor, sparkle, Some(visuals))
    }

    fn draw_scene_impl(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
        cursor: Option<[f32; 2]>,
        sparkle: Option<HudClickSparkle>,
        visuals: Option<&PresentationSample>,
    ) -> Result<(), String> {
        let size = renderer.output_size();
        if size != self.size {
            return Err(format!(
                "terrain view was built for {}x{}, renderer output is {}x{}",
                self.size.0, self.size.1, size.0, size.1
            ));
        }

        let mut active_visuals = visuals.filter(|visuals| {
            session
                .map()
                .is_some_and(|world| world.entry().level.eq_ignore_ascii_case(&visuals.map_key))
        });
        self.scene_used_visuals = false;
        let mut door_ratio_map: BTreeMap<DoorId, f32> = BTreeMap::new();
        let mut cart_position_map: BTreeMap<i32, [f32; 2]> = BTreeMap::new();
        if let Some(visuals) = active_visuals {
            for (id, door) in &visuals.doors {
                door_ratio_map.insert(*id, door.closed_ratio);
            }
            for (id, cart) in &visuals.carts {
                if let Some(position) = cart.position {
                    cart_position_map.insert(*id, position);
                }
            }
        }
        let mut visual_overrides = active_visuals.map(|_| PresentationOverrides {
            door_closed_ratios: Some(&door_ratio_map),
            cart_positions: Some(&cart_position_map),
        });
        let mut effective = self.effective_placements_for(session, visual_overrides.as_ref());
        if let Some(visuals) = active_visuals {
            if let Some(world) = session.map() {
                let camera_update_needed =
                    self.camera != visuals.camera || self.camera_source != visuals.camera_source;
                let dynamic_placements = effective
                    .as_ref()
                    .filter(|effective| effective.changed)
                    .map(|effective| effective.placements.as_slice());
                if camera_update_needed
                    && !self.apply_presentation_camera_with_placements(
                        renderer,
                        world,
                        visuals.camera,
                        visuals.camera_source,
                        dynamic_placements,
                    )
                {
                    // Mesh rebuild/upload failed: fall back to the exact cached
                    // camera/meshes and live session state for this frame so
                    // terrain, characters, and markers stay consistent.
                    active_visuals = None;
                    door_ratio_map.clear();
                    cart_position_map.clear();
                    visual_overrides = None;
                    effective = self.effective_placements_for(session, None);
                }
            }
        }
        self.scene_used_visuals = active_visuals.is_some();

        // Terrain batches.
        for batch in &self.terrain_mesh.batches {
            if batch.vertices.is_empty() {
                continue;
            }
            let Some(texture) = self.cache.texture(batch.page) else {
                return Err(format!(
                    "terrain texture page {} was not uploaded",
                    batch.page
                ));
            };
            let triangles =
                TriangleBatch::new(Some(texture), batch.vertices.clone()).with_filter(batch.filter);
            renderer
                .draw_world_triangles(&triangles)
                .map_err(|error| format!("terrain draw failed: {error}"))?;
        }

        let mut use_dynamic_object_mesh = false;
        if let Some(effective) = effective.as_ref() {
            if effective.changed {
                let key = presentation_placement_key(&effective.placements);
                if self.dynamic_object_key != Some(key) {
                    if let (Some(world), Some(models)) =
                        (session.map(), self.object_models.as_ref())
                    {
                        let mesh = build_objects_with_placements(
                            world,
                            self.camera,
                            models,
                            &effective.placements,
                            &self.object_options,
                        );
                        self.dynamic_object_mesh = Some(mesh);
                    }
                    self.dynamic_object_key = Some(key);
                }
                use_dynamic_object_mesh = self.dynamic_object_mesh.is_some();
            }
        }
        if effective
            .as_ref()
            .is_none_or(|effective| !effective.changed)
            && self.object_mesh_is_dynamic
        {
            if let Some(world) = session.map() {
                self.rebuild_base_object_mesh_at_camera(world);
            }
        }

        // `.ob` object pass.
        if use_dynamic_object_mesh {
            if let Some(mesh) = self.dynamic_object_mesh.as_ref() {
                draw_object_mesh(renderer, &self.data_root, mesh, &mut self.cache)
                    .map_err(|error| format!("object draw failed: {error}"))?;
            }
        } else if !self.object_mesh.batches.is_empty() {
            draw_object_mesh(
                renderer,
                &self.data_root,
                &self.object_mesh,
                &mut self.cache,
            )
            .map_err(|error| format!("object draw failed: {error}"))?;
        }

        // World-space liquid/water pass uses raw tile heights and session state.
        self.draw_water_surface(renderer, session)?;

        let mut door_markers = effective
            .as_ref()
            .map(|effective| effective.door_markers.clone())
            .unwrap_or_default();
        let cart_markers: &[_] = effective
            .as_ref()
            .map(|effective| effective.cart_markers.as_slice())
            .unwrap_or(&[]);
        if let Some(world) = session.map() {
            if active_visuals.is_some() {
                // Compare visual marker ratios against the session-state
                // baseline so midpoint interpolation is not suppressed while
                // alpha=1 still matches the exact path.
                let level = world.entry().level.clone();
                for (key, marker) in
                    unmatched_door_markers_with_overrides(session, world, visual_overrides.as_ref())
                {
                    if !self.unmatched_door_baseline.contains_key(&key) {
                        let baseline = session
                            .entities()
                            .doors()
                            .find(|door| {
                                door.map.eq_ignore_ascii_case(&level)
                                    && format!(
                                        "{}:{}",
                                        door.map.to_ascii_lowercase(),
                                        door.name.to_ascii_lowercase()
                                    ) == key
                            })
                            .map(|door| (door.state, door.closed_ratio.clamp(0.0, 1.0)))
                            .unwrap_or((marker.state, marker.closed_ratio));
                        self.unmatched_door_baseline.insert(key.clone(), baseline);
                    }
                    if let Some((state, ratio)) = self.unmatched_door_baseline.get(&key).copied() {
                        if state != marker.state || (ratio - marker.closed_ratio).abs() > 1e-6 {
                            door_markers.push(marker);
                        }
                    }
                }
            } else {
                for (key, marker) in unmatched_door_markers(session, world) {
                    match self.unmatched_door_baseline.get(&key).copied() {
                        None => {
                            self.unmatched_door_baseline
                                .insert(key, (marker.state, marker.closed_ratio));
                        }
                        Some((state, ratio)) => {
                            if state != marker.state || (ratio - marker.closed_ratio).abs() > 1e-6 {
                                door_markers.push(marker);
                            }
                        }
                    }
                }
            }
            draw_world_presentation_markers(
                renderer,
                session,
                world,
                self.camera,
                self.size,
                session.tick_count(),
                &door_markers,
                cart_markers,
            )?;
        }

        // Character sprite billboards. Static/replay mode keeps the original
        // single fixed placeholder composition byte-identical; follow/script
        // mode projects each character's `.ty7` profile from its world
        // position with the session animation snapshot skeleton pose. Dead
        // profiled characters draw their final death pose; missing/failed
        // profiles use the documented fallback marker and warning.
        if matches!(
            self.camera_source,
            CameraSource::Follow | CameraSource::Script
        ) {
            self.draw_follow_characters(renderer, session, active_visuals)?;
            self.draw_follow_target_marker(renderer, session, active_visuals)?;
        } else if let Some(cache) = self.character_cache.as_mut() {
            cache
                .draw_quads(renderer, &self.character_quads)
                .map_err(|error| format!("character sprite draw failed: {error}"))?;
        }

        // Deterministic snow overlay gated by session weather cues and indoor
        // state. The shared helper draws on the 640x480 canvas so particles
        // cover the full output proportionally at any renderer size.
        let snow = snow_options_for_session(session);
        if snow.enabled && snow.count > 0 {
            draw_snow_overlay(renderer, &snow)
                .map_err(|error| format!("snow draw failed: {error}"))?;
        }
        draw_rain_overlay(renderer, session, self.size, session.tick_count())?;

        // HUD and cursor (hidden by PhotoOn).
        if hud_visible_from_session(session) {
            if let Some(assets) = self.hud_assets.as_ref() {
                let state = hud_state_from_session_with_sparkle(session, cursor, sparkle);
                draw_hud(renderer, assets, &state)
                    .map_err(|error| format!("HUD draw failed: {error}"))?;
            }
        }
        Ok(())
    }

    /// Draw world-space water surfaces for active `SetLiquid` records.
    ///
    /// Page `0x56` resolves through the level `bins.bin` override before the
    /// global page. When the page is unavailable the mesh still draws with
    /// deterministic fallback vertex colors.
    fn effective_placements_for(
        &mut self,
        session: &GameSession,
        overrides: Option<&PresentationOverrides<'_>>,
    ) -> Option<EffectivePlacements> {
        let world = session.map()?;
        let (object_models, cart_origins) = (&self.object_models, &mut self.cart_origins);
        if let Some(models) = object_models.as_ref() {
            Some(effective_object_placements_with_overrides(
                world,
                session,
                models,
                cart_origins,
                overrides,
            ))
        } else {
            let empty = BTreeMap::new();
            Some(effective_object_placements_with_overrides(
                world,
                session,
                &empty,
                cart_origins,
                overrides,
            ))
        }
    }

    fn draw_water_surface(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
    ) -> Result<(), String> {
        let Some(world) = session.map() else {
            return Ok(());
        };
        let presentation = session.presentation();
        if presentation.liquids.is_empty() {
            return Ok(());
        }
        let texture = self
            .cache
            .upload_page(renderer, &self.data_root, WATER_PAGE)
            .ok();
        let mesh = build_water_mesh(
            world,
            presentation,
            self.camera,
            self.size,
            session.tick_count(),
            texture.is_some(),
        );
        for batch in &mesh.batches {
            if batch.vertices.is_empty() {
                continue;
            }
            let triangles =
                TriangleBatch::new(texture, batch.vertices.clone()).with_filter(batch.filter);
            renderer
                .draw_world_triangles_with_state(&triangles, WATER_DRAW_STATE)
                .map_err(|error| format!("water draw failed: {error}"))?;
        }
        Ok(())
    }

    fn draw_follow_target_marker(
        &self,
        renderer: &mut Renderer,
        session: &GameSession,
        visuals: Option<&PresentationSample>,
    ) -> Result<(), String> {
        if !world_markers_visible_from_session(session) {
            return Ok(());
        }
        let Some(target) = session.world_target() else {
            return Ok(());
        };
        let position = target.position();
        let world_z = session
            .map()
            .and_then(|world| world.height_at(i32::from(position.x), i32::from(position.y)))
            .unwrap_or(position.z);
        let mut point = [f32::from(position.x), f32::from(position.y), world_z as f32];
        if let Some(visuals) = visuals {
            match target {
                crate::session::WorldTarget::Character { id, .. } => {
                    if let Some(character) = visuals.characters.get(id) {
                        point = character.position;
                    }
                }
                crate::session::WorldTarget::Door { id, .. } => {
                    if let Some(door_sample) = visuals.doors.get(id) {
                        if let Ok(door) = session.entities().door(*id) {
                            if let Some(component) = door
                                .components
                                .iter()
                                .find(|component| component.is_present())
                            {
                                point = component.interpolated_position(door_sample.closed_ratio);
                            }
                        }
                    }
                }
                crate::session::WorldTarget::Cart { id, .. } => {
                    if let Some(cart) = visuals.carts.get(id) {
                        if let Some(cart_position) = cart.position {
                            let x = cart_position[0].round() as i32;
                            let y = cart_position[1].round() as i32;
                            let z = session
                                .map()
                                .and_then(|world| world.height_at(x, y))
                                .map(|height| height as f32)
                                .unwrap_or(world_z as f32);
                            point = [cart_position[0], cart_position[1], z];
                        }
                    }
                }
                _ => {}
            }
        }
        let Some(anchor) = project_world_position(self.camera, self.size, point) else {
            return Ok(());
        };
        if !projected_anchor_visible(self.size, anchor) {
            return Ok(());
        }
        // Marker offsets and sizes are authored in 640x480 canvas units so
        // they scale around the projected world anchor.
        let [sx, sy] = {
            let (x, y) = output_to_ui_point(anchor[0], anchor[1], self.size.0, self.size.1);
            [x, y]
        };
        let color = match target.kind() {
            crate::session::WorldTargetKind::Door => Color::rgb(255, 170, 64),
            crate::session::WorldTargetKind::Cart => Color::rgb(210, 160, 90),
            crate::session::WorldTargetKind::Container => Color::rgb(120, 230, 160),
            crate::session::WorldTargetKind::Character => Color::rgb(120, 200, 255),
            _ => Color::rgb(255, 238, 176),
        };
        let outline = Color::rgb(18, 16, 22);
        for (x, y, w, h, paint) in [
            (sx - 10.0, sy - 10.0, 20.0, 2.5, outline),
            (sx - 10.0, sy + 7.5, 20.0, 2.5, outline),
            (sx - 10.0, sy - 10.0, 2.5, 20.0, outline),
            (sx + 7.5, sy - 10.0, 2.5, 20.0, outline),
            (sx - 8.0, sy - 8.0, 16.0, 2.0, color),
            (sx - 8.0, sy + 6.0, 16.0, 2.0, color),
            (sx - 8.0, sy - 8.0, 2.0, 16.0, color),
            (sx + 6.0, sy - 8.0, 2.0, 16.0, color),
        ] {
            renderer
                .draw_ui_rect(Rect::new(x, y, w, h), paint)
                .map_err(|error| format!("target marker draw failed: {error}"))?;
        }
        Ok(())
    }

    /// Draw hover/selection brackets around living characters in follow mode.
    /// The selected target uses a warm red reticle; the pointer hover target
    /// uses a parchment highlight. Static/replay cameras draw nothing so
    /// replay frames stay unchanged.
    pub fn draw_target_indicators(
        &self,
        renderer: &mut Renderer,
        session: &GameSession,
        hovered: Option<CharacterId>,
        selected: Option<CharacterId>,
    ) -> Result<(), String> {
        self.draw_target_indicators_with_visuals(renderer, session, hovered, selected, None)
    }

    /// Same as [`Self::draw_target_indicators`], projecting hovered/selected
    /// character positions from an optional interpolated presentation sample.
    pub fn draw_target_indicators_with_visuals(
        &self,
        renderer: &mut Renderer,
        session: &GameSession,
        hovered: Option<CharacterId>,
        selected: Option<CharacterId>,
        visuals: Option<&PresentationSample>,
    ) -> Result<(), String> {
        if self.camera_source != CameraSource::Follow
            || !world_markers_visible_from_session(session)
        {
            return Ok(());
        }
        let world = session.map();
        let visuals = visuals.filter(|visuals| {
            world.is_none_or(|world| world.entry().level.eq_ignore_ascii_case(&visuals.map_key))
        });
        let mut targets: Vec<(CharacterId, [f32; 2], Color)> = Vec::new();
        let mut push = |id: CharacterId, color: Color| -> Result<(), String> {
            let Some(character) = session.entities().find_character(id) else {
                return Ok(());
            };
            if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
                return Ok(());
            }
            let position = visuals
                .and_then(|visuals| visuals.characters.get(&id))
                .map(|sample| sample.position)
                .unwrap_or_else(|| match world {
                    Some(world) => character_world_position(world, character.position),
                    None => [
                        f32::from(character.position.x),
                        f32::from(character.position.y),
                        character.position.z as f32,
                    ],
                });
            let Some(anchor) = project_world_position(self.camera, self.size, position) else {
                return Ok(());
            };
            if !projected_anchor_visible(self.size, anchor) {
                return Ok(());
            }
            let (ax, ay) = output_to_ui_point(anchor[0], anchor[1], self.size.0, self.size.1);
            targets.push((id, [ax, ay - TARGET_SCREEN_Y_OFFSET], color));
            Ok(())
        };
        if let Some(id) = hovered {
            if Some(id) != selected {
                push(id, Color::rgb(255, 238, 176))?;
            }
        }
        if let Some(id) = selected {
            push(id, Color::rgb(236, 96, 72))?;
        }
        for (_, center, color) in targets {
            draw_target_bracket(renderer, center, color)?;
        }
        Ok(())
    }

    fn draw_follow_characters(
        &mut self,
        renderer: &mut Renderer,
        session: &GameSession,
        visuals: Option<&PresentationSample>,
    ) -> Result<(), String> {
        struct PendingCharacter {
            script_id: String,
            folder: String,
            anchor: [f32; 2],
            drawn: usize,
            dead: bool,
        }
        let world = session.map();
        let mut fallback_markers: Vec<(String, [f32; 2])> = Vec::new();
        let mut pending_characters: Vec<PendingCharacter> = Vec::new();
        let mut draw_items: Vec<(usize, PathBuf, SpriteQuad)> = Vec::new();

        for character in session.entities().characters().cloned() {
            let visual_character =
                visuals.and_then(|visuals| visuals.characters.get(&character.id));
            let animation = match visual_character {
                Some(sample) => sample.animation.clone(),
                None => session.character_animation(&character.script_id),
            };
            let alive = visual_character
                .map(|sample| sample.alive)
                .unwrap_or_else(|| character.is_alive());
            let facing = visual_character
                .map(|sample| sample.facing)
                .unwrap_or(character.facing);
            let dead = !alive || animation.as_ref().is_some_and(|animation| animation.dead);
            let position = match visual_character {
                Some(sample) => sample.position,
                None => match world {
                    Some(world) => character_world_position(world, character.position),
                    None => [
                        f32::from(character.position.x),
                        f32::from(character.position.y),
                        character.position.z as f32,
                    ],
                },
            };
            let Some(anchor_output) = project_world_position(self.camera, self.size, position)
            else {
                continue;
            };
            let anchor = {
                let (canvas_x, canvas_y) = output_to_ui_point(
                    anchor_output[0],
                    anchor_output[1],
                    self.size.0,
                    self.size.1,
                );
                [canvas_x, canvas_y]
            };
            let location = self
                .profile_index
                .as_ref()
                .and_then(|index| resolve_profile_for_character(index, session, &character));
            let Some(location) = location else {
                if !dead && projected_anchor_visible(self.size, anchor_output) {
                    let message = format!(
                        "render3d character profile missing for '{}' (profile='{}'); using fallback marker",
                        character.script_id, character.profile
                    );
                    self.warn_follow_once(message);
                    fallback_markers.push((character.script_id.clone(), anchor));
                }
                continue;
            };
            if !self.ensure_follow_profile(&location) || !self.ensure_follow_pages(&location) {
                if !dead && projected_anchor_visible(self.size, anchor_output) {
                    fallback_markers.push((character.script_id.clone(), anchor));
                }
                continue;
            }

            let mut pose = match animation.as_ref() {
                Some(snapshot) => {
                    let mut pose = CharacterAnimationPose::from_snapshot(
                        snapshot,
                        facing,
                        FOLLOW_CHARACTER_ELEVATION,
                    );
                    if dead && pose.clip_kind != crate::animation::AnimationClipKind::Death {
                        pose.clip_kind = crate::animation::AnimationClipKind::Death;
                        pose.frame_index = pose.frame_count.saturating_sub(1);
                    }
                    pose
                }
                None => {
                    let mut pose = CharacterAnimationPose::idle(facing, FOLLOW_CHARACTER_ELEVATION);
                    if dead {
                        pose.clip_kind = crate::animation::AnimationClipKind::Death;
                        pose.frame_index = 1;
                        pose.frame_count = 2;
                    }
                    pose
                }
            };
            pose.shade = match world {
                Some(world) => {
                    character_world_shade(world, self.camera, position, character.unknown_a8, true)
                }
                None => {
                    ((((character.unknown_a8 >> 8) & 0xff) as u8 as i8) as i32).clamp(-128, 127)
                }
            };
            let quads = {
                let Some(Ok(profile)) = self.follow_profile_cache.get(&location.dir) else {
                    if !dead && projected_anchor_visible(self.size, anchor_output) {
                        fallback_markers.push((character.script_id.clone(), anchor));
                    }
                    continue;
                };
                compose_character_sprites_animated(profile, &pose, position, self.camera, self.size)
            };
            // Cull parts by their projected quad AABB, not only by the feet
            // anchor. A valid profile whose parts are all off-screen or
            // near-clipped simply draws nothing (no fallback marker).
            let visible_quads: Vec<SpriteQuad> = quads
                .into_iter()
                .filter(|quad| projected_rect_visible(self.size, quad.screen_bounds()))
                .collect();
            if visible_quads.is_empty() {
                continue;
            }
            let character_index = pending_characters.len();
            pending_characters.push(PendingCharacter {
                script_id: character.script_id.clone(),
                folder: location.folder.clone(),
                anchor,
                drawn: 0,
                dead,
            });
            for quad in visible_quads {
                draw_items.push((character_index, location.pages_dir.clone(), quad));
            }
        }

        // Draw all character parts in one deterministic back-to-front order
        // across characters: average view depth descending, then page slot,
        // then part name.
        draw_items.sort_by(|left, right| {
            right
                .2
                .depth
                .total_cmp(&left.2.depth)
                .then_with(|| left.2.page_slot.cmp(&right.2.page_slot))
                .then_with(|| left.2.part.cmp(&right.2.part))
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.0.cmp(&right.0))
        });
        for (character_index, pages_dir, quad) in &draw_items {
            let Some(cache) = self.follow_sprite_caches.get_mut(pages_dir) else {
                continue;
            };
            if cache
                .draw_quad(renderer, quad)
                .map_err(|error| format!("character sprite draw failed: {error}"))?
            {
                pending_characters[*character_index].drawn += 1;
            }
        }
        for character in pending_characters {
            if character.drawn == 0 && !character.dead {
                let message = format!(
                    "render3d character profile '{}' produced no drawable sprite for '{}'; using fallback marker",
                    character.folder, character.script_id
                );
                self.warn_follow_once(message);
                fallback_markers.push((character.script_id, character.anchor));
            }
        }
        if world_markers_visible_from_session(session) {
            for (script_id, anchor) in fallback_markers {
                draw_fallback_marker(renderer, &script_id, anchor)?;
            }
        }
        Ok(())
    }

    fn warn_follow_once(&mut self, message: String) {
        if self.warnings.iter().any(|existing| existing == &message) {
            return;
        }
        eprintln!("warning: {message}");
        self.warnings.push(message);
    }

    fn ensure_follow_profile(&mut self, location: &CharacterProfileLocation) -> bool {
        if let Some(existing) = self.follow_profile_cache.get(&location.dir) {
            return existing.is_ok();
        }
        match CharacterProfile::load(&location.dir) {
            Ok(profile) => {
                self.follow_profile_cache
                    .insert(location.dir.clone(), Ok(profile));
                true
            }
            Err(error) => {
                let message = format!(
                    "render3d character profile '{}' failed to load: {error}; using fallback marker",
                    location.folder
                );
                self.warn_follow_once(message);
                self.follow_profile_cache
                    .insert(location.dir.clone(), Err(error.to_string()));
                false
            }
        }
    }

    fn ensure_follow_pages(&mut self, location: &CharacterProfileLocation) -> bool {
        if self.follow_sprite_caches.contains_key(&location.pages_dir) {
            return true;
        }
        if self.follow_page_errors.contains_key(&location.pages_dir) {
            return false;
        }
        match CharacterPages::load_for_profile(&location.dir) {
            Ok(pages) => {
                self.follow_sprite_caches
                    .insert(location.pages_dir.clone(), SpriteCache::from_pages(pages));
                true
            }
            Err(error) => {
                let message = format!(
                    "render3d character pages for '{}' unavailable: {error}; using fallback marker",
                    location.folder
                );
                self.warn_follow_once(message);
                self.follow_page_errors
                    .insert(location.pages_dir.clone(), error.to_string());
                false
            }
        }
    }

    /// Release uploaded terrain, object, sprite, and HUD textures. Safe to
    /// call more than once.
    pub fn release(&mut self, renderer: &mut Renderer) {
        self.cache.release(renderer);
        if let Some(mut cache) = self.character_cache.take() {
            cache.release(renderer);
        }
        for (_, mut cache) in std::mem::take(&mut self.follow_sprite_caches) {
            cache.release(renderer);
        }
        self.follow_profile_cache.clear();
        self.follow_page_errors.clear();
        if let Some(assets) = self.hud_assets.take() {
            assets.release(renderer);
        }
    }
}

/// Fallback marker drawn only when a character profile is missing or fails to
/// load. Valid profiles always draw through `.ty7` profile assembly. `anchor`
/// is in 640x480 canvas units.
fn draw_fallback_marker(
    renderer: &mut Renderer,
    script_id: &str,
    anchor: [f32; 2],
) -> Result<(), String> {
    if script_id.eq_ignore_ascii_case("P") {
        draw_player_marker(renderer, anchor)
    } else {
        draw_character_marker(renderer, anchor, character_marker_color(script_id))
    }
}

fn presentation_placement_key(placements: &[ObjectPlacement]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    let mix = |hash: &mut u64, value: u64| {
        *hash ^= value;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    };
    mix(&mut hash, placements.len() as u64);
    for placement in placements {
        mix(&mut hash, placement.x as u32 as u64);
        mix(&mut hash, placement.y as u32 as u64);
        mix(&mut hash, placement.height as u32 as u64);
        mix(&mut hash, u64::from(placement.rotation.to_bits()));
        for byte in placement.model.bytes() {
            mix(&mut hash, u64::from(byte));
        }
    }
    hash
}

const CHARACTER_MARKER_PALETTE: [Color; 8] = [
    Color::rgb(214, 92, 76),
    Color::rgb(86, 174, 112),
    Color::rgb(224, 168, 72),
    Color::rgb(150, 112, 214),
    Color::rgb(72, 166, 206),
    Color::rgb(214, 112, 164),
    Color::rgb(176, 190, 84),
    Color::rgb(206, 134, 96),
];

/// Stable distinct marker color derived from a character name.
pub fn character_marker_color(name: &str) -> Color {
    let mut hash: u32 = 2_166_136_261;
    for byte in name.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    CHARACTER_MARKER_PALETTE[(hash as usize) % CHARACTER_MARKER_PALETTE.len()]
}

fn draw_character_marker(
    renderer: &mut Renderer,
    anchor: [f32; 2],
    color: Color,
) -> Result<(), String> {
    let [sx, sy] = anchor;
    let outline = Color::rgb(18, 16, 22);
    renderer
        .draw_ui_rect(
            Rect::new(sx - 11.0, sy - 3.0, 22.0, 6.0),
            Color::rgba(0, 0, 0, 130),
        )
        .map_err(|error| format!("character shadow draw failed: {error}"))?;
    renderer
        .draw_ui_rect(Rect::new(sx - 10.0, sy - 44.0, 20.0, 34.0), outline)
        .map_err(|error| format!("character marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(Rect::new(sx - 8.0, sy - 42.0, 16.0, 30.0), color)
        .map_err(|error| format!("character marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(Rect::new(sx - 7.0, sy - 56.0, 14.0, 14.0), outline)
        .map_err(|error| format!("character marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 5.0, sy - 54.0, 10.0, 10.0),
            Color::rgb(
                color.r.saturating_add(48),
                color.g.saturating_add(48),
                color.b.saturating_add(48),
            ),
        )
        .map_err(|error| format!("character marker draw failed: {error}"))?;
    Ok(())
}

fn draw_target_bracket(
    renderer: &mut Renderer,
    center: [f32; 2],
    color: Color,
) -> Result<(), String> {
    let [cx, cy] = center;
    let half_w = 20.0;
    let half_h = 28.0;
    let arm = 8.0;
    let thickness = 2.0;
    let corners = [
        (cx - half_w, cy - half_h, 1.0, 1.0),
        (cx + half_w, cy - half_h, -1.0, 1.0),
        (cx - half_w, cy + half_h, 1.0, -1.0),
        (cx + half_w, cy + half_h, -1.0, -1.0),
    ];
    for (x, y, sx, sy) in corners {
        let hx = if sx > 0.0 { x } else { x - arm };
        let vy = if sy > 0.0 { y } else { y - thickness };
        renderer
            .draw_ui_rect(Rect::new(hx, vy, arm, thickness), color)
            .map_err(|error| format!("target indicator draw failed: {error}"))?;
        let vx = if sx > 0.0 { x } else { x - thickness };
        let hy = if sy > 0.0 { y } else { y - arm };
        renderer
            .draw_ui_rect(Rect::new(vx, hy, thickness, arm), color)
            .map_err(|error| format!("target indicator draw failed: {error}"))?;
    }
    Ok(())
}

fn draw_player_marker(renderer: &mut Renderer, anchor: [f32; 2]) -> Result<(), String> {
    let [sx, sy] = anchor;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 11.0, sy - 3.0, 22.0, 6.0),
            Color::rgba(0, 0, 0, 140),
        )
        .map_err(|error| format!("player shadow draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 10.0, sy - 48.0, 20.0, 38.0),
            Color::rgb(255, 238, 176),
        )
        .map_err(|error| format!("player marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 8.0, sy - 46.0, 16.0, 34.0),
            Color::rgb(48, 82, 168),
        )
        .map_err(|error| format!("player marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 7.0, sy - 60.0, 14.0, 14.0),
            Color::rgb(255, 238, 176),
        )
        .map_err(|error| format!("player marker draw failed: {error}"))?;
    renderer
        .draw_ui_rect(
            Rect::new(sx - 5.0, sy - 58.0, 10.0, 10.0),
            Color::rgb(224, 178, 128),
        )
        .map_err(|error| format!("player marker draw failed: {error}"))?;
    Ok(())
}
