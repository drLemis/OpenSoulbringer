//! Window-only presentation interpolation between fixed 100 ms simulation ticks.
//!
//! The simulation, saves, replay frames, and headless rendering stay tied to
//! the deterministic 100 ms tick. The windowed renderer additionally keeps
//! pure [`PresentationSample`] snapshots from the previous and current ticks so
//! movement, camera follow, doors, and carts can draw at the display refresh
//! rate without changing session state.
//!
//! Limits in this pass:
//! - discrete animation frames, weather, ambient/fire/FX markers, water,
//!   rain/snow, fade overlays, and HUD/dialogue stay tick-driven;
//! - interpolation uses previous-to-current sampling (one tick visual
//!   latency) instead of velocity extrapolation;
//! - discontinuities (map/tick gaps, teleports, `PlaceC`, respawns, camera
//!   cuts/source changes, large jumps) snap per item or for the whole timeline.

use std::collections::BTreeMap;

use crate::animation::ActorAnimationSnapshot;
use crate::entity::{CharacterId, DoorId, DoorState};
use crate::render3d::Camera;
use crate::session::GameSession;

use super::camera::interpolate_camera;
use super::terrain::CameraSource;

/// Maximum per-tick character position delta in raw world units that is
/// interpolated. Scripted `MoveC` moves at most 250 units per tick and window
/// movement at most 72 units per tick; larger jumps (teleports, respawns,
/// scripted placement) snap.
pub const CHARACTER_POSITION_SNAP_DISTANCE: f32 = 512.0;
/// Maximum per-tick cart position delta in raw world units that is
/// interpolated. One `MoveCart` step is 256 units; multi-step jumps snap.
pub const CART_POSITION_SNAP_DISTANCE: f32 = 300.0;
/// Maximum per-tick camera eye/target translation in raw world units that is
/// interpolated. Explicit script cuts snap through camera counters as well.
pub const CAMERA_POSITION_SNAP_DISTANCE: f32 = 1024.0;
/// Minimum relative zoom change that snaps instead of interpolating.
pub const CAMERA_ZOOM_SNAP_RELATIVE: f32 = 0.5;
/// Camera orientation change in radians that snaps instead of interpolating.
pub const CAMERA_ORIENTATION_SNAP_RADIANS: f32 = 1.5;
/// Door closed-ratio change that snaps instead of interpolating. Normal door
/// movement uses small speed increments; direct open/close commands jump by
/// roughly `1.0`.
pub const DOOR_RATIO_SNAP_DELTA: f32 = 0.5;

/// One character's visual-only state captured at a tick boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterVisualSample {
    /// Script ID (`P` for the player) used for profile/animation lookups.
    pub script_id: String,
    /// World position in renderer units with terrain height resolved.
    pub position: [f32; 3],
    /// Facing angle in radians.
    pub facing: f32,
    /// Animation snapshot from the session at capture time.
    pub animation: Option<ActorAnimationSnapshot>,
    /// Current alive state; death and respawn snap this character.
    pub alive: bool,
    /// Transient session discontinuity serial for `PlaceC`, teleports, and
    /// other position writers that moved this character.
    pub discontinuity_serial: u64,
}

/// One door's visual-only state captured at a tick boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorVisualSample {
    /// Clamped closed ratio (`0.0` open, `1.0` closed).
    pub closed_ratio: f32,
    /// Current door state used for direct open/close snap detection.
    pub state: DoorState,
}

/// One cart's visual-only state captured at a tick boundary.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CartVisualSample {
    /// Map position in world units, fractional while interpolating.
    pub position: Option<[f32; 2]>,
}

/// A pure presentation snapshot bounded by map key and simulation tick.
#[derive(Debug, Clone, PartialEq)]
pub struct PresentationSample {
    /// Case-folded active map level name.
    pub map_key: String,
    /// Session tick count when the sample was captured.
    pub tick: u64,
    /// Resolved render camera pose (arbiter-resolved for follow/script views).
    pub camera: Camera,
    /// Source of `camera`.
    pub camera_source: CameraSource,
    /// Session `CameraState::cut_count`; camera cuts snap.
    pub camera_cut_count: u64,
    /// Session `CameraState::centre_count`; recenter jumps snap.
    pub camera_centre_count: u64,
    /// Characters keyed by stable ID.
    pub characters: BTreeMap<CharacterId, CharacterVisualSample>,
    /// Active-map doors keyed by stable ID.
    pub doors: BTreeMap<DoorId, DoorVisualSample>,
    /// Carts keyed by cart ID.
    pub carts: BTreeMap<i32, CartVisualSample>,
}

