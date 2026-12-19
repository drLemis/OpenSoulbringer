//! Windowed game loop, main menu, in-game view, input, audio, and save-on-exit.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::config::SaveOptions;
use crate::config::{CliOverrides, DisplayMode};
use crate::dialogue::TimingModel;
use crate::entity::CharacterId;
use crate::inventory::ItemCategory;
use crate::render3d::{
    CLICK_SPARKLE_FRAME_COUNT, CURSOR_DEST, Camera, HudClickSparkle, HudHit, Projection,
    hud_hit_test, quantize_rgb565_buffer,
};
use crate::renderer::gpu::{
    backend_kind_from_wgpu, backend_order, block_on, create_device, instance_for_backend,
};
use crate::renderer::{
    Color, MAX_DIMENSION, PresentOptions, Rect, RenderConfig, Renderer, RendererError, RgbaFrame,
    TextureId, UI_CANVAS_HEIGHT, UI_CANVAS_WIDTH, WindowPresenter, output_to_ui_point,
};
use crate::session::{
    CombatTargetInfo, GameOverRequest, GameSession, PlayerAttackOutcome, TRANSITION_FADE_TICKS,
    TargetSelectionOutcome, WorldInteractionOutcome, WorldTarget,
};
use crate::text::{
    CONSOLE_PANEL_BORDER, CONSOLE_PANEL_FILL, CONSOLE_PANEL_RECT, DialogueRenderOptions, FontRole,
    MainMenuAction, MainMenuState, TextRenderOptions, TextStyle, TextUiAssets, UI_LAYOUT,
    draw_character_screen, draw_console_overlay, draw_credits_screen, draw_dialogue_log_screen,
    draw_game_over_screen, draw_inventory_screen, draw_journal_screen, draw_main_menu_screen,
    draw_message_popup, draw_options_screen, draw_pause_screen, draw_role_text, draw_shop_screen,
    draw_slot_list_screen, draw_spell_screen, journal_body_scroll_limit, journal_layout_for_assets,
    status_line_rects_for,
};
use crate::world::{
    WorldMap, WorldRenderResources, WorldSnapshot, WorldTilePages, WorldView, draw_world_snapshot,
    draw_world_snapshot_view,
};

use super::camera::{
    CameraArbiter, GammaControl, WORLD_MOVEMENT_BASIS, cam_presets_from_world,
    camera_movement_basis, movement_in_basis,
};
use super::cli::PlayArgs;
use super::common::{
    AppContext, AppError, AppResult, AudioRuntime, IntroDecision, IntroSkipReason,
    configure_session_audio, cursor_to_canvas, decide_intro, dialogue_choice_rects_from_session,
    dialogue_render_options_from_qol, dialogue_view_from_session, draw_fade_overlay,
    draw_hud_message_overlay, draw_session_dialogue_overlay_with_options,
    draw_session_overlays_with_options, draw_teleport_names_overlay, frame_limit_interval,
    hud_visible_from_session, load_ui_assets_for_language_with_options,
    present_options_from_display_and_qol, present_rgba_frame, render_session_frame,
    resolve_intro_path, world_markers_visible_from_session,
};
use super::console::DebugConsoleState;
use super::hud_click::dispatch_hud_click;
use super::input::{
    BindingMap, CursorDragState, CursorVisibilityState, InputAction, MouseSettings,
    PointerCaptureState, TargetArrowPolicy, action_slot_takes_priority,
};
use super::interpolation::{PresentationSample, PresentationTimeline, capture_presentation_sample};
use super::inventory_view::InventoryViewOptions;
use super::parity::{
    ComboAction, ComboDefinition, CursorClickAction, CursorContext, CursorState, HoverTarget,
    OptionsValues, PanelScreen, PrimaryClickIntent, RunState, ScreenShortcut, primary_click_intent,
    screen_shortcut_for_actions,
};
use super::play_model::WindowMapModel;
use super::screens::{
    CreditsState, GameOverState, InventoryScreenAction, InventoryState, JournalState, OptionsState,
    PauseState, Screen, ScreenInput, ScreenOpen, ScreenOutcome, ScreenStack, SlotListPurpose,
    SlotListState, character_panel_state_from_session, character_screen_view_from_state,
    credits_screen_view, drop_selected_inventory_item, equip_selected_inventory_item,
    examine_selected_inventory_item, game_over_view, inventory_entry_count,
    inventory_view_from_session, journal_view_from_session, list_save_slots, load_save_slot,
    message_popup_view, options_screen_view, pause_screen_view, perform_shop_action,
    perform_spell_action, refresh_inventory_state, save_menu_slot, screen_input_for_actions,
    shop_screen_view_from_session, shop_state_from_session, slot_list_screen_view,
    spell_screen_view_from_session, spell_state_from_session, sync_journal_state, sync_shop_state,
    sync_spell_state, unequip_selected_inventory_item, use_selected_inventory_item,
};
use super::terrain::{
    CameraDecision, CameraPreference, CameraSource, TARGET_SCREEN_RADIUS, TerrainView,
    hud_state_from_session, project_world_position,
    target_character_at_screen_position_with_visuals,
};
use super::window_state::{
    MonitorRect, WindowPlacement, load_window_placement, save_window_placement, sidecar_allowed,
    window_state_path,
};

const TICK_MS: u64 = 100;
/// Normal walking step in 24.8 fixed world units per 100 ms session tick.
///
/// Calibrated against the source controller speeds (2000/2500 units/s scaled
/// by 0.24 to 480/600 units/s at the 100 ms tick) so normal walking is not
/// sprint speed. The previous 96-unit step (960 units/s) crossed almost four
/// 256-unit map cells per second.
const MOVE_STEP_FIXED: f32 = 48.0;
/// Running world step per tick while Shift, Always Run, CapsLock, or a
/// double-click run click is active (1.5x walking speed, 720 units/s).
const RUN_STEP_FIXED: f32 = 72.0;
/// Stop click/hold movement inside this world-unit distance of the target.
const CLICK_ARRIVAL_RADIUS: f32 = 4.0;
/// Two ground clicks within this interval and canvas distance count as a
/// double-click run request.
const DOUBLE_CLICK_WINDOW_MS: u64 = 300;
const DOUBLE_CLICK_DISTANCE: f32 = 8.0;
/// Original coarse over-HUD test (`0x5171E8`): x > 5/6 * width or
/// y > 7/8 * height (with widescreen off).
pub const HUD_COARSE_X_FRACTION: f32 = 5.0 / 6.0;
pub const HUD_COARSE_Y_FRACTION: f32 = 7.0 / 8.0;
/// The `tpage82.bin` click ring has 16 frames; one game tick (100 ms) advances
/// one frame, matching the original cursor-page frame sequence cadence.
pub const MOVE_CLICK_SPARKLE_DURATION_TICKS: u32 = CLICK_SPARKLE_FRAME_COUNT as u32;
/// Screen radius in 640x480 canvas units for world-object context hover.
const WORLD_TARGET_SCREEN_RADIUS: f32 = TARGET_SCREEN_RADIUS;
/// Ignore game input briefly after the intro ends and after entering play so
/// the skip key press (Escape/Space/Enter/click) cannot also open Pause or
/// trigger another action.
const INTRO_INPUT_GRACE: Duration = Duration::from_millis(250);
/// World-unit radius used to decide that combat target arrow keys should take
/// priority over arrow movement. This matches the interaction/awareness range
/// approximation until the original target-key context rule is captured.
const TARGET_CONTEXT_RANGE: f32 = 1200.0;

/// Map the original Text Display control to the deterministic dialogue timing
/// model. Medium keeps the original default model.
fn dialogue_timing_for_text_display(setting: crate::config::TextDisplaySetting) -> TimingModel {
    match setting {
        crate::config::TextDisplaySetting::Fast => TimingModel::new(0, 0, 1),
        crate::config::TextDisplaySetting::Medium => TimingModel::default(),
        crate::config::TextDisplaySetting::Slow => TimingModel::new(2, 0, 1),
        crate::config::TextDisplaySetting::Click => TimingModel::new(6, 0, 1),
    }
}

/// True when the windowed simulation and audio tick loop may advance.
///
/// An open debug console pauses simulation only when its pause flag is set.
/// A resumed console lets the game tick behind the overlay.
fn debug_gameplay_tick_active(
    in_game: bool,
    screens_empty: bool,
    console_open: bool,
    console_paused: bool,
) -> bool {
    in_game && screens_empty && !(console_open && console_paused)
}

/// True when a console `step [N]` command may advance the normal game tick
/// path. Manual steps bypass only the console pause gate; modal screens and
/// the combo editor still stop simulation like regular ticks.
fn console_step_can_tick(in_game: bool, screens_empty: bool, combo_open: bool) -> bool {
    in_game && screens_empty && !combo_open
}

/// True when the debug console owns pointer input and gameplay/HUD pointer
/// routing must stay idle.
fn console_blocks_pointer(console_open: bool) -> bool {
    console_open
}

/// True when the windowed render path must show the exact current tick sample
/// instead of an interpolated sample (intro, transition, modal screens, combo
/// editor, or a paused debug console).
fn presentation_force_current(
    intro_active: bool,
    transition_active: bool,
    screens_empty: bool,
    combo_open: bool,
    console_open: bool,
    console_paused: bool,
) -> bool {
    intro_active
        || transition_active
        || !screens_empty
        || combo_open
        || (console_open && console_paused)
}

/// True when a key press may route to the debug console. A closed console
/// cannot open outside active gameplay; an already-open console still receives
/// a key while not in game so the window can close it safely.
fn console_dispatch_allowed(in_game: bool, console_open: bool) -> bool {
    in_game || console_open
}

/// Routing classes for a key press after console handling and before gameplay
/// action lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PressKeyRoute {
    /// The debug console consumed the key, including keys inside input grace.
    Console,
    /// Gameplay skip-key suppression or post-entry input grace blocks it.
    GraceBlocked,
    /// Normal gameplay, screen, or menu key routing.
    Gameplay,
}

/// Decide the press-key route while keeping console handling ahead of the
/// gameplay input-grace gate.
fn press_key_route(console_consumed: bool, suppressed: bool, in_grace: bool) -> PressKeyRoute {
    if console_consumed {
        PressKeyRoute::Console
    } else if suppressed || in_grace {
        PressKeyRoute::GraceBlocked
    } else {
        PressKeyRoute::Gameplay
    }
}

/// True when a console key event changed the console open state and the
/// window must reset held/click/pointer state.
fn console_state_changed(was_open: bool, is_open: bool) -> bool {
    was_open != is_open
}

/// True when the key that opened or closed the console must be suppressed
/// until release so repeats cannot retoggle the console or reach combo
/// editor/name entry/skip handling. Opening uses Backquote; closing may use
/// Backquote or Escape.
fn console_toggle_suppresses_key(was_open: bool, is_open: bool, code: KeyCode) -> bool {
    if !console_state_changed(was_open, is_open) {
        return false;
    }
    if was_open {
        matches!(code, KeyCode::Backquote | KeyCode::Escape)
    } else {
        code == KeyCode::Backquote
    }
}

/// True when a submitted console command needs a non-tick world/camera sync.
fn console_submit_refresh_required(in_game: bool, command_submitted: bool) -> bool {
    in_game && command_submitted
}

/// True when a console submit must snap presentation instead of preserving an
/// active interpolation: paused console, world/map refresh, or mutated sample.
/// Read-only commands while unpaused match the cached sample and stay smooth.
fn console_submit_should_snap(
    console_paused: bool,
    world_refreshed: bool,
    sample_changed: bool,
) -> bool {
    console_paused || world_refreshed || sample_changed
}

/// Hide gameplay hover state from rendering while the console owns input;
/// preserve the supplied hover value unchanged when the console is closed.
fn console_visible_hover<T>(console_open: bool, hovered: Option<T>) -> Option<T> {
    if console_blocks_pointer(console_open) {
        None
    } else {
        hovered
    }
}

/// True when the render3d HUD/cursor pass draws the software cursor in the
/// game view. The console overlay hides it so the OS cursor stays available.
fn software_cursor_drawn_for(
    in_game: bool,
    focused: bool,
    intro_active: bool,
    screens_empty: bool,
    console_open: bool,
    session_cursor_visible: bool,
    render3d_hud_enabled: bool,
) -> bool {
    in_game
        && focused
        && !intro_active
        && screens_empty
        && !console_blocks_pointer(console_open)
        && session_cursor_visible
        && render3d_hud_enabled
}

/// Convert held movement input into a rounded fixed-step world delta.
///
/// `camera` selects the camera-relative basis. `None` keeps the fixed world
/// axes for static camera modes and for fallback rendering.
#[cfg(test)]
fn movement_step(input: (f32, f32), camera: Option<Camera>) -> (i32, i32) {
    movement_step_with_run(input, camera, false)
}

/// Same as [`movement_step`] with an explicit run modifier.
fn movement_step_with_run(input: (f32, f32), camera: Option<Camera>, run: bool) -> (i32, i32) {
    let basis = camera
        .map(camera_movement_basis)
        .unwrap_or(WORLD_MOVEMENT_BASIS);
    let (world_x, world_y) = movement_in_basis(input, basis);
    let step = if run { RUN_STEP_FIXED } else { MOVE_STEP_FIXED };
    (
        (world_x * step).round() as i32,
        (world_y * step).round() as i32,
    )
}

/// Keyboard movement delta for one 100 ms tick. Returns `(0, 0)` when player
/// input is locked (cutscene, dialogue, `PlayerControl off`, blocked screen) or
/// the player is dead.
pub fn player_keyboard_step(
    input: (f32, f32),
    camera: Option<Camera>,
    run: bool,
    locked: bool,
    dead: bool,
) -> (i32, i32) {
    if locked || dead {
        return (0, 0);
    }
    movement_step_with_run(input, camera, run)
}

/// Click/hold movement delta for one 100 ms tick. Returns `None` when player
/// input is locked, the player is dead, or the destination is inside the
/// arrival radius.
pub fn player_click_step(
    player: [f32; 2],
    target: [f32; 2],
    run: bool,
    locked: bool,
    dead: bool,
) -> Option<(i32, i32)> {
    if locked || dead {
        return None;
    }
    let step = click_move_step(player, target, run);
    (step != (0, 0)).then_some(step)
}

/// Outcome of one click-to-move movement attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickMoveStep {
    /// The player moved this tick.
    Moved,
    /// `slow` status skipped movement on this odd tick; keep the destination.
    Delayed,
    /// Collision/walkability or another non-status condition blocked movement.
    Blocked,
}

/// Attempt one click-to-move step against the session, distinguishing a
/// status-delayed tick from a real collision/walkability block.
pub fn attempt_click_move_step(
    session: &mut GameSession,
    character: &str,
    step: (i32, i32),
) -> ClickMoveStep {
    if session.move_player(step.0, step.1) {
        ClickMoveStep::Moved
    } else if session.movement_tick_delayed(character) {
        ClickMoveStep::Delayed
    } else {
        ClickMoveStep::Blocked
    }
}

/// Advance a click destination/run flag by one movement attempt.
///
/// A status-delayed tick keeps the click destination and run flag so the path
/// resumes on the next tick; a real blockage clears both.
pub fn advance_click_destination(
    session: &mut GameSession,
    character: &str,
    step: (i32, i32),
    click_destination: &mut Option<[f32; 2]>,
    click_run: &mut bool,
) -> ClickMoveStep {
    let outcome = attempt_click_move_step(session, character, step);
    if outcome == ClickMoveStep::Blocked {
        *click_destination = None;
        *click_run = false;
    }
    outcome
}

/// Consume a one-shot `SpellPanel` request and open `Screen::Spell` only when
/// gameplay is active with no modal screen already open. Requests consumed
/// while suppressed are discarded (the session marks them inactive), matching
/// the shop panel lifecycle. Returns `true` when a spell screen was pushed.
pub fn poll_spell_panel_request_into_stack(
    session: &mut GameSession,
    in_game: bool,
    screens: &mut ScreenStack,
) -> bool {
    let Some(panel) = session.take_spell_panel_request() else {
        return false;
    };
    if !in_game || !screens.is_empty() {
        return false;
    }
    let state = spell_state_from_session(session, &panel);
    screens.push(Screen::Spell(state));
    true
}

/// Convert a pointer in 640x480 UI canvas units to renderer output pixels.
pub fn canvas_to_output_point(cursor: (f32, f32), output_size: (u32, u32)) -> (f32, f32) {
    if output_size.0 == 0 || output_size.1 == 0 {
        return (0.0, 0.0);
    }
    (
        cursor.0 * output_size.0 as f32 / UI_CANVAS_WIDTH as f32,
        cursor.1 * output_size.1 as f32 / UI_CANVAS_HEIGHT as f32,
    )
}

/// Invert a canvas pointer onto a horizontal plane `z_height` through
/// `camera` rendered at `output_size`.
pub fn screen_to_ground_point_at_z(
    camera: Camera,
    output_size: (u32, u32),
    cursor: (f32, f32),
    z_height: f32,
) -> Option<[f32; 2]> {
    if output_size.0 == 0 || output_size.1 == 0 || !z_height.is_finite() {
        return None;
    }
    if !cursor.0.is_finite() || !cursor.1.is_finite() || !camera.is_valid() {
        return None;
    }
    let (sx, sy) = canvas_to_output_point(cursor, output_size);
    let projection = Projection::for_output(camera.rotated(), output_size.0, output_size.1);
    let point = projection.invert_on_height_plane(sx, sy, z_height)?;
    (point[0].is_finite() && point[1].is_finite()).then_some([point[0], point[1]])
}

/// Invert a canvas pointer onto the active terrain surface. `initial_z` seeds
/// the plane and up to four height samples refine the hit on slopes.
pub fn screen_to_ground_point(
    camera: Camera,
    output_size: (u32, u32),
    cursor: (f32, f32),
    world: &WorldMap,
    initial_z: f32,
) -> Option<[f32; 2]> {
    let mut z = if initial_z.is_finite() {
        initial_z
    } else {
        0.0
    };
    let mut best = None;
    for _ in 0..4 {
        let candidate = screen_to_ground_point_at_z(camera, output_size, cursor, z)?;
        let next_z = world
            .height_at(candidate[0].round() as i32, candidate[1].round() as i32)
            .map(|height| height as f32)
            .unwrap_or(z);
        best = Some(candidate);
        if (next_z - z).abs() < 0.001 {
            break;
        }
        z = next_z;
    }
    best
}

/// Deterministic click/hold movement delta from `player` toward `target`.
/// Returns `(0, 0)` when the target is inside the arrival radius. The step is
/// clamped so the final move lands on the target instead of overshooting.
pub fn click_move_step(player: [f32; 2], target: [f32; 2], run: bool) -> (i32, i32) {
    if !player[0].is_finite()
        || !player[1].is_finite()
        || !target[0].is_finite()
        || !target[1].is_finite()
    {
        return (0, 0);
    }
    let dx = target[0] - player[0];
    let dy = target[1] - player[1];
    let distance = dx.hypot(dy);
    if distance <= CLICK_ARRIVAL_RADIUS {
        return (0, 0);
    }
    let step = if run { RUN_STEP_FIXED } else { MOVE_STEP_FIXED };
    let travel = step.min(distance);
    let scale = travel / distance;
    ((dx * scale).round() as i32, (dy * scale).round() as i32)
}

/// True when two ground clicks form a run double-click.
pub fn is_double_click(
    previous: Option<(Instant, (f32, f32))>,
    now: Instant,
    cursor: (f32, f32),
) -> bool {
    let Some((previous_time, previous_cursor)) = previous else {
        return false;
    };
    if !cursor.0.is_finite() || !cursor.1.is_finite() {
        return false;
    }
    let elapsed = now.saturating_duration_since(previous_time);
    if elapsed > Duration::from_millis(DOUBLE_CLICK_WINDOW_MS) {
        return false;
    }
    let dx = cursor.0 - previous_cursor.0;
    let dy = cursor.1 - previous_cursor.1;
    dx * dx + dy * dy <= DOUBLE_CLICK_DISTANCE * DOUBLE_CLICK_DISTANCE
}

/// Original coarse HUD hit region: the right action column and bottom bar.
/// Clicks there must not spawn a movement-click sparkle.
pub fn over_hud_canvas(cursor: (f32, f32)) -> bool {
    if !cursor.0.is_finite() || !cursor.1.is_finite() {
        return true;
    }
    cursor.0 > UI_CANVAS_WIDTH as f32 * HUD_COARSE_X_FRACTION
        || cursor.1 > UI_CANVAS_HEIGHT as f32 * HUD_COARSE_Y_FRACTION
}

/// Deterministic movement-click sparkle state.
///
/// The sprite sequence is the 16-frame `tpage82.bin` ring (rows 6-7). One
/// game tick (100 ms) advances one frame; after 16 ticks the effect expires.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveClickSparkle {
    ground: [f32; 2],
    canvas: [f32; 2],
    elapsed_ticks: u32,
}

impl MoveClickSparkle {
    /// Start a new sparkle at the clicked ground point (world XY) and the
    /// canvas point where the click occurred.
    pub const fn new(ground: [f32; 2], canvas: [f32; 2]) -> Self {
        Self {
            ground,
            canvas,
            elapsed_ticks: 0,
        }
    }

    /// Clicked ground point in world units (X, Y).
    pub const fn ground(&self) -> [f32; 2] {
        self.ground
    }

    /// Canvas point of the original click.
    pub const fn canvas(&self) -> [f32; 2] {
        self.canvas
    }

    /// Ticks elapsed since the click.
    pub const fn elapsed_ticks(&self) -> u32 {
        self.elapsed_ticks
    }

    /// Current sprite frame, or `None` once the 16-frame sequence finished.
    pub fn frame(&self) -> Option<usize> {
        if self.elapsed_ticks >= MOVE_CLICK_SPARKLE_DURATION_TICKS {
            return None;
        }
        Some((self.elapsed_ticks as usize).min(CLICK_SPARKLE_FRAME_COUNT - 1))
    }

