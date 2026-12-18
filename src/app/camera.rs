//! Camera arbiter for static replay modes, follow mode, script camera state,
//! and player camera controls.
//!
//! Explicit replay preferences (`save`, `default`, `capture`, and `auto`) are
//! static: the arbiter returns the selected pose unchanged so replay frames
//! stay byte-identical. `follow` resolves the live session camera state:
//!
//! - `NormalCam` (or no active script camera) uses the follow camera centered
//!   on the player.
//! - `CamCut` selects a `cam.dat` preset, a named character (including `P`),
//!   or a `spos.dat`/`tele.dat` point. Player/point cuts use the default
//!   follow geometry and apply the optional `CamCut` angle as yaw.
//! - `CamPan` interpolates from the previous pose to the target preset or
//!   point over the session camera move ticks, then commits the target.
//! - `CamCentre` shifts the camera target to the named character or point.
//! - `FreeCam` latches the current script pose and stops following the player.
//! - `CamNLock` follows the player with the locked yaw angle.
//!
//! Player controls add yaw/pitch offsets, front/behind placement, and a held
//! zoom on top of dynamic poses. Static capture modes ignore them.

use crate::render3d::{Camera, default_camera};
use crate::save::CameraSection;
use crate::session::{CameraMode, CameraState, GameSession};
use crate::world::WorldMap;

use super::terrain::{
    CameraDecision, CameraPreference, CameraSource, follow_camera_for_position,
    follow_camera_for_session, select_camera,
};

/// Zoom multiplier applied while the player holds `Z`.
pub const PLAYER_ZOOM_FACTOR: f32 = 1.35;
/// Default Numpad 4/6 spin step in radians.
pub const PLAYER_YAW_STEP: f32 = 0.15;
/// Neutral gamma value (no change).
pub const GAMMA_NEUTRAL: f32 = 1.0;
/// Smallest gamma value adjustable with F2.
pub const GAMMA_MIN: f32 = 0.6;
/// Largest gamma value adjustable with F3.
pub const GAMMA_MAX: f32 = 1.8;
/// Gamma step per F2/F3 press.
pub const GAMMA_STEP: f32 = 0.1;

/// Build `cam.dat` camera presets from the loaded level text data.
pub fn cam_presets_from_world(world: &WorldMap) -> Vec<(String, Camera)> {
    world
        .text()
        .cam
        .iter()
        .map(|spot| {
            let camera = Camera::new(
                [spot.x1 as f32, spot.y1 as f32, spot.z1 as f32],
                [spot.x2 as f32, spot.y2 as f32, spot.z2 as f32],
            );
            (spot.name.clone(), camera)
        })
        .collect()
}

/// True when the session camera state contains an active script override.
pub fn script_camera_active(camera: &CameraState) -> bool {
    camera.mode != CameraMode::Normal
        || camera.current_preset.is_some()
        || camera.target_preset.is_some()
        || camera.centre_target.is_some()
        || camera.moving
}

/// Linear camera interpolation for a script pan at fraction `t` in `0..=1`.
pub fn interpolate_camera(from: Camera, to: Camera, t: f32) -> Camera {
    let t = t.clamp(0.0, 1.0);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let lerp3 = |a: [f32; 3], b: [f32; 3]| [lerp(a[0], b[0]), lerp(a[1], b[1]), lerp(a[2], b[2])];
    Camera {
        eye: lerp3(from.eye, to.eye),
        target: lerp3(from.target, to.target),
        roll: lerp(from.roll, to.roll),
        zoom: lerp(from.zoom, to.zoom),
        yaw: lerp(from.yaw, to.yaw),
        pitch: lerp(from.pitch, to.pitch),
    }
}

/// Shift a camera pose so its target sits at `target`, preserving the
/// eye-target offset and orientation fields.
pub fn recenter_camera(camera: Camera, target: [f32; 3]) -> Camera {
    let [ex, ey, ez] = camera.eye;
    let [tx, ty, tz] = camera.target;
    Camera {
        eye: [
            target[0] + (ex - tx),
            target[1] + (ey - ty),
            target[2] + (ez - tz),
        ],
        target,
        ..camera
    }
}