/// Capture a read-only presentation snapshot from `session` and the resolved
/// render camera. Returns `None` when no map is active.
///
/// Character discontinuities come from the session's transient counters, so
/// capture is O(character count) and does not scan event logs or teleport
/// histories.
pub fn capture_presentation_sample(
    session: &GameSession,
    camera: Camera,
    camera_source: CameraSource,
) -> Option<PresentationSample> {
    let world = session.map()?;
    let level = world.entry().level.clone();
    let map_key = level.to_ascii_lowercase();

    let mut characters = BTreeMap::new();
    for character in session.entities().characters() {
        let x = f32::from(character.position.x);
        let y = f32::from(character.position.y);
        let z = world
            .height_at(
                i32::from(character.position.x),
                i32::from(character.position.y),
            )
            .map(|height| height as f32)
            .unwrap_or(character.position.z as f32);
        let animation = session.character_animation(&character.script_id);
        characters.insert(
            character.id,
            CharacterVisualSample {
                script_id: character.script_id.clone(),
                position: [x, y, z],
                facing: character.facing,
                animation,
                alive: character.is_alive(),
                discontinuity_serial: session.character_discontinuity_serial(character.id),
            },
        );
    }

    let mut doors = BTreeMap::new();
    for door in session.entities().doors() {
        if !door.map.eq_ignore_ascii_case(&level) || door.is_not_a_door() {
            continue;
        }
        doors.insert(
            door.id,
            DoorVisualSample {
                closed_ratio: door.closed_ratio.clamp(0.0, 1.0),
                state: door.state,
            },
        );
    }

    let mut carts = BTreeMap::new();
    for cart in session.presentation().carts.values() {
        carts.insert(
            cart.id,
            CartVisualSample {
                position: cart.position.map(|(x, y)| [x as f32, y as f32]),
            },
        );
    }

    let camera_state = &session.presentation().camera;
    Some(PresentationSample {
        map_key,
        tick: session.tick_count(),
        camera,
        camera_source,
        camera_cut_count: camera_state.cut_count,
        camera_centre_count: camera_state.centre_count,
        characters,
        doors,
        carts,
    })
}

/// Map an accumulator remainder in milliseconds to an interpolation fraction
/// in `0..=1`. A zero or non-finite tick length maps to `1.0`.
pub fn alpha_from_accumulated(accumulated_ms: u64, tick_ms: u64) -> f32 {
    if tick_ms == 0 {
        return 1.0;
    }
    (accumulated_ms as f32 / tick_ms as f32).clamp(0.0, 1.0)
}

fn near(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        near(a[0], b[0], t),
        near(a[1], b[1], t),
        near(a[2], b[2], t),
    ]
}

fn wrap_angle(value: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    if !value.is_finite() {
        return value;
    }
    let wrapped = value.rem_euclid(TAU);
    let wrapped = if wrapped > PI { wrapped - TAU } else { wrapped };
    if wrapped == -PI { PI } else { wrapped }
}

fn lerp_angle(from: f32, to: f32, t: f32) -> f32 {
    if !from.is_finite() {
        return to;
    }
    if !to.is_finite() {
        return from;
    }
    from + wrap_angle(to - from) * t
}

fn finite_position(position: [f32; 3]) -> bool {
    position.iter().all(|value| value.is_finite())
}

fn finite_position2(position: [f32; 2]) -> bool {
    position.iter().all(|value| value.is_finite())
}

fn planar_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

fn distance3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn camera_finite(camera: Camera) -> bool {
    camera.eye.iter().all(|v| v.is_finite())
        && camera.target.iter().all(|v| v.is_finite())
        && camera.roll.is_finite()
        && camera.zoom.is_finite()
        && camera.zoom > 0.0
        && camera.yaw.is_finite()
        && camera.pitch.is_finite()
}

fn zoom_snaps(previous: f32, current: f32) -> bool {
    if !previous.is_finite() || !current.is_finite() || previous <= 0.0 || current <= 0.0 {
        return true;
    }
    let scale = previous.abs().max(current.abs()).max(1.0);
    (previous - current).abs() / scale >= CAMERA_ZOOM_SNAP_RELATIVE
}

fn player_discontinuity_serial(sample: &PresentationSample) -> Option<u64> {
    sample
        .characters
        .values()
        .find(|character| character.script_id.eq_ignore_ascii_case("P"))
        .map(|character| character.discontinuity_serial)
}

fn camera_snaps(previous: &PresentationSample, current: &PresentationSample) -> bool {
    if previous.camera_source != current.camera_source
        || previous.camera_cut_count != current.camera_cut_count
        || previous.camera_centre_count != current.camera_centre_count
        || player_discontinuity_serial(previous) != player_discontinuity_serial(current)
    {
        return true;
    }
    let from = previous.camera;
    let to = current.camera;
    if !camera_finite(from) || !camera_finite(to) {
        return true;
    }
    let position_limit = CAMERA_POSITION_SNAP_DISTANCE * CAMERA_POSITION_SNAP_DISTANCE;
    if distance3(from.eye, to.eye) > position_limit
        || distance3(from.target, to.target) > position_limit
    {
        return true;
    }
    if wrap_angle(to.yaw - from.yaw).abs() > CAMERA_ORIENTATION_SNAP_RADIANS
        || (to.pitch - from.pitch).abs() > CAMERA_ORIENTATION_SNAP_RADIANS
        || (to.roll - from.roll).abs() > CAMERA_ORIENTATION_SNAP_RADIANS
    {
        return true;
    }
    zoom_snaps(from.zoom, to.zoom)
}