    /// Advance one game tick. Returns `true` while the effect is still active.
    pub fn advance_tick(&mut self) -> bool {
        if self.elapsed_ticks < MOVE_CLICK_SPARKLE_DURATION_TICKS {
            self.elapsed_ticks += 1;
        }
        self.frame().is_some()
    }
}

/// Return the clicked ground point only for an eligible ground-move click.
/// HUD clicks and non-movement outcomes (`Disabled`, interactions, attacks)
/// never produce a sparkle.
pub fn movement_click_sparkle_point(
    cursor_canvas: (f32, f32),
    outcome: &WorldClickOutcome,
    ground_point: Option<[f32; 2]>,
) -> Option<[f32; 2]> {
    if !matches!(outcome, WorldClickOutcome::MoveToLocation) {
        return None;
    }
    if over_hud_canvas(cursor_canvas) {
        return None;
    }
    let point = ground_point?;
    if !point[0].is_finite() || !point[1].is_finite() {
        return None;
    }
    Some(point)
}

/// Project a clicked ground point to 640x480 canvas coordinates so the
/// sparkle stays attached to that ground point as the camera moves.
pub fn click_sparkle_canvas_position(
    camera: Camera,
    output_size: (u32, u32),
    ground: [f32; 2],
    ground_z: f32,
) -> Option<[f32; 2]> {
    if !ground[0].is_finite() || !ground[1].is_finite() || !ground_z.is_finite() {
        return None;
    }
    let projected = project_world_position(camera, output_size, [ground[0], ground[1], ground_z])?;
    let canvas = output_to_ui_point(projected[0], projected[1], output_size.0, output_size.1);
    (canvas.0.is_finite() && canvas.1.is_finite()).then_some([canvas.0, canvas.1])
}

/// Context hover item under the pointer in the game view.
#[derive(Debug, Clone, PartialEq)]
pub enum LmbWorldHover {
    /// Living non-player character. `attackable` selects fight versus talk.
    Character { id: CharacterId, attackable: bool },
    /// Nearest in-range world object, item, door, or cart under the pointer.
    Target {
        target: WorldTarget,
        hover: HoverTarget,
    },
}

impl LmbWorldHover {
    /// Manual cursor-hover category for this target.
    pub fn hover_target(&self) -> HoverTarget {
        match self {
            Self::Character { attackable, .. } => {
                if *attackable {
                    HoverTarget::AttackableCharacter
                } else {
                    HoverTarget::TalkableCharacter
                }
            }
            Self::Target { hover, .. } => *hover,
        }
    }

    /// Resolve the seven-state cursor model for this hover.
    pub fn cursor_state(&self, cutscene: bool, target_action_active: bool) -> CursorState {
        CursorContext {
            cutscene,
            hover: self.hover_target(),
            target_action_active,
            target_valid: target_action_active && !cutscene,
        }
        .resolve()
    }
}

fn hover_target_for_world_target(target: &WorldTarget) -> HoverTarget {
    match target {
        WorldTarget::WorldItem { .. } => HoverTarget::PickableItem,
        WorldTarget::Object { .. } | WorldTarget::Door { .. } | WorldTarget::Cart { .. } => {
            HoverTarget::UsableObject
        }
        WorldTarget::Character { .. } => HoverTarget::TalkableCharacter,
    }
}

/// Resolve the world context target under a 640x480 canvas pointer in
/// interaction range. Living characters use the shared projected body hit
/// test; remaining world targets are projected at their ground point. Ties
/// prefer the first deterministic target from the session ordering.
pub fn world_hover_at_cursor(
    session: &GameSession,
    camera: Camera,
    output_size: (u32, u32),
    pointer: (f32, f32),
    radius: f32,
) -> Option<LmbWorldHover> {
    world_hover_at_cursor_with_visuals(session, camera, output_size, pointer, radius, None)
}

/// Same as [`world_hover_at_cursor`] with optional interpolated character,
/// door, and cart visual positions from the active presentation sample.
pub fn world_hover_at_cursor_with_visuals(
    session: &GameSession,
    camera: Camera,
    output_size: (u32, u32),
    pointer: (f32, f32),
    radius: f32,
    visuals: Option<&PresentationSample>,
) -> Option<LmbWorldHover> {
    if !pointer.0.is_finite() || !pointer.1.is_finite() || !radius.is_finite() || radius < 0.0 {
        return None;
    }
    if let Some(id) = target_character_at_screen_position_with_visuals(
        session,
        session.map(),
        camera,
        output_size,
        pointer,
        radius,
        visuals,
    ) {
        let attackable = session.character_is_attackable(id);
        return Some(LmbWorldHover::Character { id, attackable });
    }
    let world = session.map()?;
    let visuals =
        visuals.filter(|visuals| world.entry().level.eq_ignore_ascii_case(&visuals.map_key));
    let mut best: Option<(f32, LmbWorldHover)> = None;
    for target in session.world_targets_in_range() {
        if matches!(target, WorldTarget::Character { .. }) {
            continue;
        }
        let position = target.position();
        let height = world
            .height_at(i32::from(position.x), i32::from(position.y))
            .map(|value| value as f32)
            .unwrap_or(position.z as f32);
        let mut point = [f32::from(position.x), f32::from(position.y), height];
        if let Some(visuals) = visuals {
            match &target {
                WorldTarget::Door { id, .. } => {
                    if let Some(door) = visuals.doors.get(id)
                        && let Ok(entity) = session.entities().door(*id)
                        && let Some(component) = entity
                            .components
                            .iter()
                            .find(|component| component.is_present())
                    {
                        point = component.interpolated_position(door.closed_ratio);
                    }
                }
                WorldTarget::Cart { id, .. } => {
                    if let Some(cart) = visuals.carts.get(id)
                        && let Some(cart_position) = cart.position
                    {
                        let x = cart_position[0].round() as i32;
                        let y = cart_position[1].round() as i32;
                        let z = world
                            .height_at(x, y)
                            .map(|height| height as f32)
                            .unwrap_or(height);
                        point = [cart_position[0], cart_position[1], z];
                    }
                }
                _ => {}
            }
        }
        let Some(anchor) = project_world_position(camera, output_size, point) else {
            continue;
        };
        let canvas_anchor = output_to_ui_point(anchor[0], anchor[1], output_size.0, output_size.1);
        let dx = canvas_anchor.0 - pointer.0;
        let dy = canvas_anchor.1 - pointer.1;
        let distance_sq = dx * dx + dy * dy;
        if distance_sq > radius * radius {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(best_distance, _)| distance_sq < *best_distance)
        {
            let hover = hover_target_for_world_target(&target);
            best = Some((distance_sq, LmbWorldHover::Target { target, hover }));
        }
    }
    best.map(|(_, hover)| hover)
}

/// Outcome of one context-dependent primary world click.
#[derive(Debug, Clone, PartialEq)]
pub enum WorldClickOutcome {
    MoveToLocation,
    Disabled,
    BlockedInvalidTarget,
    NoTarget,
    Interaction {
        hover: HoverTarget,
        outcome: WorldInteractionOutcome,
    },
    Attack {
        selection: Option<TargetSelectionOutcome>,
        attack: PlayerAttackOutcome,
    },
}

impl WorldClickOutcome {
    /// HUD feedback line for outcomes that produce a visible result.
    pub fn message(&self) -> Option<String> {
        match self {
            Self::MoveToLocation | Self::Disabled => None,
            Self::BlockedInvalidTarget => Some("That target action is not valid".to_owned()),
            Self::NoTarget => Some("No target under the cursor".to_owned()),
            Self::Interaction { outcome, .. } => Some(outcome.message()),
            Self::Attack { selection, attack } => Some(match (selection, attack) {
                (
                    Some(TargetSelectionOutcome::Selected { target_name, .. }),
                    PlayerAttackOutcome::Hit { damage, died, .. },
                ) => {
                    let suffix = if *died { " (defeated)" } else { "" };
                    format!("Attacked {target_name} for {damage}{suffix}")
                }
                (Some(TargetSelectionOutcome::TargetNotAlive { target_name, .. }), _) => {
                    format!("{target_name} is not alive")
                }
                _ => player_attack_status(attack),
            }),
        }
    }
}

/// Execute a context-dependent LMB world action against the session. The
/// window calls this after dialogue priority and cutscene suppression.
pub fn execute_world_context_click(
    session: &mut GameSession,
    hover: Option<&LmbWorldHover>,
    action: CursorClickAction,
    cutscene: bool,
) -> WorldClickOutcome {
    if cutscene {
        return WorldClickOutcome::Disabled;
    }
    match action {
        CursorClickAction::MoveToLocation => WorldClickOutcome::MoveToLocation,
        CursorClickAction::Disabled => WorldClickOutcome::Disabled,
        CursorClickAction::BlockedInvalidTarget => WorldClickOutcome::BlockedInvalidTarget,
        CursorClickAction::InteractObject
        | CursorClickAction::PickupItem
        | CursorClickAction::TalkToCharacter => {
            let Some(hover) = hover else {
                return WorldClickOutcome::NoTarget;
            };
            let target = match hover {
                LmbWorldHover::Target { target, .. } => target.clone(),
                LmbWorldHover::Character { id, .. } => {
                    let Ok(character) = session.entities().character(*id) else {
                        return WorldClickOutcome::NoTarget;
                    };
                    WorldTarget::Character {
                        id: character.id,
                        name: character.script_id.clone(),
                        position: character.position,
                        distance: 0.0,
                    }
                }
            };
            let outcome = session.interact_with_world_target(&target);
            WorldClickOutcome::Interaction {
                hover: hover.hover_target(),
                outcome,
            }
        }
        CursorClickAction::AttackCharacter | CursorClickAction::ExecuteTarget => {
            let Some(hover) = hover else {
                return WorldClickOutcome::NoTarget;
            };
            let LmbWorldHover::Character { id, .. } = hover else {
                return WorldClickOutcome::BlockedInvalidTarget;
            };
            let selection = session.target_select_id(*id);
            let attack = session.player_attack_current();
            WorldClickOutcome::Attack {
                selection: Some(selection),
                attack,
            }
        }
    }
}

/// Deferred windowed action completed after the fade-out reaches black.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PendingSceneAction {
    NewGame(String),
    LoadSlot(i32),
    Quickload,
    Quit,
}

/// Windowed fade transition state. Replay/headless paths never use this
/// state machine; they advance the session fade clock on simulation ticks.
#[derive(Debug, Clone, PartialEq, Eq)]
enum SceneTransitionPhase {
    FadeOut(PendingSceneAction),
    FadeIn,
}

/// Run `opensoulbringer [play] ...` with a winit window.
pub fn run(args: &PlayArgs) -> AppResult<()> {
    let cli = CliOverrides {
        config: args.config.clone(),
        portable: args.portable,
        profile: args.profile.clone(),
        data_root: args.data_root.clone(),
        backend: args.backend,
        headless: args.headless,
        windowed: args.windowed,
        width: args.width,
        height: args.height,
        save_dir: args.save_dir.clone(),
        language: args.language,
        sets: args.sets.clone(),
        parity: args.parity,
    };
    let ctx = AppContext::from_cli(cli)?;
    let seed = args.seed.unwrap_or(0);
    let mut session = ctx.create_session(seed)?;
    if ctx.resolved.effective.render.output == crate::config::OutputSetting::Headless {
        return run_headless_play(args, &ctx, session);
    }
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    let audio = AudioRuntime::new(&ctx.game_root, &ctx.resolved, seed);
    let window_width = args
        .width
        .unwrap_or(ctx.resolved.effective.display.width)
        .clamp(1, MAX_DIMENSION);
    let window_height = args
        .height
        .unwrap_or(ctx.resolved.effective.display.height)
        .clamp(1, MAX_DIMENSION);
    let render_config = ctx
        .resolved
        .to_render_config()
        .map_err(|error| AppError::config(error.to_string()))?;

    let event_loop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut builder = EventLoop::builder();
        #[cfg(windows)]
        {
            use winit::platform::windows::EventLoopBuilderExtWindows;
            builder.with_any_thread(true);
        }
        builder.build()
    }));
    let event_loop = match event_loop_result {
        Ok(Ok(event_loop)) => event_loop,
        Ok(Err(error)) => {
            return Err(AppError::runtime(format!(
                "failed to create window event loop: {error}"
            )));
        }
        Err(_) => {
            return Err(AppError::runtime(
                "failed to create window event loop: windowing requires the main thread",
            ));
        }
    };
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = GameWindowApp::new(
        args,
        ctx,
        session,
        audio,
        render_config,
        window_width,
        window_height,
    );
    event_loop.run_app(&mut app).map_err(|error| {
        AppError::runtime(format!("window event loop terminated with error: {error}"))
    })?;
    match app.outcome.take() {
        Some(result) => result,
        None => Ok(()),
    }
}

/// Headless normal-play mode (`--headless` or `[render] output = "headless"`).
/// Loads a map/save, advances `--auto-quit-after-ticks` ticks (default 0), and
/// writes save-on-exit without opening a window or GPU device.
fn run_headless_play(args: &PlayArgs, ctx: &AppContext, mut session: GameSession) -> AppResult<()> {
    if let Some(target) = &args.load {
        ctx.load_save_target(&mut session, target)?;
        if let Some(map) = &args.map {
            let loaded = session.map().map(|world| world.entry().level.as_str());
            if loaded != Some(map.as_str()) {
                session.load_map(map).map_err(|error| {
                    AppError::runtime(format!("cannot load map '{map}': {error}"))
                })?;
            }
        }
    } else {
        let map = args.map.as_deref().unwrap_or("eriv");
        session
            .load_map(map)
            .map_err(|error| AppError::runtime(format!("cannot load map '{map}': {error}")))?;
    }
    let ticks = args.auto_quit_after_ticks.unwrap_or(0);
    for _ in 0..ticks {
        session.tick();
    }
    let slot = session
        .game_snapshot()
        .save
        .loaded_slot
        .filter(|slot| (0..=4).contains(slot))
        .unwrap_or(-1);
    let saved = ctx.save_session_slot(&mut session, slot, None)?;
    let map = session
        .map()
        .map(|world| world.entry().level.clone())
        .unwrap_or_else(|| "<none>".to_owned());
    println!(
        "play(headless): map={map} ticks={} slot={slot} saved={}",
        session.tick_count(),
        saved.display()
    );
    Ok(())
}

struct GameWindowApp {
    args: PlayArgs,
    ctx: AppContext,
    session: GameSession,
    audio: AudioRuntime,
    menu: MainMenuState,
    in_game: bool,
    screens: ScreenStack,
    console: DebugConsoleState,
    status: Option<String>,
    hovered_dialogue_row: Option<usize>,
    hovered_target: Option<CharacterId>,
    number_choices: bool,
    held_keys: HashSet<KeyCode>,
    suppressed_skip_keys: HashSet<KeyCode>,
    input_grace_until: Instant,
    cursor_canvas: (f32, f32),
    cursor_drag: CursorDragState,
    cursor_visibility: CursorVisibilityState,
    bindings: BindingMap,
    mouse: MouseSettings,
    pointer_capture: PointerCaptureState,
    focused: bool,
    right_button_down: bool,
    left_button_down: bool,
    click_destination: Option<[f32; 2]>,
    click_run: bool,
    click_sparkle: Option<MoveClickSparkle>,
    last_ground_click: Option<(Instant, (f32, f32))>,
    last_combo_stop_seen: u64,
    run_state: RunState,
    camera_pan: (f32, f32),
    dialogue_render_options: DialogueRenderOptions,
    dialogue_log_enabled: bool,
    dialogue_log_open: bool,
    inventory_options: InventoryViewOptions,
    inventory_filter_category: Option<ItemCategory>,
    inventory_tooltips: bool,
    quicksave_enabled: bool,
    render_config: RenderConfig,
    window_width: u32,
    window_height: u32,
    present_options: PresentOptions,
    persist_window: bool,
    window_state_path: PathBuf,
    window: Option<Arc<Window>>,
    instance: Option<wgpu::Instance>,
    renderer: Option<Renderer>,
    presenter: Option<WindowPresenter>,
    ui: Option<TextUiAssets>,
    terrain: Option<TerrainView>,
    camera_arbiter: Option<CameraArbiter>,
    resolved_camera_decision: Option<CameraDecision>,
    presentation_timeline: PresentationTimeline,
    gamma: GammaControl,
    world_resources: Option<WorldRenderResources>,
    current_map: Option<String>,
    map_model: WindowMapModel,
    transition: Option<SceneTransitionPhase>,
    transition_accumulated: Duration,
    accumulated: Duration,
    last_update: Instant,
    game_ticks_elapsed: u64,
    intro_active: bool,
    intro_played: bool,
    intro_texture: Option<TextureId>,
    intro_texture_size: Option<(u32, u32)>,
    initial_start_done: bool,
    saved_on_exit: bool,
    exit_requested: bool,
    outcome: Option<AppResult<()>>,
}