/// Pure camera arbiter state.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraArbiter {
    preference: CameraPreference,
    static_decision: CameraDecision,
    base: Camera,
    presets: Vec<(String, Camera)>,
    yaw: f32,
    pitch: f32,
    zoomed: bool,
    pose: Camera,
    raw_pose: Camera,
    source: CameraSource,
    last_camera: CameraState,
    pan_start: Option<Camera>,
    pan_target: Option<Camera>,
    pan_total_ticks: u32,
    script_hold: Option<Camera>,
}

impl CameraArbiter {
    /// Create an arbiter for `preference`, `save_camera`, and the world's
    /// `cam.dat` presets. Call [`Self::resolve`] before using the pose when
    /// the preference is `follow` and the session player has moved.
    pub fn new(
        world: &WorldMap,
        save_camera: Option<&CameraSection>,
        preference: CameraPreference,
        presets: Vec<(String, Camera)>,
    ) -> Self {
        let static_decision = select_camera(world, save_camera, preference);
        let base = default_camera(world);
        let initial = static_decision.camera;
        Self {
            preference,
            static_decision,
            base,
            presets,
            yaw: 0.0,
            pitch: 0.0,
            zoomed: false,
            pose: initial,
            raw_pose: initial,
            source: static_decision.source,
            last_camera: CameraState::default(),
            pan_start: None,
            pan_target: None,
            pan_total_ticks: 0,
            script_hold: None,
        }
    }

    /// True when this arbiter is in dynamic follow mode (script camera and
    /// player controls can change the pose).
    pub fn is_dynamic(&self) -> bool {
        self.preference == CameraPreference::Follow
    }

    /// Active preference.
    pub fn preference(&self) -> CameraPreference {
        self.preference
    }

    /// Current resolved decision.
    pub fn decision(&self) -> CameraDecision {
        CameraDecision {
            camera: self.pose,
            source: self.source,
        }
    }

    /// Current camera yaw offset applied to dynamic poses.
    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    /// Current camera pitch offset applied to dynamic poses.
    pub fn pitch(&self) -> f32 {
        self.pitch
    }

    /// True while `Z` zoom is held.
    pub fn zoomed(&self) -> bool {
        self.zoomed
    }

    /// Add to the player yaw offset (radians). Static modes ignore it.
    pub fn add_yaw(&mut self, delta: f32) {
        if delta.is_finite() {
            self.yaw += delta;
        }
    }

    /// Add to the player pitch offset (radians), clamped to `-1.5..=1.5`.
    pub fn add_pitch(&mut self, delta: f32) {
        if delta.is_finite() {
            self.pitch = (self.pitch + delta).clamp(-1.5, 1.5);
        }
    }

    /// Place the camera in front of a character facing `facing` radians.
    pub fn set_camera_front(&mut self, facing: f32) {
        if !facing.is_finite() {
            return;
        }
        self.yaw = normalize_angle(facing - std::f32::consts::FRAC_PI_2);
        self.pitch = 0.0;
    }

    /// Place the camera behind a character facing `facing` radians.
    pub fn set_camera_behind(&mut self, facing: f32) {
        if !facing.is_finite() {
            return;
        }
        self.yaw = normalize_angle(facing + std::f32::consts::FRAC_PI_2);
        self.pitch = 0.0;
    }

    /// Hold or release the player zoom control (`Z`).
    pub fn set_zoom_held(&mut self, held: bool) {
        self.zoomed = held;
    }

    /// Return the zoom to normal distance (player movement / release).
    pub fn clear_zoom(&mut self) {
        self.zoomed = false;
    }

    /// Reset player camera controls to their neutral values.
    pub fn reset_controls(&mut self) {
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.zoomed = false;
    }

    /// Resolve the current session camera state into a render camera pose.
    pub fn resolve(&mut self, world: &WorldMap, session: &GameSession) -> CameraDecision {
        if !self.is_dynamic() {
            self.pose = self.static_decision.camera;
            self.raw_pose = self.static_decision.camera;
            self.source = self.static_decision.source;
            return self.decision();
        }
        let cam = session.presentation().camera.clone();
        let (raw, source) = self.resolve_dynamic(world, session, &cam);
        self.raw_pose = raw;
        self.pose = self.apply_controls(raw);
        self.source = source;
        self.last_camera = cam;
        self.decision()
    }