fn character_snaps(previous: &CharacterVisualSample, current: &CharacterVisualSample) -> bool {
    previous.script_id != current.script_id
        || previous.alive != current.alive
        || previous.discontinuity_serial != current.discontinuity_serial
        || !previous.facing.is_finite()
        || !current.facing.is_finite()
        || previous
            .animation
            .as_ref()
            .is_some_and(|animation| animation.dead)
            != current
                .animation
                .as_ref()
                .is_some_and(|animation| animation.dead)
        || !finite_position(previous.position)
        || !finite_position(current.position)
        || planar_distance(previous.position, current.position)
            >= CHARACTER_POSITION_SNAP_DISTANCE * CHARACTER_POSITION_SNAP_DISTANCE
}

fn door_direct_state_change(previous: DoorState, current: DoorState) -> bool {
    if previous == current {
        return false;
    }
    match (previous, current) {
        (DoorState::Opening, DoorState::Open)
        | (DoorState::Closing, DoorState::Closed)
        | (DoorState::Locking, DoorState::Locked) => false,
        (state, next) if !state.is_transitional() && next.is_transitional() => false,
        _ => true,
    }
}

fn door_snaps(previous: &DoorVisualSample, current: &DoorVisualSample) -> bool {
    door_direct_state_change(previous.state, current.state)
        || !previous.closed_ratio.is_finite()
        || !current.closed_ratio.is_finite()
        || (previous.closed_ratio - current.closed_ratio).abs() >= DOOR_RATIO_SNAP_DELTA
}

fn cart_snaps(previous: &CartVisualSample, current: &CartVisualSample) -> bool {
    match (previous.position, current.position) {
        (Some(from), Some(to)) => {
            if !finite_position2(from) || !finite_position2(to) {
                return true;
            }
            let dx = from[0] - to[0];
            let dy = from[1] - to[1];
            dx * dx + dy * dy > CART_POSITION_SNAP_DISTANCE * CART_POSITION_SNAP_DISTANCE
        }
        _ => true,
    }
}

fn interpolate_camera_presentation(from: Camera, to: Camera, t: f32) -> Camera {
    let mut camera = interpolate_camera(from, to, t);
    camera.yaw = lerp_angle(from.yaw, to.yaw, t);
    camera.roll = lerp_angle(from.roll, to.roll, t);
    camera
}

fn sanitize_character(
    sample: &mut CharacterVisualSample,
    previous: Option<&CharacterVisualSample>,
) {
    if !finite_position(sample.position) {
        sample.position = previous
            .map(|character| character.position)
            .filter(|position| finite_position(*position))
            .unwrap_or([0.0; 3]);
    }
    if !sample.facing.is_finite() {
        sample.facing = previous
            .map(|character| character.facing)
            .filter(|facing| facing.is_finite())
            .unwrap_or(0.0);
    }
}

/// Interpolate two tick samples at `alpha` in `0..=1`.
///
/// Samples from different maps or non-consecutive ticks resolve to `current`.
/// Missing IDs use current-only values, and per-item discontinuities snap to
/// current while other items continue interpolating. At `alpha >= 1` the
/// result equals `current` exactly.
pub fn interpolate_sample(
    previous: &PresentationSample,
    current: &PresentationSample,
    alpha: f32,
) -> PresentationSample {
    let alpha = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        1.0
    };
    if alpha >= 1.0
        || previous.map_key != current.map_key
        || current.tick != previous.tick.saturating_add(1)
    {
        return current.clone();
    }

    let mut characters = BTreeMap::new();
    for (id, cur) in &current.characters {
        let previous_character = previous.characters.get(id);
        let snapped = previous_character.is_some_and(|prev| character_snaps(prev, cur));
        let mut sample = match previous_character {
            Some(prev) if !snapped => {
                let position = if alpha <= 0.0 {
                    prev.position
                } else {
                    lerp3(prev.position, cur.position, alpha)
                };
                CharacterVisualSample {
                    script_id: cur.script_id.clone(),
                    position,
                    facing: if alpha <= 0.0 {
                        prev.facing
                    } else {
                        lerp_angle(prev.facing, cur.facing, alpha)
                    },
                    animation: cur.animation.clone(),
                    alive: cur.alive,
                    discontinuity_serial: cur.discontinuity_serial,
                }
            }
            _ => cur.clone(),
        };
        sanitize_character(&mut sample, previous_character);
        characters.insert(*id, sample);
    }

    let mut doors = BTreeMap::new();
    for (id, cur) in &current.doors {
        let sample = match previous.doors.get(id) {
            Some(prev) if !door_snaps(prev, cur) => {
                let ratio = if alpha <= 0.0 {
                    prev.closed_ratio
                } else {
                    near(prev.closed_ratio, cur.closed_ratio, alpha)
                };
                DoorVisualSample {
                    closed_ratio: ratio.clamp(0.0, 1.0),
                    state: if alpha <= 0.0 { prev.state } else { cur.state },
                }
            }
            _ => {
                let mut sample = *cur;
                if !sample.closed_ratio.is_finite() {
                    sample.closed_ratio = previous
                        .doors
                        .get(id)
                        .map(|door| door.closed_ratio)
                        .filter(|ratio| ratio.is_finite())
                        .unwrap_or(0.0);
                }
                sample.closed_ratio = sample.closed_ratio.clamp(0.0, 1.0);
                sample
            }
        };
        doors.insert(*id, sample);
    }

    let mut carts = BTreeMap::new();
    for (id, cur) in &current.carts {
        let sample = match previous.carts.get(id) {
            Some(prev) if !cart_snaps(prev, cur) => {
                let position = match (prev.position, cur.position) {
                    (Some(from), Some(to)) => Some(if alpha <= 0.0 {
                        from
                    } else {
                        [near(from[0], to[0], alpha), near(from[1], to[1], alpha)]
                    }),
                    _ => None,
                };
                CartVisualSample { position }
            }
            _ => {
                let position = match cur.position {
                    Some(position) if finite_position2(position) => Some(position),
                    _ => previous
                        .carts
                        .get(id)
                        .and_then(|cart| cart.position)
                        .filter(|position| finite_position2(*position)),
                };
                CartVisualSample { position }
            }
        };
        carts.insert(*id, sample);
    }

    let camera = if camera_snaps(previous, current) || alpha >= 1.0 {
        current.camera
    } else if alpha <= 0.0 {
        previous.camera
    } else {
        interpolate_camera_presentation(previous.camera, current.camera, alpha)
    };

    PresentationSample {
        map_key: current.map_key.clone(),
        tick: current.tick,
        camera,
        camera_source: current.camera_source,
        camera_cut_count: current.camera_cut_count,
        camera_centre_count: current.camera_centre_count,
        characters,
        doors,
        carts,
    }
}