impl GameWindowApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        args: &PlayArgs,
        ctx: AppContext,
        mut session: GameSession,
        audio: AudioRuntime,
        render_config: RenderConfig,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        let qol = &ctx.resolved.effective.qol;
        session
            .dialogue_mut()
            .set_timing(dialogue_timing_for_text_display(
                ctx.resolved.effective.options.text_display,
            ));
        let number_choices = qol.number_choices;
        let (mut bindings, binding_warnings) = BindingMap::from_qol(qol);
        bindings.apply_target_arrow_policy(TargetArrowPolicy::DEFAULT);
        for warning in binding_warnings {
            eprintln!("warning: {warning}");
        }
        let mouse = MouseSettings::from_qol(qol);
        let pointer_capture = PointerCaptureState::new(qol.pointer_capture);
        let dialogue_render_options = dialogue_render_options_from_qol(qol);
        let dialogue_log_enabled = qol.dialogue_log;
        let inventory_options = InventoryViewOptions::from_qol(qol);
        let inventory_tooltips = qol.item_tooltips && ctx.resolved.effective.options.tooltips;
        let quicksave_enabled = ctx.resolved.effective.save.quicksave;
        let options_always_run = ctx.resolved.effective.options.always_run;
        let present_options = present_options_from_display_and_qol(
            &ctx.resolved.effective.display,
            &ctx.resolved.effective.qol,
        );
        let config_path = ctx.resolved.config_path.path.clone();
        let state_path = window_state_path(&config_path);
        let persist_window = ctx.resolved.effective.display.window_persist
            && ctx.resolved.effective.display.mode == DisplayMode::Windowed
            && sidecar_allowed(&config_path, &ctx.game_root);
        Self {
            args: args.clone(),
            ctx,
            session,
            audio,
            menu: MainMenuState::new(),
            in_game: false,
            screens: ScreenStack::new(),
            console: DebugConsoleState::new(),
            status: None,
            hovered_dialogue_row: None,
            hovered_target: None,
            number_choices,
            held_keys: HashSet::new(),
            suppressed_skip_keys: HashSet::new(),
            input_grace_until: Instant::now(),
            cursor_canvas: (0.0, 0.0),
            cursor_drag: CursorDragState::new(),
            cursor_visibility: CursorVisibilityState::new(),
            bindings,
            mouse,
            pointer_capture,
            focused: false,
            right_button_down: false,
            left_button_down: false,
            click_destination: None,
            click_run: false,
            click_sparkle: None,
            last_ground_click: None,
            last_combo_stop_seen: 0,
            run_state: RunState {
                options_always_run,
                ..RunState::default()
            },
            camera_pan: (0.0, 0.0),
            dialogue_render_options,
            dialogue_log_enabled,
            dialogue_log_open: false,
            inventory_options,
            inventory_filter_category: None,
            inventory_tooltips,
            quicksave_enabled,
            render_config,
            window_width,
            window_height,
            present_options,
            persist_window,
            window_state_path: state_path,
            window: None,
            instance: None,
            renderer: None,
            presenter: None,
            ui: None,
            terrain: None,
            camera_arbiter: None,
            resolved_camera_decision: None,
            presentation_timeline: PresentationTimeline::new(),
            gamma: GammaControl::new(),
            world_resources: None,
            current_map: None,
            map_model: WindowMapModel::new(),
            transition: None,
            transition_accumulated: Duration::ZERO,
            accumulated: Duration::ZERO,
            last_update: Instant::now(),
            game_ticks_elapsed: 0,
            intro_active: false,
            intro_played: false,
            intro_texture: None,
            intro_texture_size: None,
            initial_start_done: false,
            saved_on_exit: false,
            exit_requested: false,
            outcome: None,
        }
    }

    fn begin_intro_or_start(&mut self, event_loop: &ActiveEventLoop) {
        if !self.intro_played {
            let intro_path = resolve_intro_path(&self.ctx.game_root);
            let decision = decide_intro(
                self.audio.flags(),
                self.intro_played,
                self.args.skip_intro,
                false,
                intro_path,
            );
            match decision {
                IntroDecision::Play(path) => match self.audio.start_intro(&path) {
                    Ok(()) => {
                        self.intro_active = true;
                        self.intro_texture = None;
                        self.intro_texture_size = None;
                        self.accumulated = Duration::ZERO;
                        return;
                    }
                    Err(message) => {
                        eprintln!(
                            "warning: cannot start intro cutscene, continuing to main menu: {message}"
                        );
                        self.intro_played = true;
                    }
                },
                IntroDecision::Skip(reason) => {
                    self.intro_played = true;
                    if reason == IntroSkipReason::MissingAsset {
                        eprintln!(
                            "warning: intro cutscene data\\intro.bik not found, continuing to main menu"
                        );
                    }
                }
            }
        }
        self.start_configured_initial_content(event_loop);
    }

    fn start_configured_initial_content(&mut self, event_loop: &ActiveEventLoop) {
        if self.initial_start_done {
            return;
        }
        self.initial_start_done = true;
        if let Some(map) = self.args.map.clone() {
            self.start_new_game(&map);
            if self.args.auto_quit_after_ticks.is_some() && !self.in_game {
                if let Some(status) = self.status.clone() {
                    eprintln!("error: {status}");
                    self.outcome = Some(Err(AppError::runtime(status)));
                    event_loop.exit();
                }
            }
        } else if let Some(target) = self.args.load.clone() {
            self.load_game_target(&target);
            if self.args.auto_quit_after_ticks.is_some() && !self.in_game {
                if let Some(status) = self.status.clone() {
                    eprintln!("error: {status}");
                    self.outcome = Some(Err(AppError::runtime(status)));
                    event_loop.exit();
                }
            }
        } else if self.args.auto_quit_after_ticks.is_some() {
            self.start_new_game("eriv");
            if !self.in_game {
                if let Some(status) = self.status.clone() {
                    eprintln!("error: {status}");
                    self.outcome = Some(Err(AppError::runtime(status)));
                    event_loop.exit();
                }
            }
        }
    }

    fn advance_intro(&mut self, dt: Duration, event_loop: &ActiveEventLoop) {
        let dt_ms = u64::try_from(dt.as_millis()).unwrap_or(u64::MAX);
        let tick = self.audio.advance_cutscene(dt_ms);
        if let Some(message) = &tick.error {
            eprintln!("warning: intro cutscene failed, continuing to main menu: {message}");
        }
        if tick.skipped {
            println!("window: intro skipped");
        }
        if tick.finished || tick.skipped || tick.error.is_some() {
            self.finish_intro(event_loop);
        }
    }

    fn skip_intro(&mut self, event_loop: &ActiveEventLoop) {
        if !self.intro_active {
            return;
        }
        let _ = self.audio.skip_cutscene();
        self.finish_intro(event_loop);
    }

    fn finish_intro(&mut self, event_loop: &ActiveEventLoop) {
        self.intro_active = false;
        self.intro_played = true;
        self.input_grace_until = Instant::now() + INTRO_INPUT_GRACE;
        self.held_keys.clear();
        self.audio.clear_cutscene();
        if let Some(texture) = self.intro_texture.take() {
            if let Some(renderer) = self.renderer.as_mut() {
                let _ = renderer.release_texture(texture);
            }
        }
        self.intro_texture_size = None;
        self.accumulated = Duration::ZERO;
        self.last_update = Instant::now();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        self.start_configured_initial_content(event_loop);
    }

    fn create_windowed_renderer(&mut self, event_loop: &ActiveEventLoop) -> AppResult<()> {
        let monitors: Vec<MonitorRect> = event_loop
            .available_monitors()
            .map(|monitor| {
                let position = monitor.position();
                let size = monitor.size();
                MonitorRect::new(position.x, position.y, size.width, size.height)
            })
            .collect();
        let restore = if self.persist_window {
            load_window_placement(&self.window_state_path, &monitors)
        } else {
            None
        };
        let mut attributes = Window::default_attributes()
            .with_title(format!("OpenSoulbringer {}", crate::VERSION))
            .with_resizable(true);
        match self.ctx.resolved.effective.display.mode {
            DisplayMode::Borderless | DisplayMode::Fullscreen => {
                attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
            }
            DisplayMode::Windowed => {
                if let Some(placement) = restore {
                    attributes = attributes
                        .with_inner_size(PhysicalSize::new(placement.width, placement.height))
                        .with_position(PhysicalPosition::new(placement.x, placement.y));
                } else {
                    attributes = attributes.with_inner_size(LogicalSize::new(
                        f64::from(self.window_width),
                        f64::from(self.window_height),
                    ));
                }
            }
        }
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| AppError::runtime(format!("failed to create window: {error}")))?;
        let window = Arc::new(window);
        let initial = window.inner_size();
        let width = initial.width.clamp(1, MAX_DIMENSION);
        let height = initial.height.clamp(1, MAX_DIMENSION);

        let mut failures = Vec::new();
        let mut created = None;
        for &kind in backend_order(self.render_config.backend) {
            let instance = instance_for_backend(kind);
            let surface = match instance.create_surface(window.clone()) {
                Ok(surface) => surface,
                Err(error) => {
                    failures.push(format!("{}: create surface failed: {error}", kind.as_str()));
                    continue;
                }
            };
            let options = wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
                apply_limit_buckets: false,
            };
            let adapter = match block_on(instance.request_adapter(&options)) {
                Ok(adapter) => adapter,
                Err(error) => {
                    failures.push(format!("{}: {error}", kind.as_str()));
                    continue;
                }
            };
            let info = adapter.get_info();
            let Some(actual_backend) = backend_kind_from_wgpu(info.backend) else {
                failures.push(format!(
                    "{}: adapter '{}' reported unsupported backend {:?}",
                    kind.as_str(),
                    info.name,
                    info.backend
                ));
                continue;
            };
            let (device, queue) = match create_device(&adapter) {
                Ok(pair) => pair,
                Err(error) => {
                    failures.push(format!(
                        "{}: device request failed for '{}': {error}",
                        kind.as_str(),
                        info.name
                    ));
                    continue;
                }
            };
            let mut render_config = self.render_config.clone();
            render_config.output = crate::renderer::OutputMode::Windowed;
            let renderer = Renderer::from_parts(
                render_config,
                actual_backend,
                info.name,
                adapter,
                device,
                queue,
            );
            created = Some((instance, surface, renderer));
            break;
        }
        let Some((instance, surface, renderer)) = created else {
            return Err(AppError::runtime(format!(
                "no renderer adapter available for {:?}: {}",
                self.render_config.backend,
                failures.join("; ")
            )));
        };
        let mut renderer = renderer;
        let presenter = WindowPresenter::new_with_options(
            surface,
            &renderer,
            width,
            height,
            self.ctx.resolved.effective.display.vsync,
            self.present_options,
        )
        .map_err(|error| AppError::runtime(format!("window presenter failed: {error}")))?;

        let text_options = TextRenderOptions::new(
            self.ctx.resolved.effective.qol.ui_text_scale,
            self.ctx.resolved.effective.qol.ui_text_contrast,
        );
        match load_ui_assets_for_language_with_options(
            &mut renderer,
            &self.ctx.data_dir,
            self.ctx.resolved.effective.language.current,
            text_options,
        ) {
            Ok(assets) => {
                self.screens.set_text_scale(assets.text_scale());
                self.console.set_text_scale(assets.text_scale());
                self.ui = Some(assets);
            }
            Err(reason) => {
                eprintln!("warning: UI assets unavailable, drawing placeholder UI: {reason}");
                self.ui = None;
            }
        }

        self.window = Some(window);
        self.instance = Some(instance);
        self.renderer = Some(renderer);
        self.presenter = Some(presenter);
        Ok(())
    }

    fn refresh_world_resources(&mut self) {
        self.hovered_target = None;
        self.resolved_camera_decision = None;
        self.presentation_timeline.clear();
        if let (Some(renderer), Some(mut resources)) =
            (self.renderer.as_mut(), self.world_resources.take())
        {
            resources.release(renderer);
        }
        if let (Some(renderer), Some(mut view)) = (self.renderer.as_mut(), self.terrain.take()) {
            view.release(renderer);
        }
        self.camera_arbiter = None;
        let Some(world) = self.session.map() else {
            self.current_map = None;
            return;
        };
        self.current_map = Some(world.entry().level.clone());
        let camera_preference = self.args.camera;
        let data_root = self.ctx.game_root.clone();
        let save_camera = self.session.loaded_camera_section();
        let text_options = TextRenderOptions::new(
            self.ctx.resolved.effective.qol.ui_text_scale,
            self.ctx.resolved.effective.qol.ui_text_contrast,
        );
        if let Some(renderer) = self.renderer.as_mut() {
            let prepared = if camera_preference == CameraPreference::Follow {
                TerrainView::prepare_following_with_options(
                    renderer,
                    &data_root,
                    world,
                    &self.session,
                    text_options,
                )
            } else {
                TerrainView::prepare_with_options(
                    renderer,
                    &data_root,
                    world,
                    save_camera.as_ref(),
                    camera_preference,
                    text_options,
                )
            };
            match prepared {
                Ok(view) => {
                    if camera_preference == CameraPreference::Save
                        && view.camera_source() != CameraSource::Save
                    {
                        eprintln!(
                            "warning: --camera save requested but no usable save CAM section is loaded; using default camera"
                        );
                    }
                    for warning in view.warnings() {
                        eprintln!("warning: {warning}");
                    }
                    let mut arbiter = CameraArbiter::new(
                        world,
                        save_camera.as_ref(),
                        camera_preference,
                        cam_presets_from_world(world),
                    );
                    let decision = arbiter.resolve(world, &self.session);
                    self.terrain = Some(view);
                    self.camera_arbiter = Some(arbiter);
                    self.resolved_camera_decision = Some(decision);
                    self.snap_presentation_timeline();
                    return;
                }
                Err(error) => {
                    eprintln!(
                        "warning: render3d terrain unavailable for map '{}': {error}; falling back to orthographic world preview",
                        world.entry().level
                    );
                }
            }
        }
        let pages = match WorldTilePages::load_for_world(world) {
            Ok(pages) => pages,
            Err(error) => {
                eprintln!("warning: cannot load level b16 pages, using color-coded tiles: {error}");
                WorldTilePages::empty(world.level_dir())
            }
        };
        if pages.page_count() == 0 {
            return;
        }
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        match WorldRenderResources::upload(renderer, &pages) {
            Ok(resources) => self.world_resources = Some(resources),
            Err(error) => {
                self.status = Some(format!("warning: world texture upload failed: {error}"));
            }
        }
    }

    fn begin_transition(&mut self, action: PendingSceneAction) {
        if self.transition.is_some() || self.exit_requested {
            return;
        }
        let level = self.session.presentation().fade.level;
        if level >= 100 {
            self.session.start_fade(100, 0);
        } else {
            self.session.start_fade(100, TRANSITION_FADE_TICKS);
        }
        self.transition = Some(SceneTransitionPhase::FadeOut(action));
        self.transition_accumulated = Duration::ZERO;
        self.accumulated = Duration::ZERO;
        self.held_keys.clear();
        self.right_button_down = false;
        self.left_button_down = false;
        self.click_destination = None;
        self.click_run = false;
        self.click_sparkle = None;
        self.snap_presentation_timeline();
        self.refresh_pointer_capture();
    }

    fn begin_scene_fade_in(&mut self) {
        self.session.restart_fade(100, 0, TRANSITION_FADE_TICKS);
        self.transition = Some(SceneTransitionPhase::FadeIn);
        self.transition_accumulated = Duration::ZERO;
        self.accumulated = Duration::ZERO;
        self.snap_presentation_timeline();
    }

    fn transition_ready_to_finish(&self) -> bool {
        let fade = &self.session.presentation().fade;
        match self.transition {
            Some(SceneTransitionPhase::FadeOut(_)) => !fade.active && fade.level >= 100,
            Some(SceneTransitionPhase::FadeIn) => !fade.active,
            None => false,
        }
    }

    fn step_transition_tick(&mut self, event_loop: &ActiveEventLoop) {
        let Some(phase) = self.transition.clone() else {
            return;
        };
        match phase {
            SceneTransitionPhase::FadeOut(action) => {
                self.session.advance_fade_clock();
                let fade = &self.session.presentation().fade;
                if !fade.active && fade.level >= 100 {
                    self.finish_transition_action(action, event_loop);
                }
            }
            SceneTransitionPhase::FadeIn => {
                self.session.advance_fade_clock();
                if !self.session.presentation().fade.active {
                    self.transition = None;
                    self.transition_accumulated = Duration::ZERO;
                }
            }
        }
    }

    fn finish_transition_action(
        &mut self,
        action: PendingSceneAction,
        event_loop: &ActiveEventLoop,
    ) {
        match action {
            PendingSceneAction::Quit => {
                self.transition = None;
                self.transition_accumulated = Duration::ZERO;
                self.finish_quit(event_loop);
            }
            PendingSceneAction::NewGame(map) => {
                if self.apply_new_game(&map) {
                    self.begin_scene_fade_in();
                } else {
                    self.transition = None;
                    self.transition_accumulated = Duration::ZERO;
                }
            }
            PendingSceneAction::LoadSlot(slot) => {
                if self.apply_load_slot(slot) {
                    self.begin_scene_fade_in();
                } else {
                    self.transition = None;
                    self.transition_accumulated = Duration::ZERO;
                }
            }
            PendingSceneAction::Quickload => {
                if self.apply_quickload() {
                    self.begin_scene_fade_in();
                } else {
                    self.transition = None;
                    self.transition_accumulated = Duration::ZERO;
                }
            }
        }
    }

    fn start_new_game(&mut self, map: &str) {
        if self.apply_new_game(map) {
            self.begin_scene_fade_in();
        }
    }

    fn apply_new_game(&mut self, map: &str) -> bool {
        match self.session.load_map(map) {
            Ok(_) => {
                self.audio.sync_session_events(&self.session);
                self.refresh_world_resources();
                self.enter_game();
                true
            }
            Err(error) => {
                self.in_game = false;
                self.status = Some(format!("New Game failed for map '{map}': {error}"));
                false
            }
        }
    }

    fn load_game_target(&mut self, target: &str) {
        if self.apply_load_target(target) {
            self.begin_scene_fade_in();
        }
    }

    fn apply_load_target(&mut self, target: &str) -> bool {
        match self.ctx.load_save_target(&mut self.session, target) {
            Ok(description) => {
                self.audio.sync_session_events(&self.session);
                self.refresh_world_resources();
                self.status = None;
                self.enter_game();
                println!("window: loaded save {description}");
                true
            }
            Err(error) => {
                self.in_game = false;
                self.status = Some(format!("Load Game failed: {error}"));
                false
            }
        }
    }

    fn enter_game(&mut self) {
        self.in_game = true;
        self.transition = None;
        self.transition_accumulated = Duration::ZERO;
        self.apply_runtime_options();
        self.screens.clear();
        self.hovered_dialogue_row = None;
        self.hovered_target = None;
        self.held_keys.clear();
        self.input_grace_until = Instant::now() + INTRO_INPUT_GRACE;
        self.dialogue_log_open = false;
        self.console.close();
        self.camera_pan = (0.0, 0.0);
        self.right_button_down = false;
        self.left_button_down = false;
        self.click_destination = None;
        self.click_run = false;
        self.click_sparkle = None;
        self.last_ground_click = None;
        self.refresh_pointer_capture();
        if let Some(arbiter) = self.camera_arbiter.as_mut() {
            arbiter.reset_controls();
        }
        self.accumulated = Duration::ZERO;
        self.last_update = Instant::now();
        self.game_ticks_elapsed = 0;
        self.saved_on_exit = false;
        if self
            .status
            .as_deref()
            .is_some_and(|line| line.starts_with("warning:"))
        {
            eprintln!("{}", self.status.as_deref().unwrap_or(""));
            self.status = None;
        } else {
            self.status = None;
        }
        self.session.set_combo_editor_open(false);
        self.session.refresh_action_sidebar();
        self.last_combo_stop_seen = self.session.combo_stop_sequence();
        let _ = self.session.take_shop_panel_request();
        let _ = self.session.take_spell_panel_request();
        self.session.refresh_world_target();
        self.map_model.sync(&self.session);
        self.snap_presentation_timeline();
    }

    fn player_facing(&self) -> Option<f32> {
        self.session
            .entities()
            .find_character_by_name("P")
            .map(|character| character.facing)
            .filter(|facing| facing.is_finite())
    }

    /// Resolve the active camera pose for camera-relative movement.
    ///
    /// Returns `None` for static camera preferences, when no camera arbiter
    /// exists, or when no map is loaded. Dynamic follow and script camera
    /// poses resolve here before movement so a yaw control applies on the same
    /// tick.
    fn active_movement_camera(&mut self) -> Option<Camera> {
        let arbiter = self.camera_arbiter.as_mut()?;
        if !arbiter.is_dynamic() {
            return None;
        }
        let world = self.session.map()?;
        Some(arbiter.resolve(world, &self.session).camera)
    }

    fn sync_camera_pose(&mut self) {
        let Some(arbiter) = self.camera_arbiter.as_mut() else {
            return;
        };
        let Some(world) = self.session.map() else {
            return;
        };
        let decision = arbiter.resolve(world, &self.session);
        self.resolved_camera_decision = Some(decision);
        if let (Some(terrain), Some(renderer)) = (self.terrain.as_mut(), self.renderer.as_mut()) {
            terrain.apply_camera(renderer, world, decision.camera, decision.source);
        }
    }

    /// Capture a presentation-only snapshot using the last resolved camera.
    fn capture_presentation_snapshot(&self) -> Option<PresentationSample> {
        let (camera, source) = if let Some(decision) = self.resolved_camera_decision {
            (decision.camera, decision.source)
        } else if let Some(arbiter) = self.camera_arbiter.as_ref() {
            let decision = arbiter.decision();
            (decision.camera, decision.source)
        } else if let Some(terrain) = self.terrain.as_ref() {
            (terrain.camera(), terrain.camera_source())
        } else {
            return None;
        };
        capture_presentation_sample(&self.session, camera, source)
    }

    /// Snap the presentation timeline to the current session state.
    fn snap_presentation_timeline(&mut self) {
        self.snap_presentation_timeline_with_persistence(false);
    }

    fn snap_presentation_timeline_with_persistence(&mut self, persistent: bool) {
        match self.capture_presentation_snapshot() {
            Some(sample) => {
                if persistent {
                    self.presentation_timeline.snap_persistent(sample);
                } else {
                    self.presentation_timeline.snap(sample);
                }
            }
            None => self.presentation_timeline.clear(),
        }
    }

    fn hold_presentation_current(&mut self) {
        if self.presentation_timeline.has_sample() {
            self.presentation_timeline.hold_current();
        }
    }

    /// Re-resolve the camera arbiter after a camera control input and update
    /// the timeline camera immediately without disturbing character
    /// interpolation.
    fn refresh_camera_control_decision(&mut self) {
        let Some(world) = self.session.map() else {
            return;
        };
        let Some(arbiter) = self.camera_arbiter.as_mut() else {
            return;
        };
        let decision = arbiter.resolve(world, &self.session);
        self.resolved_camera_decision = Some(decision);
        let camera_state = &self.session.presentation().camera;
        self.presentation_timeline.snap_camera(
            decision.camera,
            decision.source,
            camera_state.cut_count,
            camera_state.centre_count,
        );
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// Resolve the visual sample passed to the additive interpolated draw path.
    fn presentation_visuals_for_render(&mut self) -> Option<PresentationSample> {
        if !self.in_game || self.terrain.is_none() {
            return None;
        }
        let force_current = presentation_force_current(
            self.intro_active,
            self.transition.is_some(),
            self.screens.is_empty(),
            self.session.combo_editor().open(),
            self.console.is_open(),
            self.console.is_paused(),
        );
        if force_current {
            // Modal/paused/mutated state renders the live session and live
            // resolved camera rather than a cached tick snapshot.
            self.sync_camera_pose();
            self.snap_presentation_timeline_with_persistence(
                self.presentation_timeline.is_persistent_snap(),
            );
            self.presentation_timeline.current().cloned()
        } else {
            self.presentation_timeline.visual_sample()
        }
    }

    fn active_visual_sample(&self) -> Option<PresentationSample> {
        if !self.in_game || self.terrain.is_none() {
            return None;
        }
        self.presentation_timeline.visual_sample()
    }

    fn set_feedback(&mut self, message: String) {
        if self.in_game {
            self.session.push_hud_message(message, 30);
            self.status = None;
        } else {
            self.status = Some(message);
        }
    }

    fn adjust_gamma(&mut self, delta_steps: i32) {
        let value = self.gamma.adjust(delta_steps);
        if let Some(presenter) = self.presenter.as_mut() {
            presenter.set_gamma(value);
        }
        self.set_feedback(self.gamma.label());
    }

    fn handle_menu_action(&mut self, action: Option<MainMenuAction>, event_loop: &ActiveEventLoop) {
        let Some(action) = action else {
            return;
        };
        match action {
            MainMenuAction::NewGame => {
                let map = self.args.map.clone().unwrap_or_else(|| "eriv".to_owned());
                self.begin_transition(PendingSceneAction::NewGame(map));
            }
            MainMenuAction::LoadGame => {
                self.open_load_game_screen();
            }
            MainMenuAction::Options => {
                self.open_options_screen();
            }
            MainMenuAction::Credits => {
                self.open_credits_screen();
            }
            MainMenuAction::Quit => self.request_quit(event_loop),
        }
    }

    fn open_screen_kind(&mut self, kind: ScreenOpen) {
        match kind {
            ScreenOpen::LoadGame => self.open_load_game_screen(),
            ScreenOpen::SaveGame => self.open_save_game_screen(),
            ScreenOpen::Options => self.open_options_screen(),
            ScreenOpen::Credits => self.open_credits_screen(),
        }
    }

    fn open_load_game_screen(&mut self) {
        self.status = None;
        let slots = list_save_slots(&self.ctx, SlotListPurpose::LoadGame);
        self.screens
            .push(Screen::LoadGame(SlotListState::for_load(slots)));
    }

    fn open_save_game_screen(&mut self) {
        self.status = None;
        let slots = list_save_slots(&self.ctx, SlotListPurpose::SaveGame);
        self.screens
            .push(Screen::SaveGame(SlotListState::for_save(slots)));
    }

    fn open_options_screen(&mut self) {
        self.status = None;
        self.screens
            .push(Screen::Options(OptionsState::from_settings(
                &self.ctx.resolved.effective,
            )));
    }

    /// Apply effective options that have live consumers (audio buses,
    /// inventory tooltip gate, dialogue text timing).
    fn apply_runtime_options(&mut self) {
        let effective = self.ctx.resolved.effective.clone();
        let volumes = effective.to_audio_volumes();
        self.audio.apply_base_volumes(volumes);
        self.session.audio_mut().set_volumes(volumes);
        self.inventory_tooltips = effective.qol.item_tooltips && effective.options.tooltips;
        self.run_state.options_always_run = effective.options.always_run;
        self.session
            .dialogue_mut()
            .set_timing(dialogue_timing_for_text_display(
                effective.options.text_display,
            ));
    }

    /// Commit edited options through the profile-aware config path and apply
    /// them live. Writes the config atomically with the existing save helper.
    fn apply_options_values(&mut self, values: &OptionsValues) -> Result<(), String> {
        let previous = self.ctx.resolved.effective.clone();
        let mut edited = previous.clone();
        values.apply_to_effective(&mut edited);
        if edited == previous {
            return Ok(());
        }
        edited
            .validate_with_source("options")
            .map_err(|error| error.to_string())?;
        let path = self.ctx.resolved.config_path.path.clone();
        let mut base = self.ctx.resolved.base_config.clone();
        base.commit_effective_changes(&edited.profile, &previous, &edited)
            .map_err(|error| error.to_string())?;
        base.save_file(&path, &SaveOptions::default())
            .map_err(|error| error.to_string())?;
        self.ctx.resolved.base_config = base;
        self.ctx.resolved.effective = edited.clone();
        self.ctx.resolved.parity_affecting = edited.parity_affecting();
        self.ctx.resolved.config_exists = true;
        self.ctx.resolved.config_sha256 = crate::config::sha256_file_or_empty(&path);
        self.apply_runtime_options();
        Ok(())
    }

    /// Persist/apply an options edit if the Options screen changed values
    /// during the last input dispatch.
    fn sync_options_after_change(&mut self, before: Option<OptionsValues>) {
        let Some(before) = before else {
            return;
        };
        let Some(after) = self.screens.options_values() else {
            return;
        };
        if after == before {
            return;
        }
        if let Err(error) = self.apply_options_values(&after) {
            self.screens.push_message("Error saving options!", error);
        }
    }

    fn dispatch_screen_input(&mut self, input: ScreenInput, event_loop: &ActiveEventLoop) {
        let before = self.screens.options_values();
        let outcome = self.screens.handle_input(input);
        self.sync_options_after_change(before);
        self.handle_screen_outcome(outcome, event_loop);
        self.sync_shop_screen();
        self.sync_journal_screen();
        self.sync_spell_screen();
    }

    fn dispatch_screen_click(&mut self, x: f32, y: f32, event_loop: &ActiveEventLoop) {
        let before = self.screens.options_values();
        let outcome = self.screens.pointer_click(x, y);
        self.sync_options_after_change(before);
        self.handle_screen_outcome(outcome, event_loop);
        self.sync_shop_screen();
        self.sync_journal_screen();
        self.sync_spell_screen();
    }

    fn open_credits_screen(&mut self) {
        self.status = None;
        let state = CreditsState::from_context(&self.ctx.resolved.effective, &self.ctx.game_root);
        self.screens.push(Screen::Credits(state));
    }

    fn open_inventory_screen(&mut self) {
        let state = InventoryState::new(self.inventory_filter_category, 0);
        let row_count = inventory_entry_count(&self.session, &state, &self.inventory_options);
        let mut state = state;
        state.set_row_count(row_count);
        self.screens.push(Screen::Inventory(state));
    }

    fn open_journal_screen(&mut self) {
        let entry_count = self.session.quest_log().len();
        let mut state = JournalState::new(entry_count);
        if let (Some(renderer), Some(assets)) = (self.renderer.as_mut(), self.ui.as_ref()) {
            if let Ok(layout) = journal_layout_for_assets(renderer, assets) {
                state.set_layout(layout);
            }
        }
        self.screens.push(Screen::Journal(state));
        self.sync_journal_screen();
    }

    fn open_character_screen(&mut self) {
        self.status = None;
        let state = character_panel_state_from_session(&self.session);
        self.screens.push(Screen::Character(state));
    }

    fn open_game_over_screen(&mut self, request: GameOverRequest) {
        if matches!(self.screens.top(), Some(Screen::GameOver(_))) {
            return;
        }
        self.screens
            .push(Screen::GameOver(GameOverState::from_request(request)));
        self.held_keys.clear();
        self.right_button_down = false;
        self.left_button_down = false;
        self.reset_click_move();
        self.snap_presentation_timeline_with_persistence(true);
        self.refresh_pointer_capture();
    }

    fn open_pause_screen(&mut self) {
        self.screens.push(Screen::Pause(PauseState::new()));
        self.status = None;
    }

    fn cycle_inventory_filter(&mut self) {
        if let Some(Screen::Inventory(state)) = self.screens.top_mut() {
            state.cycle_filter();
        }
        self.sync_inventory_screen();
    }

    fn sync_inventory_screen(&mut self) {
        let Some(Screen::Inventory(state)) = self.screens.top() else {
            return;
        };
        let snapshot_state = state.clone();
        let row_count =
            inventory_entry_count(&self.session, &snapshot_state, &self.inventory_options);
        self.inventory_filter_category = snapshot_state.filter_category;
        if let Some(Screen::Inventory(state)) = self.screens.top_mut() {
            state.set_row_count(row_count);
        }
    }

    fn sync_shop_screen(&mut self) {
        let Some(Screen::Shop(state)) = self.screens.top() else {
            return;
        };
        let mut snapshot = state.clone();
        sync_shop_state(&self.session, &mut snapshot);
        if let Some(Screen::Shop(state)) = self.screens.top_mut() {
            *state = snapshot;
        }
    }

    fn sync_journal_screen(&mut self) {
        let Some(Screen::Journal(state)) = self.screens.top() else {
            return;
        };
        let mut snapshot = state.clone();
        sync_journal_state(&self.session, &mut snapshot);
        let layout = snapshot.layout;
        let body_limit = if let Some(assets) = self.ui.as_ref() {
            let view = journal_view_from_session(&self.session, &snapshot);
            journal_body_scroll_limit(assets, layout, &view)
        } else {
            0
        };
        snapshot.set_body_max_scroll(body_limit);
        if let Some(Screen::Journal(state)) = self.screens.top_mut() {
            *state = snapshot;
        }
    }

    fn sync_spell_screen(&mut self) {
        let Some(Screen::Spell(state)) = self.screens.top() else {
            return;
        };
        let mut snapshot = state.clone();
        sync_spell_state(&self.session, &mut snapshot);
        if let Some(Screen::Spell(state)) = self.screens.top_mut() {
            *state = snapshot;
        }
    }

    fn poll_shop_panel_request(&mut self) {
        let Some(panel) = self.session.take_shop_panel_request() else {
            return;
        };
        if !self.in_game || !self.screens.is_empty() {
            return;
        }
        let mut state = shop_state_from_session(&self.session, &panel);
        sync_shop_state(&self.session, &mut state);
        self.screens.push(Screen::Shop(state));
        self.reset_input_state_after_screen_open();
    }

    fn poll_spell_panel_request(&mut self) {
        if poll_spell_panel_request_into_stack(&mut self.session, self.in_game, &mut self.screens) {
            self.reset_input_state_after_screen_open();
        }
    }

    fn perform_inventory_action(&mut self, action: InventoryScreenAction) {
        let Some(Screen::Inventory(state)) = self.screens.top_mut() else {
            return;
        };
        match action {
            InventoryScreenAction::UseSelected => {
                let _ =
                    use_selected_inventory_item(&mut self.session, state, &self.inventory_options);
            }
            InventoryScreenAction::EquipSelected => {
                let _ = equip_selected_inventory_item(
                    &mut self.session,
                    state,
                    &self.inventory_options,
                );
            }
            InventoryScreenAction::UnequipSelected => {
                let _ = unequip_selected_inventory_item(
                    &mut self.session,
                    state,
                    &self.inventory_options,
                );
            }
            InventoryScreenAction::DropSelected => {
                let _ =
                    drop_selected_inventory_item(&mut self.session, state, &self.inventory_options);
            }
            InventoryScreenAction::ExamineSelected => {
                let _ = examine_selected_inventory_item(
                    &mut self.session,
                    state,
                    &self.inventory_options,
                );
            }
            InventoryScreenAction::CycleFilter => {
                state.cycle_filter();
                refresh_inventory_state(&self.session, state, &self.inventory_options);
            }
        }
        self.inventory_filter_category = state.filter_category;
    }
    fn apply_load_slot(&mut self, slot: i32) -> bool {
        match load_save_slot(&self.ctx, &mut self.session, slot) {
            Ok(description) => {
                self.audio.sync_session_events(&self.session);
                self.refresh_world_resources();
                self.status = None;
                self.enter_game();
                println!("window: loaded save {description}");
                true
            }
            Err(error) => {
                self.screens.push_message("Error loading game!", error);
                false
            }
        }
    }

    fn save_slot_from_screen(&mut self, slot: i32) {
        let name = self.screens.take_pending_save_name();
        match save_menu_slot(&self.ctx, &mut self.session, slot, name.as_deref(), None) {
            Ok(dir) => {
                let slots = list_save_slots(&self.ctx, SlotListPurpose::SaveGame);
                if let Some(Screen::SaveGame(state)) = self.screens.top_mut() {
                    state.refresh(slots);
                    state.clear_overwrite();
                    state.set_status(Some(format!(
                        "Saved to slot {} ({})",
                        slot + 1,
                        dir.display()
                    )));
                }
                println!("window: saved slot {slot} to {}", dir.display());
            }
            Err(error) => {
                if let Some(Screen::SaveGame(state)) = self.screens.top_mut() {
                    state.clear_overwrite();
                }
                self.screens.push_message("Error saving game!", error);
            }
        }
    }

    fn handle_screen_outcome(&mut self, outcome: ScreenOutcome, event_loop: &ActiveEventLoop) {
        match outcome {
            ScreenOutcome::None | ScreenOutcome::Closed => {}
            ScreenOutcome::LoadSlot(slot) => {
                self.begin_transition(PendingSceneAction::LoadSlot(slot))
            }
            ScreenOutcome::SaveSlot(slot) => self.save_slot_from_screen(slot),
            ScreenOutcome::OpenScreen(kind) => self.open_screen_kind(kind),
            ScreenOutcome::QuitConfirmed => self.request_quit(event_loop),
            ScreenOutcome::CharacterPanelClosed(commit) => {
                match self
                    .session
                    .apply_character_advancement(commit.stats, commit.carried_points)
                {
                    Ok(()) => {
                        let spent = commit.locked_points;
                        let carried = commit.carried_points;
                        self.set_feedback(format!(
                            "Character updated: {spent} point(s) locked, {carried} carried"
                        ));
                    }
                    Err(error) => {
                        self.screens
                            .push_message("Character update failed", error.to_string());
                    }
                }
            }
            ScreenOutcome::PlayerRespawn => {
                if self.session.retry_after_game_over() {
                    self.set_feedback("Returned to gameplay".to_owned());
                } else {
                    self.set_feedback("No player character to restore".to_owned());
                }
                self.held_keys.clear();
                self.reset_click_move();
                self.snap_presentation_timeline();
            }
            ScreenOutcome::ShopAction(action) => {
                let close = match self.screens.top_mut() {
                    Some(Screen::Shop(state)) => {
                        let close = perform_shop_action(&mut self.session, state, action);
                        if !close {
                            sync_shop_state(&self.session, state);
                        }
                        close
                    }
                    _ => false,
                };
                if close {
                    self.screens.pop();
                    self.held_keys.clear();
                    self.reset_click_move();
                    self.refresh_pointer_capture();
                }
            }
            ScreenOutcome::SpellAction(action) => {
                let close = match self.screens.top_mut() {
                    Some(Screen::Spell(state)) => {
                        let close = perform_spell_action(&mut self.session, state, action);
                        if !close {
                            sync_spell_state(&self.session, state);
                        }
                        close
                    }
                    _ => false,
                };
                if close {
                    self.screens.pop();
                    self.held_keys.clear();
                    self.reset_click_move();
                    self.refresh_pointer_capture();
                }
            }
        }
        self.refresh_pointer_capture();
    }

    fn modal_paused(&self) -> bool {
        self.in_game
            && (!self.screens.is_empty()
                || self.session.combo_editor().open()
                || self.console.is_open())
    }

    fn request_quit(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested {
            return;
        }
        self.console.close();
        if self.intro_active {
            self.finish_quit(event_loop);
            return;
        }
        if self.renderer.is_some() && self.window.is_some() {
            if matches!(
                self.transition,
                Some(SceneTransitionPhase::FadeOut(PendingSceneAction::Quit))
            ) {
                return;
            }
            if self.transition.is_some() {
                // Replace an in-flight transition with a quit fade.
                if matches!(self.transition, Some(SceneTransitionPhase::FadeIn)) {
                    let level = self.session.presentation().fade.level;
                    if level >= 100 {
                        self.session.start_fade(100, 0);
                    } else {
                        self.session.start_fade(100, TRANSITION_FADE_TICKS);
                    }
                }
                self.transition = Some(SceneTransitionPhase::FadeOut(PendingSceneAction::Quit));
                self.transition_accumulated = Duration::ZERO;
                self.accumulated = Duration::ZERO;
                self.held_keys.clear();
                self.right_button_down = false;
                self.left_button_down = false;
                self.click_destination = None;
                self.click_run = false;
                self.refresh_pointer_capture();
            } else {
                self.begin_transition(PendingSceneAction::Quit);
            }
            return;
        }
        self.finish_quit(event_loop);
    }

    fn finish_quit(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested {
            return;
        }
        self.exit_requested = true;
        if self.in_game && !self.saved_on_exit {
            let slot = self
                .session
                .game_snapshot()
                .save
                .loaded_slot
                .filter(|slot| (0..=4).contains(slot))
                .unwrap_or(-1);
            match self.ctx.save_session_slot(&mut self.session, slot, None) {
                Ok(dir) => {
                    self.saved_on_exit = true;
                    println!("window: saved on exit to {} (slot {slot})", dir.display());
                }
                Err(error) => {
                    eprintln!("error: save on exit failed: {error}");
                    self.outcome = Some(Err(error));
                    event_loop.exit();
                    return;
                }
            }
        }
        event_loop.exit();
    }

    /// True when the render3d HUD/cursor pass actually draws the software
    /// cursor in the game view. Menus, blocking screens, dialogue/cutscene
    /// HUD-hidden states, `HideMouse`/PhotoOn, and fallback rendering leave
    /// the OS cursor as the only pointer.
    fn software_cursor_drawn(&self) -> bool {
        let session_cursor_visible = self.session.presentation().ui_toggles.mouse_visible
            && hud_visible_from_session(&self.session);
        software_cursor_drawn_for(
            self.in_game,
            self.focused,
            self.intro_active,
            self.screens.is_empty(),
            self.console.is_open(),
            session_cursor_visible,
            self.terrain
                .as_ref()
                .is_some_and(TerrainView::render3d_hud_enabled),
        )
    }

    fn sync_cursor_visibility(&mut self) {
        let software_cursor = self.software_cursor_drawn();
        let capture_active = self.pointer_capture.active();
        if let Some(visible) =
            self.cursor_visibility
                .update(self.focused, software_cursor, capture_active)
        {
            if let Some(window) = self.window.as_ref() {
                window.set_cursor_visible(visible);
            }
        }
    }

    fn refresh_pointer_capture(&mut self) {
        let dragging = self.right_button_down
            && self.in_game
            && self.screens.is_empty()
            && !console_blocks_pointer(self.console.is_open());
        self.cursor_drag.set_rmb_down(dragging);
        let was_active = self.pointer_capture.active();
        self.pointer_capture
            .update(self.focused, dragging, self.in_game, self.modal_paused());
        let active = self.pointer_capture.active();
        if was_active != active {
            if let Some(window) = self.window.as_ref() {
                if active {
                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                } else {
                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                }
            }
        }
        self.sync_cursor_visibility();
    }

    fn current_hud_sparkle(&self) -> Option<HudClickSparkle> {
        let sparkle = self.click_sparkle?;
        let frame = sparkle.frame()?;
        let camera = self
            .active_visual_sample()
            .map(|sample| sample.camera)
            .or_else(|| self.projection_camera())?;
        let world = self.session.map()?;
        let ground = sparkle.ground();
        let z = world
            .height_at(ground[0].round() as i32, ground[1].round() as i32)
            .map(|height| height as f32)
            .unwrap_or(0.0);
        let center = click_sparkle_canvas_position(camera, self.render_output_size(), ground, z)?;
        Some(HudClickSparkle { center, frame })
    }

    /// True while player-initiated movement and world clicks must be
    /// suppressed: active cutscene/scripted control, `PlayerControl off`,
    /// dialogue speech/choice, or an open blocking screen/panel.
    fn player_input_locked(&self) -> bool {
        !self.screens.is_empty()
            || self.session.combo_editor().open()
            || console_blocks_pointer(self.console.is_open())
            || self.session.player_input_locked()
    }

    fn perform_player_attack(&mut self) {
        if self.player_input_locked() {
            return;
        }
        let outcome = self.session.player_attack_current();
        self.set_feedback(player_attack_status(&outcome));
        self.prune_hovered_target();
    }

    fn perform_player_interact(&mut self) {
        if self.player_input_locked() {
            return;
        }
        let outcome = self.session.interact_nearest_world();
        self.session.refresh_world_target();
        self.set_feedback(outcome.message());
    }

    fn perform_player_examine(&mut self) {
        if self.player_input_locked() {
            return;
        }
        let outcome = self.session.examine_nearest_world();
        self.session.refresh_world_target();
        self.set_feedback(outcome.message());
    }

    fn perform_player_take_all(&mut self) {
        if self.player_input_locked() {
            return;
        }
        let Some(container) = self.session.open_container().map(|view| view.container) else {
            self.set_feedback("No container is open".to_owned());
            return;
        };
        let outcome = self.session.take_all_from_container(container);
        self.session.refresh_world_target();
        self.set_feedback(outcome.message());
    }

    fn perform_player_use_key(&mut self) {
        if self.player_input_locked() {
            return;
        }
        let outcome = self.session.use_key_on_nearest_door();
        self.session.refresh_world_target();
        self.set_feedback(outcome.message());
    }

    fn perform_player_drop(&mut self) {
        if self.player_input_locked() {
            return;
        }
        let outcome = self.session.drop_first_inventory_item("P");
        self.session.refresh_world_target();
        self.set_feedback(outcome.message());
    }

    fn apply_target_outcome(&mut self, outcome: TargetSelectionOutcome) {
        self.set_feedback(match outcome {
            TargetSelectionOutcome::Selected { .. } => self
                .session
                .combat_target_info()
                .map(|info| target_info_status(&info))
                .unwrap_or_else(|| "Target selected".to_owned()),
            TargetSelectionOutcome::Cleared => "Target canceled".to_owned(),
            TargetSelectionOutcome::NoTargetAvailable => "No target available".to_owned(),
            TargetSelectionOutcome::UnknownTarget { name } => {
                format!("Unknown target '{name}'")
            }
            TargetSelectionOutcome::TargetNotAlive { target_name, .. } => {
                format!("{target_name} is not alive")
            }
        });
    }

    fn perform_target_action(&mut self, action: InputAction) {
        if self.player_input_locked() {
            return;
        }
        let outcome = match action {
            InputAction::TargetNearest => self.session.target_nearest(),
            InputAction::TargetLeft => self.session.target_left(),
            InputAction::TargetRight => self.session.target_right(),
            InputAction::TargetCancel => self.session.target_cancel(),
            _ => return,
        };
        self.apply_target_outcome(outcome);
    }

    fn hovered_target_at_cursor(&self) -> Option<CharacterId> {
        let terrain = self.terrain.as_ref()?;
        let visuals = self.active_visual_sample();
        target_character_at_screen_position_with_visuals(
            &self.session,
            self.session.map(),
            self.projection_camera().unwrap_or_else(|| terrain.camera()),
            terrain.size(),
            self.cursor_canvas,
            TARGET_SCREEN_RADIUS,
            visuals.as_ref(),
        )
    }

    fn prune_hovered_target(&mut self) {
        let Some(id) = self.hovered_target else {
            return;
        };
        let alive = self
            .session
            .entities()
            .find_character(id)
            .is_some_and(|character| character.is_alive());
        if !alive {
            self.hovered_target = None;
        }
    }

    fn target_arrow_context_active(&self) -> bool {
        if self.session.combat_target().is_some() {
            return true;
        }
        let Some(player) = self.session.entities().find_character_by_name("P") else {
            return false;
        };
        if self
            .session
            .combat()
            .attack_snapshot(player.id.0)
            .is_some_and(|slot| slot.busy)
        {
            return true;
        }
        let point =
            crate::ai::WorldPoint::new(f32::from(player.position.x), f32::from(player.position.y));
        self.session
            .character_at_world_point(point, TARGET_CONTEXT_RANGE)
            .is_some()
    }

    fn perform_save_action(&mut self) {
        let slot = self
            .session
            .game_snapshot()
            .save
            .loaded_slot
            .filter(|slot| (0..=4).contains(slot))
            .unwrap_or(-1);
        match self.ctx.save_session_slot(&mut self.session, slot, None) {
            Ok(dir) => {
                self.set_feedback(format!("Saved slot {slot} to {}", dir.display()));
            }
            Err(error) => {
                self.set_feedback(format!("Save failed: {error}"));
            }
        }
    }

    fn perform_quicksave(&mut self) {
        if !self.quicksave_enabled {
            self.set_feedback("Quicksave is disabled ([save] quicksave = false)".to_owned());
            return;
        }
        match self.ctx.save_quick_session(&mut self.session) {
            Ok(dir) => {
                self.set_feedback(format!("Quicksave saved to {}", dir.display()));
            }
            Err(error) => {
                self.set_feedback(format!("Quicksave failed: {error}"));
            }
        }
    }

    fn perform_quickload(&mut self) {
        if !self.quicksave_enabled {
            self.set_feedback("Quickload is disabled ([save] quicksave = false)".to_owned());
            return;
        }
        self.begin_transition(PendingSceneAction::Quickload);
    }

    fn apply_quickload(&mut self) -> bool {
        match self.ctx.load_quick_session(&mut self.session) {
            Ok(description) => {
                self.audio.sync_session_events(&self.session);
                self.refresh_world_resources();
                self.screens.clear();
                self.dialogue_log_open = false;
                self.console.close();
                self.camera_pan = (0.0, 0.0);
                self.hovered_dialogue_row = None;
                self.set_feedback(format!("Quickload loaded {description}"));
                self.session.refresh_world_target();
                self.map_model.sync(&self.session);
                self.snap_presentation_timeline();
                self.refresh_pointer_capture();
                true
            }
            Err(error) => {
                self.set_feedback(format!("Quickload failed: {error}"));
                false
            }
        }
    }

    fn action_slot_should_take_priority(&self, slot: usize) -> bool {
        action_slot_takes_priority(
            slot,
            self.session.sidebar_slot_ready(slot),
            self.session.combat_target().is_some(),
            self.session.world_target().is_some(),
        )
    }

    fn perform_action_slot(&mut self, slot: usize) {
        let outcome = self.session.activate_sidebar_slot(slot);
        self.session.refresh_action_sidebar();
        self.set_feedback(outcome.message());
    }

    fn perform_combo_button(&mut self, button: usize) {
        let outcome = self.session.activate_combo_button(button);
        self.set_feedback(outcome.message());
    }

    fn persist_combo_editor(&mut self) {
        self.session.persist_combo_editor();
        self.session.refresh_action_sidebar();
    }

    fn combo_editor_select_relative(&mut self, delta: isize) {
        let len = self.session.combo_editor().actions().len();
        if len == 0 {
            return;
        }
        let current = self.session.combo_editor().selected_action_index();
        let next = match current {
            Some(index) => (index as isize + delta).rem_euclid(len as isize) as usize,
            None if delta >= 0 => 0,
            None => len - 1,
        };
        self.session.combo_editor_mut().select_action(Some(next));
    }

    fn combo_editor_add_current_action(&mut self) {
        let Some(action) = self.session.action_sidebar().current_action().cloned() else {
            self.set_feedback("No sidebar action selected".to_owned());
            return;
        };
        if !action.enabled {
            self.set_feedback(format!("{} is not available", action.name));
            return;
        }
        let combo_action: ComboAction = action.to_combo_action();
        match self.session.combo_editor_mut().add_action(combo_action) {
            Ok(index) => {
                self.session.combo_editor_mut().select_action(Some(index));
                self.persist_combo_editor();
            }
            Err(error) => self.set_feedback(format!("Cannot add action: {error}")),
        }
    }

    fn combo_editor_toggle_loop(&mut self) {
        let action_count = self.session.combo_editor().actions().len();
        if action_count == 0 {
            self.set_feedback("Combo has no actions".to_owned());
            return;
        }
        let index = self
            .session
            .combo_editor()
            .selected_action_index()
            .unwrap_or(0);
        match self.session.combo_editor_mut().toggle_loop_at(index) {
            Ok(true) => {
                self.persist_combo_editor();
                self.set_feedback(format!("Loop start: action {}", index + 1));
            }
            Ok(false) => {
                self.persist_combo_editor();
                self.set_feedback("Loop start cleared".to_owned());
            }
            Err(error) => self.set_feedback(format!("Loop failed: {error}")),
        }
    }

    fn combo_editor_remove_selected(&mut self) {
        let Some(index) = self.session.combo_editor().selected_action_index() else {
            self.set_feedback("Select a combo action to remove".to_owned());
            return;
        };
        match self.session.combo_editor_mut().remove_action(index) {
            Ok(_) => {
                let len = self.session.combo_editor().actions().len();
                if len > 0 {
                    self.session
                        .combo_editor_mut()
                        .select_action(Some(index.min(len - 1)));
                } else {
                    self.session.combo_editor_mut().select_action(None);
                }
                self.persist_combo_editor();
            }
            Err(error) => self.set_feedback(format!("Remove failed: {error}")),
        }
    }

    fn combo_editor_new_combo(&mut self) {
        let count = self.session.combo_editor().combo_count();
        if count >= 10 {
            self.set_feedback("All ten combo buttons are in use".to_owned());
            return;
        }
        let index = self
            .session
            .combo_editor_mut()
            .add_combo(ComboDefinition::new(format!("Combo{}", count + 1)));
        self.session.combo_editor_mut().select_combo(index);
        self.session.action_sidebar_mut().select_combo(index);
        self.persist_combo_editor();
    }

    fn combo_editor_confirm_rename(&mut self) {
        match self.session.combo_editor_mut().confirm_rename() {
            Ok(()) => self.persist_combo_editor(),
            Err(error) => self.set_feedback(format!("Rename failed: {error}")),
        }
    }

    /// Route one key event while the combo editor panel is open. Returns true
    /// when consumed (always true while the panel is open).
    fn handle_combo_editor_key(
        &mut self,
        event: &KeyEvent,
        code: KeyCode,
        actions: &[InputAction],
    ) {
        if self.session.combo_editor().is_renaming() {
            if !event.repeat {
                match code {
                    KeyCode::Escape => {
                        self.session.combo_editor_mut().cancel_rename();
                        return;
                    }
                    KeyCode::Backspace => {
                        self.session.combo_editor_mut().rename_backspace();
                        return;
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter => {
                        self.combo_editor_confirm_rename();
                        return;
                    }
                    _ => {}
                }
            }
            if let Some(text) = event.text.as_deref() {
                let printable: String = text.chars().filter(|ch| !ch.is_control()).collect();
                if !printable.is_empty() {
                    self.session.combo_editor_mut().rename_text(&printable);
                }
            }
            return;
        }
        if code == KeyCode::Escape
            || code == KeyCode::Space
            || actions.contains(&InputAction::ToggleCombo)
        {
            self.session.set_combo_editor_open(false);
            self.reset_input_state_after_screen_open();
            return;
        }
        for action in actions {
            if matches!(
                action,
                InputAction::SelectPotionsScrolls
                    | InputAction::SelectMagicBooks
                    | InputAction::SelectRangedWeapons
                    | InputAction::SelectMeleeWeapons
                    | InputAction::SelectFood
                    | InputAction::SelectMiscellaneous
            ) {
                self.session.select_sidebar_category(*action);
                return;
            }
        }
        if actions.contains(&InputAction::CycleActionForward) {
            self.session.cycle_sidebar_object(1);
            return;
        }
        if actions.contains(&InputAction::CycleActionBackward) {
            self.session.cycle_sidebar_object(-1);
            return;
        }
        if let Some(InputAction::ActivateCombo(button)) = actions
            .iter()
            .find(|action| matches!(action, InputAction::ActivateCombo(_)))
        {
            let button = usize::from(*button);
            if self.session.combo_editor_mut().select_combo(button) {
                self.session.action_sidebar_mut().select_combo(button);
            }
            return;
        }
        if !event.repeat {
            match code {
                KeyCode::ArrowUp | KeyCode::KeyW => {
                    self.combo_editor_select_relative(-1);
                    return;
                }
                KeyCode::ArrowDown | KeyCode::KeyS => {
                    self.combo_editor_select_relative(1);
                    return;
                }
                KeyCode::ArrowLeft => {
                    if self.session.combo_editor_mut().cycle_combo(-1) {
                        let index = self.session.combo_editor().current_combo_index();
                        self.session.action_sidebar_mut().select_combo(index);
                    }
                    return;
                }
                KeyCode::ArrowRight => {
                    if self.session.combo_editor_mut().cycle_combo(1) {
                        let index = self.session.combo_editor().current_combo_index();
                        self.session.action_sidebar_mut().select_combo(index);
                    }
                    return;
                }
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    self.session.combo_editor_mut().begin_rename();
                    return;
                }
                KeyCode::KeyA => {
                    self.combo_editor_add_current_action();
                    return;
                }
                KeyCode::KeyL => {
                    self.combo_editor_toggle_loop();
                    return;
                }
                KeyCode::KeyU => {
                    self.combo_editor_remove_selected();
                    return;
                }
                KeyCode::KeyN => {
                    self.combo_editor_new_combo();
                    return;
                }
                _ => {}
            }
        }
    }

    fn handle_key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) {
        if self.intro_active {
            if event.state == ElementState::Pressed && !event.repeat {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.suppressed_skip_keys.insert(code);
                }
                self.skip_intro(event_loop);
            }
            return;
        }
        if self.transition.is_some() {
            return;
        }
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if event.state == ElementState::Released {
            self.held_keys.remove(&code);
            self.suppressed_skip_keys.remove(&code);
            if self
                .bindings
                .actions_for_key(code)
                .contains(&InputAction::ZoomCamera)
            {
                let still_held = self.held_keys.iter().any(|&held| {
                    self.bindings
                        .actions_for_key(held)
                        .contains(&InputAction::ZoomCamera)
                });
                if !still_held {
                    if let Some(arbiter) = self.camera_arbiter.as_mut() {
                        arbiter.clear_zoom();
                    }
                    self.refresh_camera_control_decision();
                }
            }
            return;
        }
        let console_was_open = self.console.is_open();
        let console_consumed = if console_dispatch_allowed(self.in_game, console_was_open) {
            if self.in_game {
                self.console.handle_key(
                    code,
                    event.text.as_deref(),
                    event.repeat,
                    &mut self.session,
                )
            } else {
                self.console.close();
                true
            }
        } else {
            false
        };
        match press_key_route(
            console_consumed,
            self.suppressed_skip_keys.contains(&code),
            Instant::now() < self.input_grace_until,
        ) {
            PressKeyRoute::Console => {
                self.after_console_key(console_was_open, code);
                self.refresh_after_console_command();
                self.run_console_step_request();
                return;
            }
            PressKeyRoute::GraceBlocked => return,
            PressKeyRoute::Gameplay => {}
        }
        if self.in_game && self.screens.is_empty() && self.session.combo_editor().open() {
            let actions = self.bindings.actions_for_key(code);
            self.handle_combo_editor_key(event, code, &actions);
            return;
        }
        if self.screens.name_entry_active() {
            match code {
                KeyCode::Escape => {
                    self.screens.cancel_name_entry();
                    return;
                }
                KeyCode::Backspace => {
                    self.screens.backspace_name();
                    return;
                }
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    self.dispatch_screen_input(ScreenInput::Confirm, event_loop);
                    return;
                }
                _ => {}
            }
            if let Some(text) = event.text.as_deref() {
                let printable: String = text.chars().filter(|ch| !ch.is_control()).collect();
                if !printable.is_empty() {
                    self.screens.type_name_text(&printable);
                }
            }
            return;
        }
        let actions = self.bindings.actions_for_key(code);
        let slot_override =
            if self.in_game && self.screens.is_empty() && !self.player_input_locked() {
                actions.iter().find_map(|action| match action {
                    InputAction::ActivateActionSlot(slot) => {
                        let slot = usize::from(*slot);
                        self.action_slot_should_take_priority(slot).then_some(slot)
                    }
                    _ => None,
                })
            } else {
                None
            };
        let target_action = actions.iter().copied().find(|action| {
            matches!(
                action,
                InputAction::TargetCancel
                    | InputAction::TargetNearest
                    | InputAction::TargetLeft
                    | InputAction::TargetRight
            )
        });
        let route_target_action =
            if self.in_game && self.screens.is_empty() && !self.player_input_locked() {
                target_action.filter(|_| {
                    let conflicts_with_movement = actions.iter().any(|action| {
                        matches!(
                            action,
                            InputAction::MoveLeft
                                | InputAction::MoveRight
                                | InputAction::MoveUp
                                | InputAction::MoveDown
                        )
                    });
                    !conflicts_with_movement || self.target_arrow_context_active()
                })
            } else {
                None
            };
        // Pressed.
        if self.in_game
            && self.screens.is_empty()
            && route_target_action.is_none()
            && slot_override.is_none()
        {
            if actions.iter().any(|action| {
                matches!(
                    action,
                    InputAction::MoveLeft
                        | InputAction::MoveRight
                        | InputAction::MoveUp
                        | InputAction::MoveDown
                        | InputAction::Run
                        | InputAction::ZoomCamera
                )
            }) {
                self.held_keys.insert(code);
                if actions.iter().any(|action| {
                    matches!(
                        action,
                        InputAction::MoveLeft
                            | InputAction::MoveRight
                            | InputAction::MoveUp
                            | InputAction::MoveDown
                    )
                }) {
                    // Keyboard movement takes over from a pending click path.
                    self.click_destination = None;
                    self.click_run = false;
                }
                if actions.contains(&InputAction::ZoomCamera) {
                    if let Some(arbiter) = self.camera_arbiter.as_mut() {
                        arbiter.set_zoom_held(true);
                    }
                    self.refresh_camera_control_decision();
                }
            }
        }
        if event.repeat {
            return;
        }
        if !self.in_game {
            if !self.screens.is_empty() {
                if let Some(input) = screen_input_for_actions(&actions) {
                    self.dispatch_screen_input(input, event_loop);
                }
                return;
            }
            for action in actions {
                match action {
                    InputAction::MenuUp => {
                        self.menu.key_up();
                    }
                    InputAction::MenuDown => {
                        self.menu.key_down();
                    }
                    InputAction::MenuLeft | InputAction::MenuRight => {
                        self.menu.key_left_right();
                    }
                    InputAction::Confirm => {
                        let action = self.menu.key_enter();
                        self.handle_menu_action(action, event_loop);
                    }
                    InputAction::Back => {
                        self.menu.cancel_quit();
                        self.status = None;
                    }
                    _ => {}
                }
            }
            return;
        }
        if !self.screens.is_empty() {
            for action in &actions {
                match action {
                    InputAction::ToggleInventory => {
                        if matches!(self.screens.top(), Some(Screen::Inventory(_))) {
                            self.screens.pop();
                            self.reset_click_move();
                            self.refresh_pointer_capture();
                            return;
                        }
                    }
                    InputAction::ToggleJournal => {
                        if matches!(self.screens.top(), Some(Screen::Journal(_))) {
                            self.screens.pop();
                            self.reset_click_move();
                            self.refresh_pointer_capture();
                            return;
                        }
                    }
                    InputAction::InventoryFilterCycle => {
                        if matches!(self.screens.top(), Some(Screen::Inventory(_))) {
                            self.cycle_inventory_filter();
                            return;
                        }
                    }
                    InputAction::ToggleCharacter => {
                        if matches!(self.screens.top(), Some(Screen::Character(_))) {
                            let outcome = self.screens.handle_input(ScreenInput::Back);
                            self.handle_screen_outcome(outcome, event_loop);
                            return;
                        }
                    }
                    InputAction::CycleActionBackward
                        if matches!(self.screens.top(), Some(Screen::Character(_))) =>
                    {
                        self.dispatch_screen_input(ScreenInput::Left, event_loop);
                        return;
                    }
                    InputAction::CycleActionForward
                        if matches!(self.screens.top(), Some(Screen::Character(_))) =>
                    {
                        self.dispatch_screen_input(ScreenInput::Right, event_loop);
                        return;
                    }
                    _ => {}
                }
            }
            if screen_shortcut_for_actions(&actions, true, false)
                == Some(ScreenShortcut::BackToGame)
            {
                let outcome = self.screens.handle_input(ScreenInput::Back);
                self.handle_screen_outcome(outcome, event_loop);
                return;
            }
            if let Some(input) = screen_input_for_actions(&actions) {
                if let Some(action) = self.screens.inventory_action(input) {
                    self.perform_inventory_action(action);
                    return;
                }
                self.dispatch_screen_input(input, event_loop);
            }
            return;
        }
        let cutscene = self.session.cutscene_active();
        if let Some(shortcut) = screen_shortcut_for_actions(&actions, false, cutscene) {
            match shortcut {
                ScreenShortcut::OpenPanel(panel) => {
                    self.open_manual_panel(panel);
                }
                ScreenShortcut::BackToGame => {}
                ScreenShortcut::SkipSpeech => {
                    if !self.session.skip_speech() {
                        self.set_feedback("Nothing to skip".to_owned());
                    }
                }
                ScreenShortcut::SkipCutscene => self.perform_skip_cutscene(),
            }
            return;
        }
        if let Some(action) = route_target_action {
            self.perform_target_action(action);
            return;
        }
        if let Some(slot) = slot_override {
            self.perform_action_slot(slot);
            return;
        }
        for action in actions {
            if self.handle_gameplay_action(action, code) {
                return;
            }
        }
    }

    /// Reset gameplay input state after a debug console key event. On an
    /// open/close transition, mirror normal modal screen cleanup so held keys,
    /// click-move, hover, and pointer capture cannot leak into gameplay.
    /// Suppress the opening/closing key until release so repeats cannot
    /// retoggle the console or reach combo-editor/name-entry/skip handling.
    /// Request a redraw so the console state change is presented immediately.
    fn after_console_key(&mut self, was_open: bool, code: KeyCode) {
        let is_open = self.console.is_open();
        if !console_state_changed(was_open, is_open) {
            if is_open {
                self.held_keys.clear();
                self.hovered_target = None;
                self.hovered_dialogue_row = None;
            }
            return;
        }
        let suppress_key = console_toggle_suppresses_key(was_open, is_open, code);
        self.held_keys.clear();
        self.right_button_down = false;
        self.left_button_down = false;
        self.reset_click_move();
        self.click_sparkle = None;
        if let Some(arbiter) = self.camera_arbiter.as_mut() {
            arbiter.clear_zoom();
        }
        if suppress_key {
            self.suppressed_skip_keys.insert(code);
        }
        self.hovered_target = None;
        self.hovered_dialogue_row = None;
        self.status = None;
        self.refresh_camera_control_decision();
        self.refresh_pointer_capture();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// Sync world/camera state after a submitted non-empty console command
    /// while simulation stays paused (for example map travel, load, or
    /// teleport). This runs the same map-model observation and world/camera
    /// refresh used by a regular tick, without advancing simulation or audio.
    fn refresh_after_console_command(&mut self) {
        let submitted = self.console.take_command_submitted();
        if !console_submit_refresh_required(self.in_game, submitted) {
            return;
        }
        let was_paused = self.console.is_paused();
        let before_sample = self.presentation_timeline.current().cloned();
        let observation = self.map_model.observe(&self.session);
        let world_refreshed = observation.needs_world_refresh();
        if world_refreshed {
            self.refresh_world_resources();
        }
        self.sync_camera_pose();
        if let Some(status) = observation.status {
            self.status = Some(status);
        }
        self.session.refresh_action_sidebar();
        self.session.refresh_world_target();
        let after_sample = self.capture_presentation_snapshot();
        let sample_changed = before_sample.is_none() || after_sample != before_sample;
        // Read-only console commands while unpaused leave the interpolated
        // timeline untouched; paused console submits and world/teleport
        // changes refresh/snap.
        if console_submit_should_snap(was_paused, world_refreshed, sample_changed) {
            self.snap_presentation_timeline();
        }
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// Drain any tick count requested by a console `step [N]` command and run
    /// the normal game tick path that many times. The window drains the request
    /// even outside gameplay so a stale count cannot survive. Manual steps run
    /// while the console holds simulation paused, stop if a modal screen opens
    /// (for example the game-over screen), reset accumulated timing, and
    /// request a redraw of the advanced state.
    fn run_console_step_request(&mut self) {
        let Some(steps) = self.console.take_step_request() else {
            return;
        };
        if !self.in_game || steps == 0 {
            return;
        }
        for _ in 0..steps {
            if !console_step_can_tick(
                self.in_game,
                self.screens.is_empty(),
                self.session.combo_editor().open(),
            ) {
                break;
            }
            self.advance_game_tick();
        }
        self.accumulated = Duration::ZERO;
        self.last_update = Instant::now();
        self.snap_presentation_timeline();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// Open a manual panel shortcut, or report explicitly when its backing
    /// screen/system is not implemented in this branch.
    fn open_manual_panel(&mut self, panel: PanelScreen) {
        match panel {
            PanelScreen::Inventory => {
                self.open_inventory_screen();
                self.reset_input_state_after_screen_open();
            }
            PanelScreen::Journal => {
                self.open_journal_screen();
                self.reset_input_state_after_screen_open();
            }
            PanelScreen::Save => {
                self.open_save_game_screen();
                self.reset_input_state_after_screen_open();
            }
            PanelScreen::Load => {
                self.open_load_game_screen();
                self.reset_input_state_after_screen_open();
            }
            PanelScreen::Options => {
                self.open_options_screen();
                self.reset_input_state_after_screen_open();
            }
            PanelScreen::Character => {
                self.open_character_screen();
                self.reset_input_state_after_screen_open();
            }
            PanelScreen::Combo => {
                self.session.set_combo_editor_open(true);
                self.session.refresh_action_sidebar();
                self.reset_input_state_after_screen_open();
            }
        }
    }

    fn reset_click_move(&mut self) {
        self.left_button_down = false;
        self.click_destination = None;
        self.click_run = false;
        self.last_ground_click = None;
    }

    fn reset_input_state_after_screen_open(&mut self) {
        self.held_keys.clear();
        self.right_button_down = false;
        self.reset_click_move();
        self.refresh_pointer_capture();
        self.status = None;
    }

    fn perform_skip_cutscene(&mut self) {
        let skipped = self.session.skip_cutscene();
        self.reset_click_move();
        if skipped {
            self.held_keys.clear();
            self.refresh_pointer_capture();
            if self.session.last_skip_cutscene_incomplete() {
                self.set_feedback("Cutscene skipped (incomplete)".to_owned());
            } else {
                self.set_feedback("Cutscene skipped".to_owned());
            }
        } else {
            self.set_feedback("No active cutscene".to_owned());
        }
    }

    /// Exhaustive in-game action handler. Returns `true` when the action was
    /// consumed so a key with several bindings resolves to one deterministic
    /// consumer.
    fn handle_gameplay_action(&mut self, action: InputAction, code: KeyCode) -> bool {
        match action {
            InputAction::MenuUp
            | InputAction::MenuDown
            | InputAction::MenuLeft
            | InputAction::MenuRight
            | InputAction::PauseYes
            | InputAction::PauseNo
            | InputAction::PauseToggle => false,
            InputAction::Confirm => {
                self.set_feedback("Nothing to confirm".to_owned());
                true
            }
            InputAction::Back => {
                self.set_feedback("No screen to go back from".to_owned());
                true
            }
            InputAction::Pause => {
                if self.dialogue_log_open {
                    self.dialogue_log_open = false;
                    self.status = None;
                } else {
                    self.open_pause_screen();
                    self.held_keys.clear();
                    self.right_button_down = false;
                    self.reset_click_move();
                    self.refresh_pointer_capture();
                }
                true
            }
            InputAction::SkipSpeech => {
                if !self.session.skip_speech() {
                    self.set_feedback("Nothing to skip".to_owned());
                }
                true
            }
            InputAction::MoveLeft
            | InputAction::MoveRight
            | InputAction::MoveUp
            | InputAction::MoveDown => true,
            InputAction::Run => true,
            InputAction::ToggleAlwaysRun => {
                let active = self.run_state.toggle_caps_lock();
                self.set_feedback(if active {
                    "Always Run: On".to_owned()
                } else {
                    "Always Run: Off".to_owned()
                });
                true
            }
            InputAction::Attack => {
                self.perform_player_attack();
                true
            }
            InputAction::Interact => {
                self.perform_player_interact();
                true
            }
            InputAction::Examine => {
                self.perform_player_examine();
                true
            }
            InputAction::TakeAll => {
                self.perform_player_take_all();
                true
            }
            InputAction::UseKey => {
                self.perform_player_use_key();
                true
            }
            InputAction::Drop => {
                self.perform_player_drop();
                true
            }
            InputAction::ToggleInventory => {
                self.open_manual_panel(PanelScreen::Inventory);
                true
            }
            InputAction::ToggleJournal => {
                self.open_manual_panel(PanelScreen::Journal);
                true
            }
            InputAction::ToggleCharacter => {
                self.open_manual_panel(PanelScreen::Character);
                true
            }
            InputAction::InventoryFilterCycle => {
                self.set_feedback("Open the inventory screen to cycle the filter".to_owned());
                true
            }
            InputAction::InventoryEquip
            | InputAction::InventoryUnequip
            | InputAction::InventoryDrop
            | InputAction::InventoryExamine => {
                self.set_feedback("Open the inventory screen to use that action".to_owned());
                true
            }
            InputAction::ToggleDialogueLog => {
                if self.dialogue_log_enabled {
                    self.dialogue_log_open = !self.dialogue_log_open;
                    self.status = None;
                } else {
                    self.set_feedback("Dialogue log is disabled".to_owned());
                }
                true
            }
            InputAction::Save => {
                self.perform_save_action();
                true
            }
            InputAction::Quicksave => {
                self.perform_quicksave();
                true
            }
            InputAction::Quickload => {
                self.perform_quickload();
                true
            }
            InputAction::ChoiceRow(row) => {
                if self.number_choices && self.session.dialogue().menu_active() {
                    let row = usize::from(row);
                    if let Err(error) = self.session.choose_row(row) {
                        self.set_feedback(format!("choice row {} failed: {error}", row + 1));
                    } else {
                        self.hovered_dialogue_row = None;
                    }
                    true
                } else {
                    false
                }
            }
            InputAction::SkipCutscene => {
                self.perform_skip_cutscene();
                true
            }
            InputAction::SelectPotionsScrolls
            | InputAction::SelectMagicBooks
            | InputAction::SelectRangedWeapons
            | InputAction::SelectMeleeWeapons
            | InputAction::SelectFood
            | InputAction::SelectMiscellaneous => {
                self.session.select_sidebar_category(action);
                true
            }
            InputAction::CycleActionForward => {
                self.session.cycle_sidebar_object(1);
                true
            }
            InputAction::CycleActionBackward => {
                self.session.cycle_sidebar_object(-1);
                true
            }
            InputAction::ActivateActionSlot(slot) => {
                self.perform_action_slot(usize::from(slot));
                true
            }
            InputAction::ActivateCombo(button) => {
                self.perform_combo_button(usize::from(button));
                true
            }
            InputAction::ToggleCombo => {
                self.open_manual_panel(PanelScreen::Combo);
                true
            }
            InputAction::CameraSpinLeft => {
                if let Some(arbiter) = self.camera_arbiter.as_mut() {
                    arbiter.add_yaw(super::camera::PLAYER_YAW_STEP);
                }
                self.refresh_camera_control_decision();
                true
            }
            InputAction::CameraSpinRight => {
                if let Some(arbiter) = self.camera_arbiter.as_mut() {
                    arbiter.add_yaw(-super::camera::PLAYER_YAW_STEP);
                }
                self.refresh_camera_control_decision();
                true
            }
            InputAction::CameraFront => {
                if let Some(facing) = self.player_facing() {
                    if let Some(arbiter) = self.camera_arbiter.as_mut() {
                        arbiter.set_camera_front(facing);
                    }
                    self.refresh_camera_control_decision();
                }
                true
            }
            InputAction::CameraBehind => {
                if let Some(facing) = self.player_facing() {
                    if let Some(arbiter) = self.camera_arbiter.as_mut() {
                        arbiter.set_camera_behind(facing);
                    }
                    self.refresh_camera_control_decision();
                }
                true
            }
            InputAction::ZoomCamera => {
                if let Some(arbiter) = self.camera_arbiter.as_mut() {
                    arbiter.set_zoom_held(true);
                }
                self.refresh_camera_control_decision();
                true
            }
            InputAction::AdjustGamma => {
                let delta = match code {
                    KeyCode::F2 => -1,
                    KeyCode::F3 => 1,
                    _ => 0,
                };
                if delta != 0 {
                    self.adjust_gamma(delta);
                    true
                } else {
                    false
                }
            }
            InputAction::TargetCancel => {
                self.perform_target_action(InputAction::TargetCancel);
                true
            }
            InputAction::TargetNearest => {
                self.perform_target_action(InputAction::TargetNearest);
                true
            }
            InputAction::TargetLeft => {
                self.perform_target_action(InputAction::TargetLeft);
                true
            }
            InputAction::TargetRight => {
                self.perform_target_action(InputAction::TargetRight);
                true
            }
            InputAction::OpenSaveScreen => {
                self.open_manual_panel(PanelScreen::Save);
                true
            }
            InputAction::OpenLoadScreen => {
                self.open_manual_panel(PanelScreen::Load);
                true
            }
            InputAction::OpenOptions => {
                self.open_manual_panel(PanelScreen::Options);
                true
            }
            InputAction::PanelBack => {
                self.set_feedback("No panel is open".to_owned());
                true
            }
        }
    }

    fn shift_held(&self) -> bool {
        self.held_keys.iter().any(|held| {
            self.bindings
                .actions_for_key(*held)
                .contains(&InputAction::Run)
        })
    }

    fn projection_camera(&self) -> Option<Camera> {
        self.active_visual_sample()
            .map(|sample| sample.camera)
            .or_else(|| self.terrain.as_ref().map(TerrainView::camera))
            .or_else(|| {
                self.camera_arbiter
                    .as_ref()
                    .map(|arbiter| arbiter.decision().camera)
            })
    }

    fn render_output_size(&self) -> (u32, u32) {
        self.renderer
            .as_ref()
            .map(Renderer::output_size)
            .unwrap_or((UI_CANVAS_WIDTH, UI_CANVAS_HEIGHT))
    }

    fn player_ground_point(&self) -> Option<[f32; 2]> {
        let player = self.session.entities().find_character_by_name("P")?;
        Some([f32::from(player.position.x), f32::from(player.position.y)])
    }

    fn player_world_z(&self) -> Option<f32> {
        let player = self.session.entities().find_character_by_name("P")?;
        let world = self.session.map()?;
        Some(
            world
                .height_at(i32::from(player.position.x), i32::from(player.position.y))
                .map(|height| height as f32)
                .unwrap_or(player.position.z as f32),
        )
    }

    fn ground_point_at_cursor(&self) -> Option<[f32; 2]> {
        let camera = self.projection_camera()?;
        let world = self.session.map()?;
        let z = self.player_world_z().unwrap_or(0.0);
        screen_to_ground_point(
            camera,
            self.render_output_size(),
            self.cursor_canvas,
            world,
            z,
        )
    }

    fn hover_at_cursor(&self) -> Option<LmbWorldHover> {
        let camera = self.projection_camera()?;
        let visuals = self.active_visual_sample();
        world_hover_at_cursor_with_visuals(
            &self.session,
            camera,
            self.render_output_size(),
            self.cursor_canvas,
            WORLD_TARGET_SCREEN_RADIUS,
            visuals.as_ref(),
        )
    }

    fn perform_hud_click(&mut self, hit: HudHit) {
        let response = dispatch_hud_click(&mut self.session, hit);
        if let Some(panel) = response.panel {
            self.open_manual_panel(panel);
        }
        if let Some(message) = response.feedback {
            self.set_feedback(message);
        }
    }

    fn handle_mouse_click(&mut self, event_loop: &ActiveEventLoop) {
        if Instant::now() < self.input_grace_until || self.transition.is_some() {
            return;
        }
        if console_blocks_pointer(self.console.is_open()) {
            self.reset_click_move();
            return;
        }
        let (cx, cy) = self.cursor_canvas;
        if !self.screens.is_empty() {
            if let Some(action) = self.screens.inventory_pointer_action(cx, cy) {
                self.perform_inventory_action(action);
                return;
            }
            self.dispatch_screen_click(cx, cy, event_loop);
            return;
        }
        if !self.in_game {
            let action = self.menu.pointer_click(cx, cy);
            self.handle_menu_action(action, event_loop);
            return;
        }
        if self.session.dialogue().menu_active() {
            let count = self.session.dialogue().choice_count();
            let choice_rects = dialogue_choice_rects_from_session(
                &self.session,
                self.ui.as_ref(),
                self.number_choices,
            );
            let hit = (0..count)
                .zip(choice_rects.iter())
                .find_map(|(index, rect)| rect.contains(cx, cy).then_some(index));
            if let Some(row) = hit {
                if let Err(error) = self.session.choose_row(row) {
                    self.set_feedback(format!("choice row {} failed: {error}", row + 1));
                } else {
                    self.hovered_dialogue_row = None;
                }
            }
            self.left_button_down = false;
            return;
        }
        if self.session.dialogue().is_speaking() {
            let _ = self.session.skip_speech();
            self.hovered_dialogue_row = None;
            self.left_button_down = false;
            return;
        }
        // HUD clicks (including the modal combo editor) are consumed before
        // world click routing so they never fall through to click-to-move,
        // interact, or attack handlers.
        let hud_state = hud_state_from_session(&self.session, Some([cx, cy]));
        if let Some(hit) = hud_hit_test((cx, cy), Some(&hud_state)) {
            if self.session.player_input_locked() && !self.session.combo_editor().open() {
                self.reset_click_move();
            } else {
                self.perform_hud_click(hit);
                self.left_button_down = false;
            }
            return;
        }
        if self.player_input_locked() {
            self.reset_click_move();
            return;
        }
        let cutscene = self.session.cutscene_active();
        let hover = self.hover_at_cursor();
        let hover_target = hover
            .as_ref()
            .map(LmbWorldHover::hover_target)
            .unwrap_or(HoverTarget::None);
        let cursor = CursorContext {
            cutscene,
            hover: hover_target,
            target_action_active: false,
            target_valid: false,
        }
        .resolve();
        let PrimaryClickIntent::World(action) = primary_click_intent(false, false, cursor) else {
            return;
        };
        let outcome =
            execute_world_context_click(&mut self.session, hover.as_ref(), action, cutscene);
        match outcome {
            WorldClickOutcome::MoveToLocation => {
                let now = Instant::now();
                let double = is_double_click(self.last_ground_click, now, self.cursor_canvas);
                self.last_ground_click = Some((now, self.cursor_canvas));
                self.click_run = double;
                let ground = self.ground_point_at_cursor();
                self.click_destination = ground;
                if let Some(point) = movement_click_sparkle_point(
                    self.cursor_canvas,
                    &WorldClickOutcome::MoveToLocation,
                    ground,
                ) {
                    self.click_sparkle = Some(MoveClickSparkle::new(
                        point,
                        [self.cursor_canvas.0, self.cursor_canvas.1],
                    ));
                }
            }
            other => {
                self.click_destination = None;
                self.click_run = false;
                self.session.refresh_world_target();
                if let Some(message) = other.message() {
                    self.set_feedback(message);
                }
                self.prune_hovered_target();
            }
        }
    }

    fn update_cursor_hover(&mut self) {
        if console_blocks_pointer(self.console.is_open()) {
            self.hovered_dialogue_row = None;
            self.hovered_target = None;
            return;
        }
        let (cx, cy) = self.cursor_canvas;
        if !self.screens.is_empty() {
            self.screens.pointer_move(cx, cy);
            self.hovered_target = None;
            return;
        }
        if !self.in_game {
            self.menu.pointer_move(cx, cy);
            self.hovered_target = None;
            return;
        }
        if self.session.combo_editor().open() {
            self.hovered_target = None;
            return;
        }
        if self.session.dialogue().menu_active() {
            let count = self.session.dialogue().choice_count();
            let choice_rects = dialogue_choice_rects_from_session(
                &self.session,
                self.ui.as_ref(),
                self.number_choices,
            );
            self.hovered_dialogue_row = (0..count)
                .zip(choice_rects.iter())
                .find_map(|(index, rect)| rect.contains(cx, cy).then_some(index));
            self.hovered_target = None;
        } else {
            self.hovered_dialogue_row = None;
            self.hovered_target = if self.player_input_locked() {
                None
            } else {
                self.hovered_target_at_cursor()
            };
        }
    }

    fn step_game_tick(&mut self) {
        if !debug_gameplay_tick_active(
            self.in_game,
            self.screens.is_empty(),
            self.console.is_open(),
            self.console.is_paused(),
        ) || self.session.combo_editor().open()
        {
            return;
        }
        self.advance_game_tick();
    }

    /// Advance one game tick with all regular side effects: input movement,
    /// audio advance, session tick, game-over and panel polling, world/model
    /// observation, camera pose sync, and HUD/target refresh. Callers gate
    /// modal and console-pause conditions before calling.
    fn advance_game_tick(&mut self) {
        let before_presentation = self.capture_presentation_snapshot();
        let dead_player = !self.session.player_is_alive();
        let movement_locked = self.player_input_locked();
        if dead_player || movement_locked {
            self.reset_click_move();
        }
        let shift_held = self.shift_held();
        let keyboard_run = self.run_state.should_run(shift_held);
        let input = if dead_player || movement_locked {
            (0.0, 0.0)
        } else {
            self.bindings.movement_input(&self.held_keys)
        };
        if !movement_locked && (input.0 != 0.0 || input.1 != 0.0) {
            self.click_destination = None;
            self.click_run = false;
            let camera = self.active_movement_camera();
            let (step_x, step_y) =
                player_keyboard_step(input, camera, keyboard_run, movement_locked, dead_player);
            if (step_x != 0 || step_y != 0) && self.session.move_player(step_x, step_y) {
                if let Some(arbiter) = self.camera_arbiter.as_mut() {
                    arbiter.clear_zoom();
                }
            }
        } else if dead_player || movement_locked {
            self.click_destination = None;
            self.click_run = false;
        } else {
            if self.left_button_down {
                if let Some(point) = self.ground_point_at_cursor() {
                    self.click_destination = Some(point);
                }
            }
            if let Some(destination) = self.click_destination {
                if let Some(player) = self.player_ground_point() {
                    let run = self.run_state.should_run(shift_held) || self.click_run;
                    if let Some((step_x, step_y)) =
                        player_click_step(player, destination, run, movement_locked, dead_player)
                    {
                        let outcome = advance_click_destination(
                            &mut self.session,
                            "P",
                            (step_x, step_y),
                            &mut self.click_destination,
                            &mut self.click_run,
                        );
                        if outcome == ClickMoveStep::Moved {
                            if let Some(arbiter) = self.camera_arbiter.as_mut() {
                                arbiter.clear_zoom();
                            }
                            if let Some(moved) = self.player_ground_point() {
                                let dx = destination[0] - moved[0];
                                let dy = destination[1] - moved[1];
                                if dx * dx + dy * dy <= CLICK_ARRIVAL_RADIUS * CLICK_ARRIVAL_RADIUS
                                {
                                    self.click_destination = None;
                                    self.click_run = false;
                                }
                            }
                        }
                    } else {
                        self.click_destination = None;
                        self.click_run = false;
                    }
                } else {
                    self.click_destination = None;
                }
            }
        }
        self.audio.advance_tick(&mut self.session);
        self.session.tick();
        if let Some(sparkle) = self.click_sparkle.as_mut() {
            if !sparkle.advance_tick() {
                self.click_sparkle = None;
            }
        }
        if let Some(request) = self.session.take_game_over_request() {
            self.open_game_over_screen(request);
        }
        self.poll_shop_panel_request();
        self.poll_spell_panel_request();
        self.sync_journal_screen();
        self.sync_cursor_visibility();
        self.audio.sync_session_events(&self.session);
        let observation = self.map_model.observe(&self.session);
        if observation.needs_world_refresh() {
            self.refresh_world_resources();
        } else {
            self.sync_camera_pose();
        }
        if let Some(status) = observation.status {
            self.status = Some(status);
        }
        self.game_ticks_elapsed = self.game_ticks_elapsed.saturating_add(1);
        if self.session.combo_stop_sequence() != self.last_combo_stop_seen {
            self.last_combo_stop_seen = self.session.combo_stop_sequence();
            if let Some(record) = self.session.last_combo_stop() {
                self.set_feedback(format!(
                    "Combo '{}' stopped: {}",
                    record.combo_name, record.reason
                ));
            }
        }
        self.session.refresh_action_sidebar();
        self.session.refresh_world_target();
        if !self.session.dialogue().menu_active() {
            self.hovered_dialogue_row = None;
        }
        self.prune_hovered_target();
        match (before_presentation, self.capture_presentation_snapshot()) {
            (Some(before), Some(after)) => {
                self.presentation_timeline.commit_tick(before, after);
            }
            _ => self.snap_presentation_timeline(),
        }
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        self.sync_cursor_visibility();
        let presentation_visuals = self.presentation_visuals_for_render();
        let console_open = self.console.is_open();
        let hud_sparkle = if console_open {
            None
        } else {
            self.current_hud_sparkle()
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        if let Err(error) = renderer.begin_frame() {
            self.fail(error, event_loop);
            return;
        }
        let clear = if self.in_game {
            if self.terrain.is_some() {
                Color::BLACK
            } else {
                Color::rgb(12, 14, 20)
            }
        } else {
            Color::rgb(8, 8, 12)
        };
        if let Err(error) = renderer.clear(clear) {
            self.fail(error, event_loop);
            return;
        }
        let draw_result = if self.intro_active {
            draw_intro_frame(
                renderer,
                &self.audio,
                &mut self.intro_texture,
                &mut self.intro_texture_size,
                self.ui.as_ref(),
            )
        } else if !self.in_game {
            draw_menu_frame(
                renderer,
                self.ui.as_ref(),
                &self.menu,
                self.status.as_deref(),
            )
            .and_then(|_| {
                draw_screen_stack(
                    renderer,
                    self.ui.as_ref(),
                    &self.session,
                    &self.screens,
                    &self.inventory_options,
                    self.inventory_tooltips,
                )
            })
        } else {
            let selected_target = self.session.combat_target();
            let dialogue_active =
                self.session.dialogue().menu_active() || self.session.dialogue().is_speaking();
            let hovered_target = console_visible_hover(
                console_open,
                if self.screens.is_empty() && !dialogue_active {
                    self.hovered_target
                        .filter(|id| Some(*id) != selected_target)
                } else {
                    None
                },
            );
            let sparkle = hud_sparkle;
            let options = GameFrameOptions {
                hovered_dialogue_row: console_visible_hover(
                    console_open,
                    self.hovered_dialogue_row,
                ),
                number_choices: self.number_choices,
                status: self.status.as_deref(),
                dialogue: self.dialogue_render_options,
                dialogue_log_enabled: self.dialogue_log_enabled,
                dialogue_log_open: self.dialogue_log_open,
                inventory_options: &self.inventory_options,
                inventory_tooltips: self.inventory_tooltips,
                camera_pan: self.camera_pan,
                cursor: (!console_open).then_some(self.cursor_canvas),
                sparkle,
                screens: &self.screens,
                selected_target,
                hovered_target,
            };
            draw_game_frame(
                renderer,
                self.ui.as_ref(),
                &self.session,
                self.terrain.as_mut(),
                self.world_resources.as_ref(),
                presentation_visuals.as_ref(),
                &options,
            )
        };
        if let Err(message) = draw_result {
            self.fail_message(message, event_loop);
            return;
        }
        if let Err(message) = draw_fade_overlay(renderer, &self.session) {
            self.fail_message(message, event_loop);
            return;
        }
        if console_open {
            let overlay_result = match self.ui.as_ref() {
                Some(assets) => {
                    let view = self.console.view();
                    draw_console_overlay(renderer, assets, &view).map_err(|error| error.to_string())
                }
                None => draw_console_fallback_overlay(renderer),
            };
            if let Err(message) = overlay_result {
                self.fail_message(message, event_loop);
                return;
            }
        }
        if let Err(error) = renderer.end_frame() {
            self.fail(error, event_loop);
            return;
        }
        if let Some(presenter) = self.presenter.as_mut() {
            if let Err(error) = presenter.present(renderer) {
                self.fail(error, event_loop);
            }
        }
    }

    fn fail(&mut self, error: RendererError, event_loop: &ActiveEventLoop) {
        self.fail_message(format!("renderer error: {error}"), event_loop);
    }

    fn fail_message(&mut self, message: String, event_loop: &ActiveEventLoop) {
        eprintln!("error: {message}");
        self.outcome = Some(Err(AppError::runtime(message)));
        self.exit_requested = true;
        event_loop.exit();
    }
}

impl ApplicationHandler for GameWindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.renderer.is_some() || self.outcome.is_some() {
            return;
        }
        if let Err(error) = self.create_windowed_renderer(event_loop) {
            eprintln!("error: {error}");
            self.outcome = Some(Err(error));
            event_loop.exit();
            return;
        }
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        self.begin_intro_or_start(event_loop);
        self.last_update = Instant::now();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if window.id() != window_id {
            return;
        }
        if self.intro_active {
            match &event {
                WindowEvent::KeyboardInput { event, .. } => {
                    self.handle_key(event, event_loop);
                    if let Some(window) = self.window.as_ref() {
                        window.request_redraw();
                    }
                    return;
                }
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                } => {
                    self.skip_intro(event_loop);
                    if let Some(window) = self.window.as_ref() {
                        window.request_redraw();
                    }
                    return;
                }
                _ => {}
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                self.request_quit(event_loop);
            }
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    return;
                }
                let width = size.width.clamp(1, MAX_DIMENSION);
                let height = size.height.clamp(1, MAX_DIMENSION);
                let Some(renderer) = self.renderer.as_ref() else {
                    return;
                };
                // The offscreen frame stays at the configured render size; QoL
                // present options and resizes affect only the surface blit.
                if let Some(presenter) = self.presenter.as_mut() {
                    presenter.resize(renderer, width, height);
                }
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused {
                    self.right_button_down = false;
                    self.left_button_down = false;
                    self.click_destination = None;
                    self.click_run = false;
                    self.held_keys.clear();
                    self.suppressed_skip_keys.clear();
                    if let Some(arbiter) = self.camera_arbiter.as_mut() {
                        arbiter.clear_zoom();
                    }
                    self.refresh_camera_control_decision();
                }
                self.audio.set_window_focus(focused);
                if self.audio.focus_mute_enabled() {
                    let wanted = self.audio.engine.volumes();
                    if self.session.audio().volumes() != wanted {
                        self.session.audio_mut().set_volumes(wanted);
                    }
                }
                self.refresh_pointer_capture();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let window_size = self
                    .window
                    .as_ref()
                    .map(|window| {
                        let size = window.inner_size();
                        (size.width.max(1), size.height.max(1))
                    })
                    .unwrap_or((640, 480));
                let source_size = self
                    .renderer
                    .as_ref()
                    .map(Renderer::output_size)
                    .unwrap_or((640, 480));
                let position: PhysicalPosition<f64> = position;
                let mapped = cursor_to_canvas(
                    (position.x, position.y),
                    source_size,
                    window_size,
                    self.present_options,
                );
                let outcome = self
                    .cursor_drag
                    .on_cursor_moved((position.x, position.y), mapped);
                if let Some((x, y)) = outcome.warp_to {
                    if let Some(window) = self.window.as_ref() {
                        let _ = window.set_cursor_position(PhysicalPosition::new(x, y));
                    }
                }
                if outcome.applied {
                    self.cursor_canvas = mapped;
                    self.update_cursor_hover();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.left_button_down = self.in_game
                        && self.screens.is_empty()
                        && !console_blocks_pointer(self.console.is_open())
                        && !self.player_input_locked();
                    self.handle_mouse_click(event_loop);
                } else {
                    self.left_button_down = false;
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                let pressed = state == ElementState::Pressed;
                self.right_button_down = pressed
                    && self.in_game
                    && self.screens.is_empty()
                    && !console_blocks_pointer(self.console.is_open());
                self.refresh_pointer_capture();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                self.handle_key(&event, event_loop);
                if let Some(window) = self.window.as_ref() {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::MouseMotion { delta } = event {
            if self.right_button_down
                && self.in_game
                && self.screens.is_empty()
                && !console_blocks_pointer(self.console.is_open())
            {
                let (yaw, pitch) =
                    rmb_camera_rotation(&self.mouse, (delta.0 as f32, delta.1 as f32));
                if let Some(arbiter) = self.camera_arbiter.as_mut() {
                    arbiter.add_yaw(yaw);
                    arbiter.add_pitch(pitch);
                }
                self.refresh_camera_control_decision();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_requested || self.renderer.is_none() {
            return;
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_update)
            .min(Duration::from_millis(250));
        self.last_update = now;
        if self.intro_active {
            self.advance_intro(dt, event_loop);
            if self.exit_requested {
                return;
            }
            self.hold_presentation_current();
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
            let frame_limit = self.ctx.resolved.effective.display.frame_limit;
            if let Some(frame_time) = frame_limit_interval(frame_limit) {
                event_loop.set_control_flow(ControlFlow::WaitUntil(now + frame_time));
            } else {
                event_loop.set_control_flow(ControlFlow::Poll);
            }
            return;
        }
        if self.transition.is_some() {
            let tick_dt = Duration::from_millis(TICK_MS);
            if self.transition_ready_to_finish() {
                self.step_transition_tick(event_loop);
                if self.exit_requested {
                    return;
                }
            }
            self.transition_accumulated += dt;
            let mut steps = 0u32;
            while self.transition.is_some() && self.transition_accumulated >= tick_dt && steps < 10
            {
                self.transition_accumulated -= tick_dt;
                self.step_transition_tick(event_loop);
                steps += 1;
                if self.exit_requested {
                    return;
                }
            }
            if steps >= 10 {
                self.transition_accumulated = Duration::ZERO;
            }
            self.hold_presentation_current();
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
            let frame_limit = self.ctx.resolved.effective.display.frame_limit;
            if let Some(frame_time) = frame_limit_interval(frame_limit) {
                event_loop.set_control_flow(ControlFlow::WaitUntil(now + frame_time));
            } else {
                event_loop.set_control_flow(ControlFlow::Poll);
            }
            return;
        }
        if debug_gameplay_tick_active(
            self.in_game,
            self.screens.is_empty(),
            self.console.is_open(),
            self.console.is_paused(),
        ) {
            let presentation_active = !self.session.combo_editor().open();
            self.accumulated += dt;
            let tick_dt = Duration::from_millis(TICK_MS);
            let mut steps = 0u32;
            while self.accumulated >= tick_dt && steps < 10 {
                self.accumulated -= tick_dt;
                self.step_game_tick();
                steps += 1;
            }
            if steps >= 10 {
                self.accumulated = Duration::ZERO;
                self.snap_presentation_timeline();
            }
            if presentation_active {
                self.presentation_timeline.clear_persistent_snap();
                let accumulated_ms =
                    u64::try_from(self.accumulated.as_millis()).unwrap_or(u64::MAX);
                self.presentation_timeline
                    .set_active_alpha(accumulated_ms, TICK_MS);
            } else {
                self.hold_presentation_current();
            }
        } else {
            self.accumulated = Duration::ZERO;
            self.hold_presentation_current();
        }
        if self.in_game
            && self
                .args
                .auto_quit_after_ticks
                .is_some_and(|max| self.game_ticks_elapsed >= max)
        {
            self.request_quit(event_loop);
            return;
        }
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        let frame_limit = self.ctx.resolved.effective.display.frame_limit;
        if let Some(frame_time) = frame_limit_interval(frame_limit) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + frame_time));
        } else {
            event_loop.set_control_flow(ControlFlow::Poll);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.audio.shutdown();
        if self.persist_window {
            if let Some(window) = self.window.as_ref() {
                let size = window.inner_size();
                if let Ok(position) = window.outer_position() {
                    let placement = WindowPlacement {
                        x: position.x,
                        y: position.y,
                        width: size.width.clamp(1, MAX_DIMENSION),
                        height: size.height.clamp(1, MAX_DIMENSION),
                    };
                    if placement.has_valid_size() {
                        if let Err(error) =
                            save_window_placement(&self.window_state_path, placement)
                        {
                            eprintln!(
                                "warning: cannot save window placement {}: {error}",
                                self.window_state_path.display()
                            );
                        }
                    }
                }
            }
        }
        if let Some(renderer) = self.renderer.as_mut() {
            if let Some(assets) = self.ui.take() {
                assets.release(renderer);
            }
            if let Some(mut view) = self.terrain.take() {
                view.release(renderer);
            }
            if let Some(mut resources) = self.world_resources.take() {
                resources.release(renderer);
            }
        }
    }
}

const RMB_CAMERA_RADIANS_PER_DELTA: f32 = 0.002;

/// Map relative mouse motion to RMB camera yaw/pitch deltas. Horizontal
/// motion turns yaw and vertical motion turns pitch; both pass through
/// `MouseSettings` so sensitivity and invert-X/invert-Y apply to the windowed
/// right-drag camera.
fn rmb_camera_rotation(mouse: &MouseSettings, delta: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = mouse.apply_delta(delta);
    (
        -dx * RMB_CAMERA_RADIANS_PER_DELTA,
        -dy * RMB_CAMERA_RADIANS_PER_DELTA,
    )
}

fn draw_intro_frame(
    renderer: &mut Renderer,
    audio: &AudioRuntime,
    texture: &mut Option<TextureId>,
    texture_size: &mut Option<(u32, u32)>,
    ui: Option<&TextUiAssets>,
) -> Result<(), String> {
    if let Some((width, height, rgba)) = audio.cutscene_frame_rgba() {
        present_rgba_frame(renderer, texture, texture_size, width, height, rgba)?;
    }
    if let Some(assets) = ui {
        let rect = Rect::new(150.0, 432.0, 340.0, 32.0);
        draw_box(
            renderer,
            rect,
            Color::rgba(12, 10, 16, 200),
            Color::rgb(168, 138, 72),
        )?;
        let inner = Rect::new(
            rect.x + 8.0,
            rect.y + 4.0,
            rect.width - 16.0,
            rect.height - 8.0,
        );
        let _ = draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            "Press any key or click to skip",
            inner,
            &TextStyle::centered().with_color(Color::WHITE),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn draw_box(renderer: &mut Renderer, rect: Rect, fill: Color, border: Color) -> Result<(), String> {
    if rect.is_empty() {
        return Ok(());
    }
    renderer
        .draw_ui_rect(rect, border)
        .map_err(|e| e.to_string())?;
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
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Minimal visible console panel when UI text assets are unavailable. Uses
/// the shared console panel geometry and palette so it cannot drift from the
/// full text overlay.
fn draw_console_fallback_overlay(renderer: &mut Renderer) -> Result<(), String> {
    draw_box(
        renderer,
        CONSOLE_PANEL_RECT,
        CONSOLE_PANEL_FILL,
        CONSOLE_PANEL_BORDER,
    )
}

fn draw_status_line(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    status: Option<&str>,
) -> Result<(), String> {
    let Some(text) = status else {
        return Ok(());
    };
    let (rect, inner) = match ui {
        Some(assets) => status_line_rects_for(assets, text),
        None => (
            Rect::new(40.0, 430.0, 560.0, 36.0),
            Rect::new(46.0, 434.0, 548.0, 28.0),
        ),
    };
    draw_box(
        renderer,
        rect,
        Color::rgba(16, 14, 20, 230),
        Color::rgb(168, 138, 72),
    )?;
    if let Some(assets) = ui {
        let _ = draw_role_text(
            renderer,
            assets,
            FontRole::Interface,
            640,
            text,
            inner,
            &TextStyle::centered().with_color(Color::WHITE),
        )
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn draw_menu_frame(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    menu: &MainMenuState,
    status: Option<&str>,
) -> Result<(), String> {
    match ui {
        Some(assets) => {
            draw_main_menu_screen(renderer, assets, menu).map_err(|error| error.to_string())?;
        }
        None => {
            renderer
                .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgb(18, 16, 24))
                .map_err(|error| error.to_string())?;
            for (index, item) in UI_LAYOUT.main_menu.items().iter().enumerate() {
                let selected = menu.selected_index() == Some(index);
                let hovered = menu.hovered_index() == Some(index);
                let fill = if selected {
                    Color::rgb(86, 70, 28)
                } else if hovered {
                    Color::rgb(52, 44, 30)
                } else {
                    Color::rgb(32, 28, 40)
                };
                draw_box(renderer, item.rect, fill, Color::rgb(168, 138, 72))?;
            }
            if menu.quit_confirm_open() {
                renderer
                    .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), Color::rgba(0, 0, 0, 140))
                    .map_err(|error| error.to_string())?;
                draw_box(
                    renderer,
                    Rect::new(200.0, 146.0, 240.0, 150.0),
                    Color::rgba(14, 12, 18, 240),
                    Color::rgb(168, 138, 72),
                )?;
                for (rect, selected) in [
                    (
                        UI_LAYOUT.main_menu.quit_yes,
                        menu.quit_confirm_yes_selected(),
                    ),
                    (
                        UI_LAYOUT.main_menu.quit_no,
                        !menu.quit_confirm_yes_selected(),
                    ),
                ] {
                    draw_box(
                        renderer,
                        rect,
                        if selected {
                            Color::rgb(86, 70, 28)
                        } else {
                            Color::rgb(24, 22, 30)
                        },
                        if selected {
                            Color::rgb(255, 238, 176)
                        } else {
                            Color::rgb(168, 138, 72)
                        },
                    )?;
                }
            }
        }
    }
    draw_status_line(renderer, ui, status)
}

fn compute_camera_view(
    snapshot: &WorldSnapshot,
    frame_width: f32,
    frame_height: f32,
    focus: Option<(f32, f32)>,
) -> WorldView {
    let map_w = snapshot.width.max(1) as f32;
    let map_h = snapshot.height.max(1) as f32;
    let fit_scale = (frame_width / map_w).min(frame_height / map_h);
    let scale = fit_scale.max(16.0);
    let total_w = map_w * scale;
    let total_h = map_h * scale;
    let (fx, fy) = focus.unwrap_or((0.0, 0.0));
    let mut origin_x = frame_width * 0.5 - (fx / 256.0) * scale;
    let mut origin_y = frame_height * 0.5 - (fy / 256.0) * scale;
    if total_w <= frame_width {
        origin_x = (frame_width - total_w) * 0.5;
    } else {
        origin_x = origin_x.clamp(frame_width - total_w, 0.0);
    }
    if total_h <= frame_height {
        origin_y = (frame_height - total_h) * 0.5;
    } else {
        origin_y = origin_y.clamp(frame_height - total_h, 0.0);
    }
    WorldView {
        origin_x,
        origin_y,
        scale,
    }
}

fn draw_fallback_dialogue(
    renderer: &mut Renderer,
    session: &GameSession,
    hovered_row: Option<usize>,
    number_choices: bool,
) -> Result<(), String> {
    let Some(dialogue) = dialogue_view_from_session(session, hovered_row, number_choices) else {
        return Ok(());
    };
    for index in 0..dialogue.choices.len() {
        let row = UI_LAYOUT.dialogue.choice_row(index);
        let hovered = hovered_row == Some(index);
        draw_box(
            renderer,
            row,
            if hovered {
                Color::rgba(64, 50, 22, 235)
            } else {
                Color::rgba(0, 0, 0, 235)
            },
            if hovered {
                Color::rgb(255, 238, 176)
            } else {
                Color::rgb(168, 138, 72)
            },
        )?;
    }
    Ok(())
}

struct GameFrameOptions<'a> {
    hovered_dialogue_row: Option<usize>,
    number_choices: bool,
    status: Option<&'a str>,
    dialogue: DialogueRenderOptions,
    dialogue_log_enabled: bool,
    dialogue_log_open: bool,
    inventory_options: &'a InventoryViewOptions,
    inventory_tooltips: bool,
    camera_pan: (f32, f32),
    cursor: Option<(f32, f32)>,
    sparkle: Option<HudClickSparkle>,
    screens: &'a ScreenStack,
    selected_target: Option<CharacterId>,
    hovered_target: Option<CharacterId>,
}

fn draw_screen_stack(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    session: &GameSession,
    screens: &ScreenStack,
    inventory_options: &InventoryViewOptions,
    inventory_tooltips: bool,
) -> Result<(), String> {
    for screen in screens.stack() {
        let Some(assets) = ui else {
            draw_screen_fallback(renderer, screen)?;
            continue;
        };
        match screen {
            Screen::LoadGame(state) => {
                let view = slot_list_screen_view(state, SlotListPurpose::LoadGame);
                draw_slot_list_screen(renderer, assets, &view)
                    .map_err(|error| error.to_string())?;
            }
            Screen::SaveGame(state) => {
                let view = slot_list_screen_view(state, SlotListPurpose::SaveGame);
                draw_slot_list_screen(renderer, assets, &view)
                    .map_err(|error| error.to_string())?;
            }
            Screen::Options(state) => {
                let view = options_screen_view(state);
                draw_options_screen(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
            Screen::Inventory(state) => {
                let view = inventory_view_from_session(
                    session,
                    state,
                    inventory_options,
                    inventory_tooltips,
                );
                draw_inventory_screen(renderer, assets, &view)
                    .map_err(|error| error.to_string())?;
            }
            Screen::Character(state) => {
                let view = character_screen_view_from_state(state);
                draw_character_screen(renderer, assets, &view)
                    .map_err(|error| error.to_string())?;
            }
            Screen::GameOver(state) => {
                let view = game_over_view(state);
                draw_game_over_screen(renderer, assets, &view)
                    .map_err(|error| error.to_string())?;
            }
            Screen::Journal(state) => {
                let view = journal_view_from_session(session, state);
                draw_journal_screen(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
            Screen::Pause(state) => {
                let view = pause_screen_view(state);
                draw_pause_screen(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
            Screen::Credits(state) => {
                let view = credits_screen_view(state);
                draw_credits_screen(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
            Screen::Shop(state) => {
                let view = shop_screen_view_from_session(session, state);
                draw_shop_screen(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
            Screen::Spell(state) => {
                let view = spell_screen_view_from_session(session, state);
                draw_spell_screen(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
            Screen::Message(state) => {
                let view = message_popup_view(state);
                draw_message_popup(renderer, assets, &view).map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

fn draw_screen_fallback(renderer: &mut Renderer, screen: &Screen) -> Result<(), String> {
    let (dim, panel) = match screen {
        Screen::LoadGame(_) | Screen::SaveGame(_) | Screen::Options(_) | Screen::Credits(_) => {
            (false, Rect::new(16.0, 16.0, 608.0, 448.0))
        }
        Screen::Pause(_) => (true, Rect::new(180.0, 96.0, 280.0, 300.0)),
        Screen::Inventory(_) | Screen::Character(_) | Screen::Journal(_) => {
            (true, Rect::new(24.0, 24.0, 592.0, 432.0))
        }
        Screen::GameOver(_) => (true, Rect::new(170.0, 104.0, 300.0, 272.0)),
        Screen::Shop(_) => (false, Rect::new(8.0, 8.0, 624.0, 464.0)),
        Screen::Spell(_) => (false, Rect::new(16.0, 16.0, 608.0, 448.0)),
        Screen::Message(_) => (true, Rect::new(140.0, 140.0, 360.0, 190.0)),
    };
    let clear = if dim {
        Color::rgba(0, 0, 0, 150)
    } else {
        Color::rgb(10, 10, 16)
    };
    renderer
        .draw_ui_rect(Rect::new(0.0, 0.0, 640.0, 480.0), clear)
        .map_err(|error| error.to_string())?;
    draw_box(
        renderer,
        panel,
        Color::rgba(14, 12, 18, 244),
        Color::rgb(168, 138, 72),
    )
}

fn draw_game_frame(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    session: &GameSession,
    terrain: Option<&mut TerrainView>,
    world_resources: Option<&WorldRenderResources>,
    visuals: Option<&PresentationSample>,
    options: &GameFrameOptions<'_>,
) -> Result<(), String> {
    let mut render3d_hud = false;
    if let Some(terrain) = terrain {
        let (cursor, sparkle) = if options.screens.is_empty() {
            (
                options.cursor.map(|cursor| [cursor.0, cursor.1]),
                options.sparkle,
            )
        } else {
            (None, None)
        };
        let used_visuals = match visuals {
            Some(visuals) => {
                terrain.draw_scene_interpolated(renderer, session, cursor, sparkle, visuals)?;
                terrain.last_scene_used_visuals()
            }
            None => {
                terrain.draw_scene_with_sparkle(renderer, session, cursor, sparkle)?;
                false
            }
        };
        terrain.draw_target_indicators_with_visuals(
            renderer,
            session,
            options.hovered_target,
            options.selected_target,
            if used_visuals { visuals } else { None },
        )?;
        render3d_hud = terrain.render3d_hud_enabled();
    } else {
        let snapshot = session
            .map_snapshot()
            .map_err(|error| format!("cannot snapshot active map: {error}"))?;
        let (frame_width, frame_height) = renderer.output_size();
        let player = session.entities().find_character_by_name("P");
        let focus = player.map(|character| {
            (
                f32::from(character.position.x),
                f32::from(character.position.y),
            )
        });
        let mut view =
            compute_camera_view(&snapshot, frame_width as f32, frame_height as f32, focus);
        view.origin_x += options.camera_pan.0;
        view.origin_y += options.camera_pan.1;
        draw_world_snapshot_view(renderer, &snapshot, world_resources, view)
            .map_err(|error| error.to_string())?;
        if world_markers_visible_from_session(session) {
            if let Some((fx, fy)) = focus {
                let (sx, sy) = view.world_to_frame(fx, fy);
                renderer
                    .draw_screen_rect(
                        Rect::new(sx - 4.0, sy - 4.0, 8.0, 8.0),
                        Color::rgba(255, 238, 176, 255),
                    )
                    .map_err(|error| error.to_string())?;
                renderer
                    .draw_screen_rect(
                        Rect::new(sx - 1.5, sy - 1.5, 3.0, 3.0),
                        Color::rgb(30, 60, 200),
                    )
                    .map_err(|error| error.to_string())?;
            }
        }
        if let Some(target) = session
            .world_target()
            .filter(|_| world_markers_visible_from_session(session))
        {
            let position = target.position();
            let (tx, ty) = view.world_to_frame(f32::from(position.x), f32::from(position.y));
            let highlight = match target.kind() {
                crate::session::WorldTargetKind::Door => Color::rgb(255, 170, 64),
                crate::session::WorldTargetKind::Cart => Color::rgb(210, 160, 90),
                crate::session::WorldTargetKind::Container => Color::rgb(120, 230, 160),
                crate::session::WorldTargetKind::Character => Color::rgb(120, 200, 255),
                _ => Color::rgb(255, 238, 176),
            };
            renderer
                .draw_screen_rect(Rect::new(tx - 7.0, ty - 7.0, 14.0, 2.0), highlight)
                .map_err(|error| error.to_string())?;
            renderer
                .draw_screen_rect(Rect::new(tx - 7.0, ty + 5.0, 14.0, 2.0), highlight)
                .map_err(|error| error.to_string())?;
            renderer
                .draw_screen_rect(Rect::new(tx - 7.0, ty - 7.0, 2.0, 14.0), highlight)
                .map_err(|error| error.to_string())?;
            renderer
                .draw_screen_rect(Rect::new(tx + 5.0, ty - 7.0, 2.0, 14.0), highlight)
                .map_err(|error| error.to_string())?;
        }
    }
    if ui.is_some() {
        if render3d_hud {
            draw_session_dialogue_overlay_with_options(
                renderer,
                session,
                ui,
                options.hovered_dialogue_row,
                options.number_choices,
                options.dialogue,
            )?;
            draw_hud_message_overlay(renderer, session, ui)?;
        } else {
            draw_session_overlays_with_options(
                renderer,
                session,
                ui,
                options.hovered_dialogue_row,
                options.number_choices,
                options.dialogue,
            )?;
        }
    } else {
        draw_fallback_dialogue(
            renderer,
            session,
            options.hovered_dialogue_row,
            options.number_choices,
        )?;
    }
    draw_teleport_names_overlay(renderer, session, ui)?;
    if options.dialogue_log_enabled && options.dialogue_log_open {
        if let Some(assets) = ui {
            draw_dialogue_log_screen(renderer, assets, session.dialogue_history())
                .map_err(|error| error.to_string())?;
        }
    }
    if hud_visible_from_session(session) {
        draw_status_line(renderer, ui, options.status)?;
    }
    draw_screen_stack(
        renderer,
        ui,
        session,
        options.screens,
        options.inventory_options,
        options.inventory_tooltips,
    )?;
    Ok(())
}

fn target_info_status(info: &CombatTargetInfo) -> String {
    let detail = if !info.in_range {
        "out of range"
    } else if !info.line_of_sight {
        "blocked"
    } else if !info.in_arc {
        "outside arc"
    } else {
        "in range"
    };
    format!(
        "Target: {} ({}/{} HP, {detail})",
        info.name, info.hp, info.max_hp
    )
}

fn player_attack_status(outcome: &PlayerAttackOutcome) -> String {
    match outcome {
        PlayerAttackOutcome::Hit {
            target_name,
            damage,
            hp_before,
            hp_after,
            died,
            ..
        } => {
            if *died {
                format!("Hit {target_name} for {damage} damage (defeated)")
            } else {
                format!("Hit {target_name} for {damage} damage ({hp_before} -> {hp_after} HP)")
            }
        }
        PlayerAttackOutcome::Started { target_name, .. } => {
            format!("Attack started on {target_name}")
        }
        PlayerAttackOutcome::Skipped { target_name, .. } => {
            format!("Attack on {target_name} had no effect")
        }
        PlayerAttackOutcome::NoTargetInRange { .. } => "No target in range to attack".to_owned(),
        PlayerAttackOutcome::UnknownTarget { name } => format!("Unknown attack target '{name}'"),
        PlayerAttackOutcome::TargetDead { target_name, .. } => {
            format!("{target_name} is already dead")
        }
        PlayerAttackOutcome::TargetOutOfRange { target_name, .. } => {
            format!("{target_name} is out of attack range")
        }
        PlayerAttackOutcome::TargetOutOfLineOfSight { target_name, .. } => {
            format!("{target_name} is blocked from attack")
        }
        PlayerAttackOutcome::TargetOutOfArc { target_name, .. } => {
            format!("{target_name} is outside the attack arc")
        }
        PlayerAttackOutcome::Busy {
            cooldown_remaining_ms,
            ..
        } => {
            if *cooldown_remaining_ms > 0.0 {
                format!(
                    "Attack not ready yet ({:.1}s cooldown remaining)",
                    cooldown_remaining_ms / 1000.0
                )
            } else {
                "Attack already in progress".to_owned()
            }
        }
        PlayerAttackOutcome::NoPlayer => "No player character to attack with".to_owned(),
        PlayerAttackOutcome::PlayerDead => "Cannot attack while the player is dead".to_owned(),
        PlayerAttackOutcome::Failed { message } => format!("Attack failed: {message}"),
    }
}

/// Public helper for tests/manual diagnostics: return the default save target
/// path for a configured save directory and slot.
pub fn default_save_dir_for_tests(ctx: &AppContext, slot: i32) -> PathBuf {
    ctx.slot_paths(slot).slot_dir
}

/// Render one headless replay frame through the same world/overlay/screen path
/// as the windowed loop. When no screen or status is present this delegates to
/// [`render_session_frame`] so existing replay frames stay byte-identical.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_replay_frame(
    renderer: &mut Renderer,
    session: &GameSession,
    terrain: Option<&mut TerrainView>,
    world_resources: Option<&WorldRenderResources>,
    ui: Option<&TextUiAssets>,
    screens: &ScreenStack,
    status: Option<&str>,
    inventory_options: &InventoryViewOptions,
    inventory_tooltips: bool,
) -> AppResult<RgbaFrame> {
    if screens.is_empty() && status.is_none() {
        return render_session_frame(renderer, session, terrain, world_resources, ui, None, false);
    }
    let mut terrain_scene = false;
    renderer
        .begin_frame()
        .map_err(|error| AppError::runtime(format!("renderer begin_frame failed: {error}")))?;
    match terrain {
        Some(terrain) => {
            terrain_scene = true;
            renderer
                .clear(Color::BLACK)
                .map_err(|error| AppError::runtime(format!("renderer clear failed: {error}")))?;
            terrain
                .draw_scene(renderer, session, Some(CURSOR_DEST))
                .map_err(AppError::runtime)?;
            if terrain.render3d_hud_enabled() {
                draw_session_dialogue_overlay_with_options(
                    renderer,
                    session,
                    ui,
                    None,
                    false,
                    DialogueRenderOptions::default(),
                )
                .map_err(AppError::runtime)?;
                draw_hud_message_overlay(renderer, session, ui).map_err(AppError::runtime)?;
            } else {
                draw_session_overlays_with_options(
                    renderer,
                    session,
                    ui,
                    None,
                    false,
                    DialogueRenderOptions::default(),
                )
                .map_err(AppError::runtime)?;
            }
        }
        None => {
            let snapshot = session.map_snapshot().map_err(|error| {
                AppError::runtime(format!("cannot snapshot active map: {error}"))
            })?;
            renderer
                .clear(Color::rgb(12, 14, 20))
                .map_err(|error| AppError::runtime(format!("renderer clear failed: {error}")))?;
            draw_world_snapshot(renderer, &snapshot, world_resources)
                .map_err(|error| AppError::runtime(format!("world draw failed: {error}")))?;
            draw_session_overlays_with_options(
                renderer,
                session,
                ui,
                None,
                false,
                DialogueRenderOptions::default(),
            )
            .map_err(AppError::runtime)?;
        }
    }
    draw_teleport_names_overlay(renderer, session, ui).map_err(AppError::runtime)?;
    if hud_visible_from_session(session) {
        draw_status_line(renderer, ui, status).map_err(AppError::runtime)?;
    }
    draw_screen_stack(
        renderer,
        ui,
        session,
        screens,
        inventory_options,
        inventory_tooltips,
    )
    .map_err(AppError::runtime)?;
    draw_fade_overlay(renderer, session).map_err(AppError::runtime)?;
    let frame = renderer
        .end_frame()
        .map_err(|error| AppError::runtime(format!("renderer end_frame failed: {error}")))?;
    if terrain_scene {
        let pixels = quantize_rgb565_buffer(frame.pixels());
        RgbaFrame::new(frame.width(), frame.height(), pixels)
            .map_err(|error| AppError::runtime(format!("frame quantization failed: {error}")))
    } else {
        Ok(frame)
    }
}

/// Render one headless menu-mode replay frame (main menu plus any open screen).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_menu_frame(
    renderer: &mut Renderer,
    ui: Option<&TextUiAssets>,
    menu: &MainMenuState,
    screens: &ScreenStack,
    session: &GameSession,
    status: Option<&str>,
    inventory_options: &InventoryViewOptions,
    inventory_tooltips: bool,
) -> AppResult<RgbaFrame> {
    renderer
        .begin_frame()
        .map_err(|error| AppError::runtime(format!("renderer begin_frame failed: {error}")))?;
    renderer
        .clear(Color::rgb(8, 8, 12))
        .map_err(|error| AppError::runtime(format!("renderer clear failed: {error}")))?;
    draw_menu_frame(renderer, ui, menu, status).map_err(AppError::runtime)?;
    draw_screen_stack(
        renderer,
        ui,
        session,
        screens,
        inventory_options,
        inventory_tooltips,
    )
    .map_err(AppError::runtime)?;
    draw_fade_overlay(renderer, session).map_err(AppError::runtime)?;
    renderer
        .end_frame()
        .map_err(|error| AppError::runtime(format!("renderer end_frame failed: {error}")))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::f32::consts::FRAC_PI_2;

    use winit::keyboard::KeyCode;

    use super::{
        PressKeyRoute, RMB_CAMERA_RADIANS_PER_DELTA, console_blocks_pointer,
        console_dispatch_allowed, console_state_changed, console_step_can_tick,
        console_submit_refresh_required, console_submit_should_snap, console_toggle_suppresses_key,
        console_visible_hover, debug_gameplay_tick_active, movement_step,
        presentation_force_current, press_key_route, rmb_camera_rotation,
        software_cursor_drawn_for,
    };
    use crate::app::input::{BindingMap, MouseSettings};
    use crate::render3d::Camera;
    use crate::text::{CONSOLE_PANEL_BORDER, CONSOLE_PANEL_RECT};

    #[test]
    fn held_keys_map_to_camera_relative_movement_steps() {
        let bindings = BindingMap::original();
        let held = |keys: &[KeyCode]| keys.iter().copied().collect::<HashSet<_>>();

        let forward = bindings.movement_input(&held(&[KeyCode::KeyW]));
        assert_eq!(forward, (0.0, -1.0));
        let arrow_up = bindings.movement_input(&held(&[KeyCode::ArrowUp]));
        assert_eq!(arrow_up, forward);
        let diagonal = bindings.movement_input(&held(&[KeyCode::KeyW, KeyCode::KeyD]));
        assert_eq!(diagonal, (1.0, -1.0));
        let opposite = bindings.movement_input(&held(&[KeyCode::KeyA, KeyCode::KeyD]));
        assert_eq!(opposite, (0.0, 0.0));

        // Static/fallback movement keeps the original fixed world axes.
        assert_eq!(movement_step(forward, None), (0, -48));
        assert_eq!(movement_step(diagonal, None), (34, -34));

        let base = Camera::new([0.0, 2048.0, 2048.0], [0.0, 0.0, 0.0]);
        // Yaw 90 degrees moves W/Up toward +X.
        let yaw_90 = base.with_yaw(FRAC_PI_2);
        assert_eq!(movement_step(forward, Some(yaw_90)), (48, 0));
        // The same fixed diagonal length stays normalized after rotation.
        let (diagonal_x, diagonal_y) = movement_step(diagonal, Some(yaw_90));
        assert_eq!((diagonal_x, diagonal_y), (34, 34));
    }

    #[test]
    fn player_walk_and_run_steps_are_calibrated_and_lockable() {
        use super::{click_move_step, player_click_step, player_keyboard_step};

        let forward = (0.0, -1.0);
        assert_eq!(
            player_keyboard_step(forward, None, false, false, false),
            (0, -48)
        );
        let run_step = player_keyboard_step(forward, None, true, false, false);
        assert_eq!(run_step, (0, -72));
        assert!(
            run_step.1.abs() > 48,
            "run must be clearly faster than walk"
        );
        // Locked cutscene/dialogue/PlayerControl off and dead players cannot move.
        assert_eq!(
            player_keyboard_step(forward, None, false, true, false),
            (0, 0)
        );
        assert_eq!(
            player_keyboard_step(forward, None, true, false, true),
            (0, 0)
        );
        assert_eq!(click_move_step([0.0, 0.0], [500.0, 0.0], false), (48, 0));
        assert_eq!(click_move_step([0.0, 0.0], [500.0, 0.0], true), (72, 0));
        assert_eq!(
            player_click_step([0.0, 0.0], [500.0, 0.0], false, false, false),
            Some((48, 0))
        );
        assert_eq!(
            player_click_step([0.0, 0.0], [500.0, 0.0], true, true, false),
            None
        );
        // Input resumes cleanly once the lock is released.
        assert_eq!(
            player_keyboard_step(forward, None, false, false, false),
            (0, -48)
        );
        assert_eq!(
            player_click_step([0.0, 0.0], [500.0, 0.0], false, false, false),
            Some((48, 0))
        );
    }

    #[test]
    fn console_pause_gates_gameplay_ticks_and_pointer_routing() {
        assert!(debug_gameplay_tick_active(true, true, false, false));
        assert!(debug_gameplay_tick_active(true, true, true, false));
        assert!(!debug_gameplay_tick_active(true, true, true, true));
        assert!(!debug_gameplay_tick_active(false, true, true, false));
        assert!(!debug_gameplay_tick_active(true, false, true, false));
        assert!(debug_gameplay_tick_active(true, true, false, true));

        assert!(!console_blocks_pointer(false));
        assert!(console_blocks_pointer(true));

        // Manual console step bypasses only the console pause gate.
        assert!(console_step_can_tick(true, true, false));
        assert!(!console_step_can_tick(false, true, false));
        assert!(!console_step_can_tick(true, false, false));
        assert!(!console_step_can_tick(true, true, true));
    }

    #[test]
    fn console_routing_respects_game_scope_and_input_grace() {
        // A closed console cannot open outside active gameplay. An already
        // open console still receives a key so the window can close it.
        assert!(!console_dispatch_allowed(false, false));
        assert!(console_dispatch_allowed(false, true));
        assert!(console_dispatch_allowed(true, false));
        assert!(console_dispatch_allowed(true, true));

        // Console handling runs ahead of gameplay skip-key/input grace.
        assert_eq!(press_key_route(true, true, true), PressKeyRoute::Console);
        assert_eq!(
            press_key_route(false, true, true),
            PressKeyRoute::GraceBlocked
        );
        assert_eq!(
            press_key_route(false, true, false),
            PressKeyRoute::GraceBlocked
        );
        assert_eq!(
            press_key_route(false, false, true),
            PressKeyRoute::GraceBlocked
        );
        assert_eq!(
            press_key_route(false, false, false),
            PressKeyRoute::Gameplay
        );
    }

    #[test]
    fn software_cursor_hides_when_console_open_or_modal() {
        assert!(software_cursor_drawn_for(
            true, true, false, true, false, true, true
        ));
        assert!(!software_cursor_drawn_for(
            true, true, false, true, true, true, true
        ));
        assert!(!software_cursor_drawn_for(
            false, true, false, true, false, true, true
        ));
        assert!(!software_cursor_drawn_for(
            true, false, false, true, false, true, true
        ));
        assert!(!software_cursor_drawn_for(
            true, true, true, true, false, true, true
        ));
        assert!(!software_cursor_drawn_for(
            true, true, false, false, false, true, true
        ));
        assert!(!software_cursor_drawn_for(
            true, true, false, true, false, false, true
        ));
        assert!(!software_cursor_drawn_for(
            true, true, false, true, false, true, false
        ));
    }

    #[test]
    fn console_toggle_detection_and_key_suppression() {
        assert!(!console_state_changed(false, false));
        assert!(console_state_changed(false, true));
        assert!(console_state_changed(true, false));
        assert!(!console_state_changed(true, true));

        // Opening suppresses Backquote; closing suppresses Backquote or Escape.
        assert!(console_toggle_suppresses_key(
            false,
            true,
            KeyCode::Backquote
        ));
        assert!(!console_toggle_suppresses_key(false, true, KeyCode::Escape));
        assert!(console_toggle_suppresses_key(
            true,
            false,
            KeyCode::Backquote
        ));
        assert!(console_toggle_suppresses_key(true, false, KeyCode::Escape));
        assert!(!console_toggle_suppresses_key(true, false, KeyCode::KeyA));
        assert!(!console_toggle_suppresses_key(
            true,
            true,
            KeyCode::Backquote
        ));
        assert!(!console_toggle_suppresses_key(true, true, KeyCode::Escape));
        assert!(!console_toggle_suppresses_key(
            false,
            false,
            KeyCode::Backquote
        ));
    }

    #[test]
    fn console_submit_refresh_and_hover_visibility_helpers() {
        assert!(console_submit_refresh_required(true, true));
        assert!(!console_submit_refresh_required(true, false));
        assert!(!console_submit_refresh_required(false, true));
        assert!(!console_submit_refresh_required(false, false));

        assert_eq!(console_visible_hover(true, Some(7u32)), None);
        assert_eq!(console_visible_hover(false, Some(7u32)), Some(7u32));
        assert_eq!(console_visible_hover(true, None::<u32>), None);
        assert_eq!(console_visible_hover(false, None::<u32>), None);
    }

    #[test]
    fn console_submit_snaps_only_when_paused_or_world_changed() {
        assert!(!console_submit_should_snap(false, false, false));
        assert!(console_submit_should_snap(true, false, false));
        assert!(console_submit_should_snap(false, true, false));
        assert!(console_submit_should_snap(false, false, true));
        assert!(console_submit_should_snap(true, false, true));
    }

    #[test]
    fn presentation_holds_current_for_intro_transition_modal_combo_and_paused_console() {
        // Active gameplay (including an unpaused console overlay) interpolates.
        assert!(!presentation_force_current(
            false, false, true, false, false, false
        ));
        assert!(!presentation_force_current(
            false, false, true, false, true, false
        ));
        // Intro, transition, modal screens, combo editor, and paused console
        // render the exact current tick sample.
        assert!(presentation_force_current(
            true, false, true, false, false, false
        ));
        assert!(presentation_force_current(
            false, true, true, false, false, false
        ));
        assert!(presentation_force_current(
            false, false, false, false, false, false
        ));
        assert!(presentation_force_current(
            false, false, true, true, false, false
        ));
        assert!(presentation_force_current(
            false, false, true, false, true, true
        ));
    }

    #[test]
    fn fallback_console_overlay_draws_shared_panel_geometry() {
        use crate::renderer::{Color, RenderConfig, Renderer};

        let mut renderer =
            Renderer::new(&RenderConfig::headless(640, 480)).expect("headless renderer");
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::BLACK).expect("clear");
        super::draw_console_fallback_overlay(&mut renderer).expect("draw fallback overlay");
        let frame = renderer.end_frame().expect("end frame");

        // Outside the shared panel stays cleared black.
        assert_eq!(frame.pixel(320, 100), Some([0, 0, 0, 255]));
        assert_eq!(frame.pixel(639, 479), Some([0, 0, 0, 255]));
        // The shared border color is drawn at the panel's top-left corner.
        let border_x = CONSOLE_PANEL_RECT.x as u32;
        let border_y = CONSOLE_PANEL_RECT.y as u32;
        assert_eq!(
            frame.pixel(border_x, border_y),
            Some(CONSOLE_PANEL_BORDER.to_rgba())
        );
        // The panel interior is filled and opaque.
        let inner_x = (CONSOLE_PANEL_RECT.x + CONSOLE_PANEL_RECT.width * 0.5) as u32;
        let inner_y = (CONSOLE_PANEL_RECT.y + CONSOLE_PANEL_RECT.height * 0.5) as u32;
        let inside = frame.pixel(inner_x, inner_y).expect("inside panel pixel");
        assert_ne!(inside, [0, 0, 0, 255]);
        assert_eq!(inside[3], 255);
    }

    #[test]
    fn rmb_camera_rotation_applies_mouse_settings() {
        let delta = (10.0, -4.0);
        let default = rmb_camera_rotation(&MouseSettings::default(), delta);
        assert_eq!(default, (-10.0 * 0.002, 4.0 * 0.002));

        let invert_x = MouseSettings {
            invert_x: true,
            ..MouseSettings::default()
        };
        assert_eq!(
            rmb_camera_rotation(&invert_x, delta),
            (10.0 * 0.002, 4.0 * 0.002)
        );

        let invert_y = MouseSettings {
            invert_y: true,
            ..MouseSettings::default()
        };
        assert_eq!(
            rmb_camera_rotation(&invert_y, delta),
            (-10.0 * 0.002, -4.0 * 0.002)
        );

        let both = MouseSettings {
            sensitivity: 2.5,
            invert_x: true,
            invert_y: true,
        };
        let (yaw, pitch) = rmb_camera_rotation(&both, delta);
        assert!((yaw - 25.0 * RMB_CAMERA_RADIANS_PER_DELTA).abs() < 1e-6);
        assert!((pitch + 10.0 * RMB_CAMERA_RADIANS_PER_DELTA).abs() < 1e-6);
    }
}