    fn resolve_dynamic(
        &mut self,
        world: &WorldMap,
        session: &GameSession,
        cam: &CameraState,
    ) -> (Camera, CameraSource) {
        if !script_camera_active(cam) {
            self.pan_start = None;
            self.pan_target = None;
            self.pan_total_ticks = 0;
            self.script_hold = None;
            let camera = follow_camera_for_session(self.base, world, session);
            return (camera, CameraSource::Follow);
        }

        let pan_started = cam.pan_count != self.last_camera.pan_count
            || (cam.moving && self.pan_target.is_none());
        if pan_started {
            let start = self.raw_pose;
            let target = cam
                .target_preset
                .as_deref()
                .and_then(|name| self.resolve_target_camera(name, world, session, Some(cam)))
                .unwrap_or(start);
            self.pan_start = Some(start);
            self.pan_target = Some(target);
            self.pan_total_ticks = cam.move_total_ticks.max(cam.move_remaining_ticks).max(1);
        }

        if cam.moving {
            let start = self.pan_start.unwrap_or(self.raw_pose);
            let target = self.pan_target.unwrap_or(start);
            let total = self.pan_total_ticks.max(1);
            let remaining = cam.move_remaining_ticks.min(total);
            let elapsed = total.saturating_sub(remaining);
            let t = elapsed as f32 / total as f32;
            return (interpolate_camera(start, target, t), CameraSource::Script);
        }

        self.pan_start = None;
        self.pan_target = None;
        self.pan_total_ticks = 0;

        let raw = if let Some(name) = cam.current_preset.as_deref() {
            let mut base = self
                .resolve_target_camera(name, world, session, Some(cam))
                .unwrap_or(self.raw_pose);
            if cam.mode == CameraMode::Locked
                && self
                    .presets
                    .iter()
                    .any(|(preset_name, _)| preset_name.eq_ignore_ascii_case(name.trim()))
            {
                if let Some(angle) = cam.lock_angle {
                    base = base.with_yaw((angle as f32).to_radians());
                }
            }
            if let Some(centre) = cam.centre_target.as_deref() {
                if let Some(position) = self.resolve_target_position(centre, world, session) {
                    recenter_camera(base, position)
                } else {
                    base
                }
            } else {
                base
            }
        } else if cam.mode == CameraMode::Free {
            if self.last_camera.mode != CameraMode::Free || self.script_hold.is_none() {
                self.script_hold = Some(self.raw_pose);
            }
            self.script_hold.unwrap_or(self.raw_pose)
        } else if cam.mode == CameraMode::Locked {
            let mut base = follow_camera_for_session(self.base, world, session);
            if let Some(angle) = cam.lock_angle {
                base = base.with_yaw((angle as f32).to_radians());
            }
            if let Some(centre) = cam.centre_target.as_deref() {
                if let Some(position) = self.resolve_target_position(centre, world, session) {
                    base = recenter_camera(base, position);
                }
            }
            base
        } else if let Some(centre) = cam.centre_target.as_deref() {
            if let Some(position) = self.resolve_target_position(centre, world, session) {
                recenter_camera(self.raw_pose, position)
            } else {
                self.raw_pose
            }
        } else {
            self.raw_pose
        };

        self.script_hold = if cam.current_preset.is_none() && cam.mode == CameraMode::Free {
            Some(raw)
        } else {
            None
        };
        (raw, CameraSource::Script)
    }

    fn apply_controls(&self, mut camera: Camera) -> Camera {
        camera.yaw += self.yaw;
        camera.pitch = (camera.pitch + self.pitch).clamp(-1.5, 1.5);
        if self.zoomed {
            camera.zoom = (camera.zoom * PLAYER_ZOOM_FACTOR).max(1.0);
        }
        camera
    }