fn player_state(sample: &PresentationSample) -> Option<bool> {
    sample
        .characters
        .values()
        .find(|character| character.script_id.eq_ignore_ascii_case("P"))
        .map(|character| character.alive)
}

/// Window-only timeline holding the last two completed tick samples.
#[derive(Debug, Clone)]
pub struct PresentationTimeline {
    previous: Option<PresentationSample>,
    current: Option<PresentationSample>,
    alpha: f32,
    snapped: bool,
    persistent_snap: bool,
}

impl Default for PresentationTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl PresentationTimeline {
    /// Empty timeline that renders current/exact samples.
    pub fn new() -> Self {
        Self {
            previous: None,
            current: None,
            alpha: 1.0,
            snapped: true,
            persistent_snap: false,
        }
    }

    /// Last tick sample, when present.
    pub fn previous(&self) -> Option<&PresentationSample> {
        self.previous.as_ref()
    }

    /// Current tick sample, when present.
    pub fn current(&self) -> Option<&PresentationSample> {
        self.current.as_ref()
    }

    /// Current interpolation fraction in `0..=1`.
    pub fn alpha(&self) -> f32 {
        self.alpha
    }

    /// True after a snap/hold until the next consecutive tick pair.
    pub fn is_snapped(&self) -> bool {
        self.snapped
    }

    /// True when a persistent snap (for example script game-over) holds across
    /// tick commits until explicitly released.
    pub fn is_persistent_snap(&self) -> bool {
        self.persistent_snap
    }

    /// True when a sample is available.
    pub fn has_sample(&self) -> bool {
        self.current.is_some()
    }

    /// Drop all samples.
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    fn install_snap(&mut self, sample: PresentationSample, persistent: bool) {
        self.previous = Some(sample.clone());
        self.current = Some(sample);
        self.alpha = 1.0;
        self.snapped = true;
        self.persistent_snap = persistent;
    }

    /// Snap to `sample`: previous and current both equal the sample and the
    /// visual alpha is `1.0`.
    pub fn snap(&mut self, sample: PresentationSample) {
        self.install_snap(sample, false);
    }

    /// Snap to `sample` and keep the snap across subsequent tick commits until
    /// [`Self::clear_persistent_snap`] or a later non-persistent snap.
    pub fn snap_persistent(&mut self, sample: PresentationSample) {
        self.install_snap(sample, true);
    }

    /// Release a persistent snap (the timeline remains snapped until the next
    /// normal tick commit).
    pub fn clear_persistent_snap(&mut self) {
        self.persistent_snap = false;
    }

    /// Snap to the existing current sample (used while paused/modal or after
    /// a console command refresh).
    pub fn hold_current(&mut self) {
        if let Some(current) = self.current.clone() {
            self.previous = Some(current);
            self.alpha = 1.0;
            self.snapped = true;
        }
    }

    /// Replace both tick samples' camera fields with a freshly resolved camera
    /// (camera controls apply immediately without disturbing character
    /// interpolation).
    pub fn snap_camera(
        &mut self,
        camera: Camera,
        source: CameraSource,
        cut_count: u64,
        centre_count: u64,
    ) {
        for sample in [self.previous.as_mut(), self.current.as_mut()]
            .into_iter()
            .flatten()
        {
            sample.camera = camera;
            sample.camera_source = source;
            sample.camera_cut_count = cut_count;
            sample.camera_centre_count = centre_count;
        }
    }