    fn resolve_target_camera(
        &self,
        name: &str,
        world: &WorldMap,
        session: &GameSession,
        cam: Option<&CameraState>,
    ) -> Option<Camera> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        if let Some((_, preset)) = self
            .presets
            .iter()
            .find(|(preset_name, _)| preset_name.eq_ignore_ascii_case(name))
        {
            return Some(*preset);
        }
        let position = self.resolve_target_position(name, world, session)?;
        let mut camera = follow_camera_for_position(self.base, world, position);
        if let Some(angle) = cam.and_then(|camera| camera.lock_angle) {
            camera = camera.with_yaw((angle as f32).to_radians());
        }
        Some(camera)
    }

    fn resolve_target_position(
        &self,
        name: &str,
        world: &WorldMap,
        session: &GameSession,
    ) -> Option<[f32; 3]> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        if let Some(character) = session.entities().find_character_by_name(name) {
            let x = f32::from(character.position.x);
            let y = f32::from(character.position.y);
            let z = world
                .height_at(
                    i32::from(character.position.x),
                    i32::from(character.position.y),
                )
                .map(|height| height as f32)
                .unwrap_or(character.position.z as f32);
            return Some([x, y, z]);
        }
        for point in world.text().spos.iter().chain(world.text().tele.iter()) {
            if point.id.eq_ignore_ascii_case(name) {
                let x = point
                    .x
                    .saturating_add(i32::from(point.size_a) / 2)
                    .clamp(0, i32::from(u16::MAX));
                let y = point
                    .y
                    .saturating_add(i32::from(point.size_b) / 2)
                    .clamp(0, i32::from(u16::MAX));
                let z = world.height_at(x, y).unwrap_or(0) as f32;
                return Some([x as f32, y as f32, z]);
            }
        }
        None
    }
}

fn normalize_angle(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let mut value = angle % TAU;
    if value > PI {
        value -= TAU;
    } else if value < -PI {
        value += TAU;
    }
    value
}

/// Player-facing `F2`/`F3` gamma adjustment state. The window presenter
/// applies the value to the presented surface; headless replay ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GammaControl {
    steps: i32,
}

impl GammaControl {
    /// Neutral gamma (`1.0`).
    pub const fn new() -> Self {
        Self { steps: 10 }
    }

    /// Current gamma value.
    pub fn value(self) -> f32 {
        self.steps as f32 * GAMMA_STEP
    }

    /// Adjust gamma by `delta_steps` (`+1` brighter with F3, `-1` darker with
    /// F2) within `GAMMA_MIN..=GAMMA_MAX`. Returns the new value.
    pub fn adjust(&mut self, delta_steps: i32) -> f32 {
        let min_steps = (GAMMA_MIN / GAMMA_STEP).round() as i32;
        let max_steps = (GAMMA_MAX / GAMMA_STEP).round() as i32;
        self.steps = (self.steps + delta_steps).clamp(min_steps, max_steps);
        self.value()
    }

    /// Short status label for the in-game status line.
    pub fn label(self) -> String {
        format!("Gamma {:.1}", self.value())
    }
}

impl Default for GammaControl {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_control_steps_and_clamps() {
        let mut gamma = GammaControl::new();
        assert!((gamma.value() - GAMMA_NEUTRAL).abs() < 1e-6);
        assert!((gamma.adjust(1) - 1.1).abs() < 1e-5);
        assert!((gamma.adjust(-1) - 1.0).abs() < 1e-5);
        for _ in 0..100 {
            gamma.adjust(-1);
        }
        assert!((gamma.value() - GAMMA_MIN).abs() < 1e-5);
        for _ in 0..100 {
            gamma.adjust(1);
        }
        assert!((gamma.value() - GAMMA_MAX).abs() < 1e-5);
        assert_eq!(gamma.label(), "Gamma 1.8");
    }

    #[test]
    fn interpolation_hits_both_endpoints() {
        let from = Camera::new([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let to = Camera::new([10.0, 20.0, 30.0], [40.0, 50.0, 60.0]).with_zoom(1280.0);
        assert_eq!(interpolate_camera(from, to, 0.0), from);
        assert_eq!(interpolate_camera(from, to, 1.0), to);
        let mid = interpolate_camera(from, to, 0.5);
        assert_eq!(mid.eye, [5.0, 10.0, 15.0]);
        assert_eq!(mid.target, [20.5, 25.5, 30.5]);
        assert_eq!(mid.zoom, 960.0);
    }
}