    /// Commit one completed simulation tick. Global discontinuities (map
    /// change, non-consecutive tick, player death/respawn) snap to `after`.
    pub fn commit_tick(&mut self, before: PresentationSample, after: PresentationSample) {
        if self.persistent_snap {
            self.previous = Some(after.clone());
            self.current = Some(after);
            self.alpha = 1.0;
            self.snapped = true;
            return;
        }
        let discontinuity = before.map_key != after.map_key
            || after.tick != before.tick.saturating_add(1)
            || player_state(&before) != player_state(&after);
        if discontinuity {
            self.snap(after);
            return;
        }
        self.previous = Some(before);
        self.current = Some(after);
        self.alpha = 0.0;
        self.snapped = false;
    }

    /// Update alpha while gameplay ticks are active. Snapped/held timelines
    /// stay at current (`alpha = 1.0`) until the next consecutive tick pair.
    pub fn set_active_alpha(&mut self, accumulated_ms: u64, tick_ms: u64) {
        self.alpha = if self.snapped {
            1.0
        } else {
            alpha_from_accumulated(accumulated_ms, tick_ms)
        };
    }

    /// Set the explicit interpolation fraction (clamped to `0..=1`).
    ///
    /// An explicit fraction clears snap/hold flags so the requested alpha is
    /// honored; when the snapped samples are equal (previous == current) the
    /// visual remains at current until a new tick pair is committed.
    pub fn set_alpha(&mut self, alpha: f32) {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.alpha = alpha;
        self.snapped = false;
        self.persistent_snap = false;
    }

    /// Resolve the render sample at the stored alpha.
    pub fn visual_sample(&self) -> Option<PresentationSample> {
        let current = self.current.as_ref()?;
        if self.snapped || self.persistent_snap {
            return Some(current.clone());
        }
        match self.previous.as_ref() {
            Some(previous) => Some(interpolate_sample(previous, current, self.alpha)),
            None => Some(current.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_sample(tick: u64) -> PresentationSample {
        let mut doors = BTreeMap::new();
        doors.insert(
            DoorId(1),
            DoorVisualSample {
                closed_ratio: 1.0,
                state: DoorState::Closed,
            },
        );
        let mut characters = BTreeMap::new();
        characters.insert(
            CharacterId(1),
            CharacterVisualSample {
                script_id: "P".to_owned(),
                position: [100.0, 100.0, 10.0],
                facing: 0.0,
                animation: None,
                alive: true,
                discontinuity_serial: 0,
            },
        );
        let mut carts = BTreeMap::new();
        carts.insert(
            7,
            CartVisualSample {
                position: Some([200.0, 200.0]),
            },
        );
        PresentationSample {
            map_key: "demo".to_owned(),
            tick,
            camera: Camera::new([0.0, 2048.0, 2048.0], [0.0, 0.0, 0.0]),
            camera_source: CameraSource::Follow,
            camera_cut_count: 0,
            camera_centre_count: 0,
            characters,
            doors,
            carts,
        }
    }

    #[test]
    fn alpha_mapping_clamps_accumulator() {
        assert_eq!(alpha_from_accumulated(0, 100), 0.0);
        assert!((alpha_from_accumulated(50, 100) - 0.5).abs() < 1e-6);
        assert_eq!(alpha_from_accumulated(100, 100), 1.0);
        assert_eq!(alpha_from_accumulated(150, 100), 1.0);
        assert_eq!(alpha_from_accumulated(25, 0), 1.0);
    }

    #[test]
    fn position_and_facing_interpolate_with_shortest_angle_wrap() {
        let mut previous = base_sample(10);
        let mut current = base_sample(11);
        let prev_char = previous.characters.get_mut(&CharacterId(1)).unwrap();
        prev_char.position = [0.0, 0.0, 0.0];
        prev_char.facing = 3.0;
        let cur_char = current.characters.get_mut(&CharacterId(1)).unwrap();
        cur_char.position = [100.0, 40.0, 20.0];
        cur_char.facing = -3.0;

        let start = interpolate_sample(&previous, &current, 0.0);
        let start_char = start.characters.get(&CharacterId(1)).unwrap();
        assert_eq!(start_char.position, [0.0, 0.0, 0.0]);
        assert_eq!(start_char.facing, 3.0);

        let mid = interpolate_sample(&previous, &current, 0.5);
        let mid_char = mid.characters.get(&CharacterId(1)).unwrap();
        assert_eq!(mid_char.position, [50.0, 20.0, 10.0]);
        // 3.0 -> -3.0 wraps through pi, not through zero.
        assert!(mid_char.facing.abs() > 3.0);
        assert!(mid_char.facing.is_finite());

        let end = interpolate_sample(&previous, &current, 1.0);
        assert_eq!(end, current);
    }

    #[test]
    fn wrap_angle_handles_huge_finite_values_without_hanging() {
        let wrapped = wrap_angle(1.0e30);
        assert!(wrapped.is_finite());
        assert!(wrapped >= -std::f32::consts::PI && wrapped <= std::f32::consts::PI);
        let mut previous = base_sample(1);
        let mut current = base_sample(2);
        previous.characters.get_mut(&CharacterId(1)).unwrap().facing = f32::NAN;
        current.characters.get_mut(&CharacterId(1)).unwrap().facing = 0.5;
        let mid = interpolate_sample(&previous, &current, 0.5);
        let character = mid.characters.get(&CharacterId(1)).unwrap();
        assert!(character.facing.is_finite());
    }

    #[test]
    fn character_and_cart_large_jumps_snap_but_normal_steps_interpolate() {
        let previous = base_sample(1);
        let mut current = base_sample(2);
        current
            .characters
            .get_mut(&CharacterId(1))
            .unwrap()
            .position = [100.0 + 48.0, 100.0, 10.0];
        current.carts.get_mut(&7).unwrap().position = Some([456.0, 200.0]);
        let mid = interpolate_sample(&previous, &current, 0.5);
        assert_eq!(
            mid.characters.get(&CharacterId(1)).unwrap().position[0],
            124.0
        );
        assert_eq!(mid.carts.get(&7).unwrap().position, Some([328.0, 200.0]));

        let mut teleported = base_sample(2);
        teleported
            .characters
            .get_mut(&CharacterId(1))
            .unwrap()
            .position = [100.0 + CHARACTER_POSITION_SNAP_DISTANCE, 100.0, 10.0];
        teleported.carts.get_mut(&7).unwrap().position = Some([200.0 + 512.0, 200.0]);
        let mid = interpolate_sample(&previous, &teleported, 0.5);
        assert_eq!(
            mid.characters.get(&CharacterId(1)).unwrap().position,
            teleported.characters.get(&CharacterId(1)).unwrap().position
        );
        assert_eq!(
            mid.carts.get(&7).unwrap().position,
            Some([200.0 + 512.0, 200.0])
        );
    }

    #[test]
    fn discontinuity_serial_and_death_snap_characters_including_facing() {
        let previous = base_sample(1);
        let mut placed = base_sample(2);
        {
            let character = placed.characters.get_mut(&CharacterId(1)).unwrap();
            character.position = [110.0, 100.0, 10.0];
            character.facing = 2.0;
            character.discontinuity_serial = 1;
        }
        let mid = interpolate_sample(&previous, &placed, 0.5);
        let snapped = mid.characters.get(&CharacterId(1)).unwrap();
        assert_eq!(snapped.position, [110.0, 100.0, 10.0]);
        assert_eq!(snapped.facing, 2.0);

        let mut dead = base_sample(2);
        {
            let character = dead.characters.get_mut(&CharacterId(1)).unwrap();
            character.position = [110.0, 100.0, 10.0];
            character.alive = false;
        }
        let mid = interpolate_sample(&previous, &dead, 0.5);
        assert_eq!(
            mid.characters.get(&CharacterId(1)).unwrap().position,
            [110.0, 100.0, 10.0]
        );

        let mut facing_nan = base_sample(2);
        facing_nan
            .characters
            .get_mut(&CharacterId(1))
            .unwrap()
            .facing = f32::NAN;
        let mid = interpolate_sample(&previous, &facing_nan, 0.5);
        assert_eq!(mid.characters.get(&CharacterId(1)).unwrap().facing, 0.0);
    }

    #[test]
    fn missing_ids_use_current_only() {
        let previous = base_sample(1);
        let mut current = base_sample(2);
        current.characters.clear();
        let spawned = CharacterVisualSample {
            script_id: "NPC".to_owned(),
            position: [300.0, 300.0, 0.0],
            facing: 0.0,
            animation: None,
            alive: true,
            discontinuity_serial: 0,
        };
        current.characters.insert(CharacterId(2), spawned.clone());
        let mid = interpolate_sample(&previous, &current, 0.25);
        assert!(!mid.characters.contains_key(&CharacterId(1)));
        assert_eq!(mid.characters.get(&CharacterId(2)), Some(&spawned));
    }

    #[test]
    fn doors_interpolate_but_direct_open_close_and_state_changes_snap() {
        let previous = base_sample(1);
        let mut current = base_sample(2);
        current.doors.get_mut(&DoorId(1)).unwrap().closed_ratio = 0.7;
        let mid = interpolate_sample(&previous, &current, 0.5);
        assert!((mid.doors.get(&DoorId(1)).unwrap().closed_ratio - 0.85).abs() < 1e-6);

        let mut direct = base_sample(2);
        let door = direct.doors.get_mut(&DoorId(1)).unwrap();
        door.closed_ratio = 0.0;
        door.state = DoorState::Open;
        let mid = interpolate_sample(&previous, &direct, 0.5);
        assert_eq!(mid.doors.get(&DoorId(1)).unwrap().closed_ratio, 0.0);

        // Small ratio delta with a direct non-transitional state change snaps.
        let mut locked = base_sample(2);
        let door = locked.doors.get_mut(&DoorId(1)).unwrap();
        door.closed_ratio = 0.9;
        door.state = DoorState::Locked;
        let mid = interpolate_sample(&previous, &locked, 0.5);
        let door = mid.doors.get(&DoorId(1)).unwrap();
        assert_eq!(door.state, DoorState::Locked);
        assert_eq!(door.closed_ratio, 0.9);

        // Starting a normal transition does not snap; alpha=0 keeps the
        // previous state paired with the previous ratio.
        let mut opening = base_sample(2);
        let door = opening.doors.get_mut(&DoorId(1)).unwrap();
        door.closed_ratio = 0.9;
        door.state = DoorState::Opening;
        let start = interpolate_sample(&previous, &opening, 0.0);
        let door = start.doors.get(&DoorId(1)).unwrap();
        assert_eq!(door.state, DoorState::Closed);
        assert_eq!(door.closed_ratio, 1.0);
    }

    #[test]
    fn door_direct_snap_from_transitional_previous_state() {
        let previous = DoorVisualSample {
            closed_ratio: 0.8,
            state: DoorState::Opening,
        };
        let direct_closed = DoorVisualSample {
            closed_ratio: 1.0,
            state: DoorState::Closed,
        };
        assert!(door_snaps(&previous, &direct_closed));
        let natural_open = DoorVisualSample {
            closed_ratio: 0.0,
            state: DoorState::Open,
        };
        assert!(!door_direct_state_change(
            DoorState::Opening,
            DoorState::Open
        ));
        assert!(!door_direct_state_change(
            DoorState::Closing,
            DoorState::Closed
        ));
        // Large ratio jump still snaps even on a natural completion.
        assert!(door_snaps(&previous, &natural_open));
    }

    #[test]
    fn camera_source_cut_jump_and_zoom_changes_snap() {
        let previous = base_sample(1);
        let mut source_changed = base_sample(2);
        source_changed.camera_source = CameraSource::Script;
        let mid = interpolate_sample(&previous, &source_changed, 0.5);
        assert_eq!(mid.camera, source_changed.camera);

        let mut cut = base_sample(2);
        cut.camera_cut_count = 1;
        cut.camera = Camera::new([10.0, 10.0, 10.0], [11.0, 11.0, 11.0]);
        let mid = interpolate_sample(&previous, &cut, 0.5);
        assert_eq!(mid.camera, cut.camera);

        let mut jumped = base_sample(2);
        jumped.camera = Camera::new(
            [CAMERA_POSITION_SNAP_DISTANCE + 1.0, 2048.0, 2048.0],
            [0.0, 0.0, 0.0],
        );
        let mid = interpolate_sample(&previous, &jumped, 0.5);
        assert_eq!(mid.camera, jumped.camera);

        let mut zoomed = base_sample(2);
        zoomed.camera.zoom *= 2.0;
        let mid = interpolate_sample(&previous, &zoomed, 0.5);
        assert_eq!(mid.camera, zoomed.camera);

        let mut moved = base_sample(2);
        moved.camera = Camera::new([0.0, 2048.0 + 200.0, 2048.0], [0.0, 200.0, 0.0]);
        let mid = interpolate_sample(&previous, &moved, 0.5);
        assert!((mid.camera.target[1] - 100.0).abs() < 1e-4);
    }

    #[test]
    fn camera_alpha_zero_snap_and_yaw_shortest_wrap() {
        let previous = base_sample(1);
        let mut cut = base_sample(2);
        cut.camera_cut_count = 1;
        cut.camera_source = CameraSource::Script;
        cut.camera = Camera::new([500.0, 500.0, 500.0], [600.0, 600.0, 600.0]);
        let start = interpolate_sample(&previous, &cut, 0.0);
        assert_eq!(start.camera, cut.camera);
        assert_eq!(start.camera_source, cut.camera_source);
        assert_eq!(start.camera_cut_count, 1);

        let mut prev = base_sample(1);
        prev.camera.yaw = 3.0;
        let mut cur = base_sample(2);
        cur.camera.yaw = -3.0;
        let mid = interpolate_sample(&prev, &cur, 0.5);
        assert!(mid.camera.yaw.abs() > 3.0);
        assert!(mid.camera.yaw.is_finite());
    }

    #[test]
    fn player_serial_change_snaps_follow_camera_but_other_characters_interpolate() {
        let mut previous = base_sample(1);
        let mut current = base_sample(2);
        // Small player teleport below distance threshold but with new serial.
        {
            let player = current.characters.get_mut(&CharacterId(1)).unwrap();
            player.position = [110.0, 100.0, 10.0];
            player.discontinuity_serial = 1;
        }
        let mut npc = CharacterVisualSample {
            script_id: "NPC".to_owned(),
            position: [300.0, 300.0, 0.0],
            facing: 0.0,
            animation: None,
            alive: true,
            discontinuity_serial: 0,
        };
        previous.characters.insert(CharacterId(2), npc.clone());
        npc.position = [328.0, 300.0, 0.0];
        current.characters.insert(CharacterId(2), npc.clone());
        current.camera.target = [110.0, 100.0, 10.0];
        current.camera.eye = [110.0, 2148.0, 2058.0];
        let mid = interpolate_sample(&previous, &current, 0.5);
        assert_eq!(mid.camera.target, current.camera.target);
        assert_eq!(
            mid.characters.get(&CharacterId(2)).unwrap().position,
            [314.0, 300.0, 0.0]
        );
    }

    #[test]
    fn map_or_tick_gap_snaps_whole_sample() {
        let previous = base_sample(1);
        let mut changed_map = base_sample(2);
        changed_map.map_key = "thard".to_owned();
        assert_eq!(
            interpolate_sample(&previous, &changed_map, 0.5),
            changed_map
        );

        let skipped = base_sample(3);
        assert_eq!(interpolate_sample(&previous, &skipped, 0.5), skipped);
    }

    #[test]
    fn timeline_commits_holds_and_snaps() {
        let first = base_sample(1);
        let mut timeline = PresentationTimeline::new();
        timeline.snap(first.clone());
        assert_eq!(timeline.alpha(), 1.0);
        assert_eq!(timeline.visual_sample(), Some(first.clone()));

        let mut second = base_sample(2);
        second.characters.get_mut(&CharacterId(1)).unwrap().position = [148.0, 100.0, 10.0];
        timeline.commit_tick(first, second.clone());
        assert!(!timeline.is_snapped());
        timeline.set_active_alpha(50, 100);
        let mid = timeline.visual_sample().expect("mid sample");
        assert_eq!(
            mid.characters.get(&CharacterId(1)).unwrap().position[0],
            124.0
        );

        // Pause holds current at alpha=1 and resumes from the held sample.
        timeline.hold_current();
        assert_eq!(timeline.alpha(), 1.0);
        assert_eq!(timeline.visual_sample(), Some(second.clone()));
        timeline.set_active_alpha(50, 100);
        assert_eq!(timeline.visual_sample(), Some(second.clone()));

        // Global snap when the player dies.
        let mut dead = second.clone();
        dead.tick = 3;
        dead.characters.get_mut(&CharacterId(1)).unwrap().alive = false;
        timeline.commit_tick(second, dead.clone());
        assert!(timeline.is_snapped());
        assert_eq!(timeline.previous(), Some(&dead));
        assert_eq!(timeline.visual_sample(), Some(dead));
    }

    #[test]
    fn explicit_set_alpha_clears_snap_flags() {
        let first = base_sample(1);
        let mut timeline = PresentationTimeline::new();
        timeline.snap(first);
        assert!(timeline.is_snapped());
        timeline.set_alpha(0.25);
        assert_eq!(timeline.alpha(), 0.25);
        assert!(!timeline.is_snapped());
        assert!(!timeline.is_persistent_snap());
        timeline.snap_persistent(base_sample(2));
        timeline.set_alpha(1.0);
        assert!(!timeline.is_snapped());
        assert!(!timeline.is_persistent_snap());
    }

    #[test]
    fn persistent_game_over_snap_survives_tick_commit_until_released() {
        let first = base_sample(1);
        let mut timeline = PresentationTimeline::new();
        timeline.snap_persistent(first.clone());
        let mut second = base_sample(2);
        second.characters.get_mut(&CharacterId(1)).unwrap().position = [148.0, 100.0, 10.0];
        timeline.commit_tick(first, second.clone());
        assert!(timeline.is_snapped());
        assert!(timeline.is_persistent_snap());
        assert_eq!(timeline.visual_sample(), Some(second.clone()));
        timeline.clear_persistent_snap();
        let mut third = base_sample(3);
        third.characters.get_mut(&CharacterId(1)).unwrap().position = [196.0, 100.0, 10.0];
        timeline.commit_tick(second, third.clone());
        assert!(!timeline.is_snapped());
        timeline.set_active_alpha(50, 100);
        let mid = timeline.visual_sample().expect("mid after release");
        assert_eq!(
            mid.characters.get(&CharacterId(1)).unwrap().position[0],
            172.0
        );
    }

    #[test]
    fn snap_camera_updates_both_samples_immediately() {
        let first = base_sample(1);
        let mut second = base_sample(2);
        second.characters.get_mut(&CharacterId(1)).unwrap().position = [148.0, 100.0, 10.0];
        let mut timeline = PresentationTimeline::new();
        timeline.commit_tick(first, second);
        timeline.set_active_alpha(50, 100);
        let camera = Camera::new([5.0, 6.0, 7.0], [8.0, 9.0, 10.0]);
        timeline.snap_camera(camera, CameraSource::Follow, 2, 3);
        let sample = timeline.visual_sample().expect("visual");
        assert_eq!(sample.camera, camera);
        assert_eq!(sample.camera_cut_count, 2);
        // Character interpolation remains at the alpha midpoint.
        assert_eq!(
            sample.characters.get(&CharacterId(1)).unwrap().position[0],
            124.0
        );
    }

    #[test]
    fn timeline_does_not_mutate_snapshots() {
        let previous = base_sample(1);
        let current = base_sample(2);
        let previous_before = previous.clone();
        let current_before = current.clone();
        let mut timeline = PresentationTimeline::new();
        timeline.commit_tick(previous, current);
        let _ = timeline.visual_sample();
        assert_eq!(timeline.previous(), Some(&previous_before));
        assert_eq!(timeline.current(), Some(&current_before));
    }
}
