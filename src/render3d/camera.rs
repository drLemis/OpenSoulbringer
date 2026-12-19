//! Original camera model, screen mapping, and world-to-screen projection.
//!
//! Formulas match `docs/notes/render-parity.md` sections 1.1, 1.2, 1.3, and
//! 1.4 (`0x004dc540`, `0x004547d0`, `0x0067c920`, `0x0050f710`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::save::{CameraSection, MainSave, main_save_path};
use crate::world::WorldMap;
use crate::world::objects::CamSpot;

use super::Render3dError;

/// Fixed 640x480 reference canvas width.
pub const SCREEN_WIDTH: u32 = 640;
/// Fixed 640x480 reference canvas height.
pub const SCREEN_HEIGHT: u32 = 480;
/// Near clip on view depth `w` (`0x03688528 = 10.0`).
pub const NEAR_W: f32 = 10.0;
/// Depth scale applied to `w` (`0x03688460 = 1.526e-5`).
pub const Z_SCALE: f32 = 1.526e-5;
/// Default zoom factor (`_006b83f4 = 1.0` times `W = 640`).
pub const DEFAULT_BASE_ZOOM: f32 = 640.0;
/// Default X scale (`_006b83fc = 1.0` times 0.8).
pub const DEFAULT_SCALE_X: f32 = 0.8;
/// `z` value at the camera eye for the far plane used by the renderer clamp.
pub const FAR_Z_DEPTH: f32 = 65535.0;
/// Default level-camera vertical offset in world units (`2048.0`).
pub const DEFAULT_CAMERA_OFFSET: f32 = 2048.0;
/// Fade start distance from the camera target in world units (`13 * 256`).
pub const FADE_START: f32 = 3328.0;
/// Fade end distance from the camera target in world units (`15 * 256`).
pub const FADE_END: f32 = 3840.0;
/// Visible tile bound radius around the target tile (`0x006b8140 = 16`).
pub const VISIBLE_TILE_RADIUS: i32 = 16;

/// One original camera pose.
///
/// Coordinates use the map convention `(X, Y, Z)` where `X` and `Y` are the
/// horizontal map axes in world units (`256` per tile) and `Z` is height.
/// `target` is the point the camera looks at; `zoom` is the global positive
/// zoom (`640` at 640x480), which the projection negates internally as
/// `int_zoom = -zoom`.
/// `yaw` and `pitch` are player-controlled rotation angles in radians around
/// the target point. Yaw rotates horizontally (X-Z plane), pitch rotates
/// vertically. Both are zero in the original game camera.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub roll: f32,
    pub zoom: f32,
    /// Horizontal rotation around target (radians). Positive = counter-clockwise
    /// when viewed from above (rotates camera left).
    pub yaw: f32,
    /// Vertical rotation around target (radians). Positive = look down.
    pub pitch: f32,
}

impl Camera {
    /// Construct a camera with zero roll and the 640px default zoom.
    pub const fn new(eye: [f32; 3], target: [f32; 3]) -> Self {
        Self {
            eye,
            target,
            roll: 0.0,
            zoom: DEFAULT_BASE_ZOOM,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// Replace the roll angle in radians.
    pub const fn with_roll(mut self, roll: f32) -> Self {
        self.roll = roll;
        self
    }

    /// Replace the positive global zoom.
    pub const fn with_zoom(mut self, zoom: f32) -> Self {
        self.zoom = zoom;
        self
    }

    /// Replace the yaw angle in radians.
    pub const fn with_yaw(mut self, yaw: f32) -> Self {
        self.yaw = yaw;
        self
    }

    /// Replace the pitch angle in radians.
    pub const fn with_pitch(mut self, pitch: f32) -> Self {
        self.pitch = pitch;
        self
    }

    /// Apply yaw/pitch rotation to the camera eye around the target.
    ///
    /// Returns a new camera with the eye rotated by the stored yaw/pitch.
    /// The original camera's eye/target are used as the base pose.
    pub fn rotated(&self) -> Self {
        if self.yaw == 0.0 && self.pitch == 0.0 {
            return *self;
        }
        // Vector from target to eye.
        let dx = self.eye[0] - self.target[0];
        let dy = self.eye[1] - self.target[1];
        let dz = self.eye[2] - self.target[2];
        // Full 3D orbit radius around the target and horizontal distance.
        let radius = (dx * dx + dy * dy + dz * dz).sqrt().max(1.0);
        let hdist = (dx * dx + dy * dy).sqrt();
        // Current yaw and elevation angles of the base eye vector.
        let base_yaw = dy.atan2(dx);
        let base_pitch = dz.atan2(hdist);
        // New angles.
        let new_yaw = base_yaw + self.yaw;
        let new_pitch = (base_pitch + self.pitch).clamp(-1.5, 1.5);
        // New eye position on the same orbit radius around the target.
        let new_hdist = radius * new_pitch.cos();
        let new_dx = new_hdist * new_yaw.cos();
        let new_dy = new_hdist * new_yaw.sin();
        let new_dz = radius * new_pitch.sin();
        Self {
            eye: [
                self.target[0] + new_dx,
                self.target[1] + new_dy,
                self.target[2] + new_dz,
            ],
            target: self.target,
            roll: self.roll,
            zoom: self.zoom,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// Add to yaw (radians). Returns new camera with updated yaw.
    pub fn add_yaw(&self, delta: f32) -> Self {
        Self {
            yaw: self.yaw + delta,
            ..*self
        }
    }

    /// Add to pitch (radians). Returns new camera with updated pitch.
    pub fn add_pitch(&self, delta: f32) -> Self {
        Self {
            pitch: (self.pitch + delta).clamp(-1.5, 1.5),
            ..*self
        }
    }

    /// Build a camera from the 80-byte `CAM` section of `s_main.sav`.
    ///
    /// Triples 0/1 are the eye, triples 2/3 are the target, and the roll is the
    /// first little-endian `f32` of the 32-byte tail (`+0x30`).
    pub fn from_camera_section(section: &CameraSection) -> Self {
        let eye = section.triples[0];
        let target = section.triples[2];
        let roll = f32::from_le_bytes([
            section.tail[0],
            section.tail[1],
            section.tail[2],
            section.tail[3],
        ]);
        Self {
            eye,
            target,
            roll: if roll.is_finite() { roll } else { 0.0 },
            zoom: DEFAULT_BASE_ZOOM,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// True when all pose components are finite and zoom is positive.
    pub fn is_valid(&self) -> bool {
        self.eye.iter().all(|v| v.is_finite())
            && self.target.iter().all(|v| v.is_finite())
            && self.roll.is_finite()
            && self.zoom.is_finite()
            && self.zoom > 0.0
            && self.yaw.is_finite()
            && self.pitch.is_finite()
    }
}

/// Screen mapping computed by `0x004dc540`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenMapping {
    pub width: u32,
    pub height: u32,
    pub center_x: f32,
    pub center_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

impl ScreenMapping {
    /// 640x480 retail mapping: center `(267, 210)`, scale `(+0.8, -0.8)`.
    pub const fn reference() -> Self {
        Self {
            width: SCREEN_WIDTH,
            height: SCREEN_HEIGHT,
            center_x: 267.0,
            center_y: 210.0,
            scale_x: DEFAULT_SCALE_X,
            scale_y: -DEFAULT_SCALE_X,
        }
    }

    /// Compute the mapping for arbitrary output dimensions using the
    /// `0x004dc540` formulas:
    ///
    /// - `centerX = (W >> 1) - (W / 12)` (signed integer division)
    /// - `centerY = H/2 - H/16`
    /// - `zoom = W`
    /// - `scaleX = 0.8`
    /// - `scaleY = (4H/(3W)) * 0.8 * -1`
    pub fn for_size(width: u32, height: u32) -> Self {
        let w_i = width as i32;
        let center_x = ((w_i >> 1) - (w_i / 12)) as f32;
        let center_y = (height as f32 / 2.0) - (height as f32 / 16.0);
        let scale_y = if width == 0 {
            -DEFAULT_SCALE_X
        } else {
            (4.0 * height as f32 / (3.0 * width as f32)) * DEFAULT_SCALE_X * -1.0
        };
        Self {
            width,
            height,
            center_x,
            center_y,
            scale_x: DEFAULT_SCALE_X,
            scale_y,
        }
    }
}

/// One projected world point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedPoint {
    /// Screen X in output pixels.
    pub sx: f32,
    /// Screen Y in output pixels (`height - sy_up`).
    pub sy: f32,
    /// `sy_up` before the vertical screen flip, used by the original triangle
    /// winding test and by terrain vertex tables.
    pub sy_up: f32,
    /// View depth `w`; points with `w < NEAR_W` are clipped.
    pub w: f32,
    /// Original depth `z = w * 1.526e-5`.
    pub z: f32,
    /// Reciprocal homogeneous depth `1 / w`.
    pub rhw: f32,
}

/// Projection basis built once per camera from `0x0067c920`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    pub mapping: ScreenMapping,
    pub camera: Camera,
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub fwd: [f32; 3],
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub s: f32,
}

impl Projection {
    /// Build the view basis for `camera` and `mapping`.
    pub fn new(camera: Camera, mapping: ScreenMapping) -> Self {
        let [ex, ey, ez] = camera.eye;
        let [tx, ty, tz] = camera.target;
        let dx = tx - ex;
        let dy_ground = ty - ey;
        let dz = tz - ez;
        let hlen = dx.hypot(dy_ground).max(1.0);
        let len = (hlen * hlen + dz * dz).sqrt().max(1.0);
        let a = dx / hlen;
        let b = dy_ground / hlen;
        let c = hlen / len;
        let s = dz / len;
        // Rows over basis (X, Zheight, Y).
        let right = [b, 0.0, -a];
        let up = [-s * a, c, -b * s];
        let fwd = [a * c, s, b * c];
        Self {
            mapping,
            camera,
            right,
            up,
            fwd,
            a,
            b,
            c,
            s,
        }
    }

    /// Build from a camera with a mapping matching `width x height`.
    pub fn for_output(camera: Camera, width: u32, height: u32) -> Self {
        Self::new(camera, ScreenMapping::for_size(width, height))
    }

    /// Project one world point `(x, y, z_height)`.
    ///
    /// Returns `None` when the point is behind or inside the `w < 10` clip.
    pub fn project(&self, x: f32, y: f32, z_height: f32) -> Option<ProjectedPoint> {
        let [ex, ey, ez] = self.camera.eye;
        let bx = x - ex;
        let bz = z_height - ez;
        let by = y - ey;
        let v_right = self.right[0] * bx + self.right[1] * bz + self.right[2] * by;
        let v_up = self.up[0] * bx + self.up[1] * bz + self.up[2] * by;
        let w = self.fwd[0] * bx + self.fwd[1] * bz + self.fwd[2] * by;
        if !w.is_finite() || w < NEAR_W {
            return None;
        }
        let mut rx = self.mapping.scale_x * v_right;
        let mut ry = self.mapping.scale_y * v_up;
        if self.camera.roll != 0.0 {
            let (sin_r, cos_r) = self.camera.roll.sin_cos();
            let rolled_x = cos_r * rx - sin_r * ry;
            let rolled_y = sin_r * rx + cos_r * ry;
            rx = rolled_x;
            ry = rolled_y;
        }
        let int_zoom = -self.camera.zoom;
        let sx = self.mapping.center_x + rx * int_zoom / w;
        let sy_up = self.mapping.center_y + ry * int_zoom / w;
        Some(ProjectedPoint {
            sx,
            sy: self.mapping.height as f32 - sy_up,
            sy_up,
            w,
            z: w * Z_SCALE,
            rhw: 1.0 / w,
        })
    }

    /// Project a 3D point when it is visible and finite.
    pub fn project_checked(&self, point: [f32; 3]) -> Option<ProjectedPoint> {
        self.project(point[0], point[1], point[2])
    }

    /// Invert a screen pixel back to world coordinates on a horizontal plane
    /// `z_height`. Returns `None` for rays without a forward intersection or
    /// when the hit is behind the near clip.
    pub fn invert_on_height_plane(&self, sx: f32, sy: f32, z_height: f32) -> Option<[f32; 3]> {
        let rx = sx - self.mapping.center_x;
        // sy = (H - centerY) + ry * zoom / w.
        let sy_from_horizon = sy - (self.mapping.height as f32 - self.mapping.center_y);
        let zoom = self.camera.zoom;
        if zoom == 0.0 {
            return None;
        }
        // Scaled screen components divided by w: sx offset = -rx_s * zoom / w.
        let mut a = -rx / zoom;
        let mut b = sy_from_horizon / zoom;
        if self.camera.roll != 0.0 {
            let (sin_r, cos_r) = self.camera.roll.sin_cos();
            let unrolled_x = cos_r * a + sin_r * b;
            let unrolled_y = -sin_r * a + cos_r * b;
            a = unrolled_x;
            b = unrolled_y;
        }
        let vr_over_w = a / self.mapping.scale_x;
        let vu_over_w = b / self.mapping.scale_y;
        // Ray direction in world basis (X, Zheight, Y) for w = 1:
        // rm = vr_over_w * right + vu_over_w * up + fwd.
        // right/up/fwd are rows over (X, Zheight, Y), so the transposed
        // combination is component-wise over the three basis columns.
        let dir_x = vr_over_w * self.right[0] + vu_over_w * self.up[0] + self.fwd[0];
        let dir_z = vr_over_w * self.right[1] + vu_over_w * self.up[1] + self.fwd[1];
        let dir_y = vr_over_w * self.right[2] + vu_over_w * self.up[2] + self.fwd[2];
        if dir_z.abs() < 1e-9 {
            return None;
        }
        let w = (z_height - self.camera.eye[2]) / dir_z;
        if !w.is_finite() || w < NEAR_W {
            return None;
        }
        Some([
            self.camera.eye[0] + w * dir_x,
            self.camera.eye[1] + w * dir_y,
            z_height,
        ])
    }
}

/// Fitted camera eye for `captures/original/map-eriv.png` (Allis-hut view,
/// refined in wave 2 against terrain pages from `levels/eriv/bins.bin` plus
/// `hamrof.ob`/crate/barrel landmarks).
pub const CAPTURE_CAMERA_EYE: [f32; 3] = [12_103.55, 4_544.64, 1_483.12];
/// Fitted camera target for `captures/original/map-eriv.png`.
pub const CAPTURE_CAMERA_TARGET: [f32; 3] = [14_877.73, 4_526.06, 132.41];

/// Camera used by the reference capture comparison.
pub fn capture_camera() -> Camera {
    Camera::new(CAPTURE_CAMERA_EYE, CAPTURE_CAMERA_TARGET)
}

/// Compute the default new-level camera for `world` (`0x004547d0`).
///
/// The target is the center of the map at the interpolated center height and
/// the eye is `(0, +2048, +2048)` from the target. Roll is zero and zoom is
/// `640` for the 640x480 reference canvas.
pub fn default_camera(world: &WorldMap) -> Camera {
    let (width, height) = world.dimensions();
    let center_x = width as f32 * 128.0;
    let center_y = height as f32 * 128.0;
    let center_z = world
        .height_at(center_x as i32, center_y as i32)
        .map_or(0.0, |h| h as f32);
    let target = [center_x, center_y, center_z];
    let eye = [
        center_x,
        center_y + DEFAULT_CAMERA_OFFSET,
        center_z + DEFAULT_CAMERA_OFFSET,
    ];
    Camera::new(eye, target)
}

/// Build a camera from a `CAM` section (already parsed from `s_main.sav`).
pub fn camera_from_save(section: &CameraSection) -> Camera {
    Camera::from_camera_section(section)
}

/// Read `save/save<slot>/s_main.sav` under `data_root` and build its camera.
pub fn save_camera_from_slot(data_root: &Path, slot: i32) -> Result<Camera, Render3dError> {
    let path = main_save_path(data_root, slot);
    let save = MainSave::read(&path).map_err(|err| Render3dError::InvalidData {
        path: path.clone(),
        message: format!("cannot parse save camera: {err}"),
    })?;
    let camera = Camera::from_camera_section(&save.camera);
    if !camera.is_valid() {
        return Err(Render3dError::InvalidData {
            path,
            message: "save CAM payload contains non-finite or invalid values".to_owned(),
        });
    }
    Ok(camera)
}

/// Parse a `s_main.sav` file and build its camera.
pub fn save_camera_from_file(path: &Path) -> Result<Camera, Render3dError> {
    let bytes = fs::read(path).map_err(|err| Render3dError::Io {
        path: path.to_path_buf(),
        message: err.to_string(),
    })?;
    let save = crate::save::parse_main_save(&bytes).map_err(|err| Render3dError::InvalidData {
        path: path.to_path_buf(),
        message: format!("cannot parse save camera: {err}"),
    })?;
    Ok(Camera::from_camera_section(&save.camera))
}

/// Return all `cam.dat` presets for a level directory.
pub fn cam_dat_cameras(level_dir: &Path) -> Result<Vec<(CamSpot, Camera)>, Render3dError> {
    let text = crate::world::objects::TextData::load(level_dir).map_err(|err| {
        Render3dError::InvalidData {
            path: PathBuf::from(level_dir),
            message: format!("cannot load level text data: {err}"),
        }
    })?;
    Ok(text
        .cam
        .into_iter()
        .map(|spot| {
            let camera = Camera::new(
                [spot.x1 as f32, spot.y1 as f32, spot.z1 as f32],
                [spot.x2 as f32, spot.y2 as f32, spot.z2 as f32],
            );
            (spot, camera)
        })
        .collect())
}

/// Find one `cam.dat` preset by case-insensitive name.
pub fn cam_dat_camera(level_dir: &Path, name: &str) -> Result<Option<Camera>, Render3dError> {
    Ok(cam_dat_cameras(level_dir)?
        .into_iter()
        .find(|(spot, _)| spot.name.eq_ignore_ascii_case(name))
        .map(|(_, camera)| camera))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_mapping_matches_research_constants() {
        let mapping = ScreenMapping::reference();
        assert_eq!(mapping.center_x, 267.0);
        assert_eq!(mapping.center_y, 210.0);
        assert_eq!(mapping.scale_x, 0.8);
        assert_eq!(mapping.scale_y, -0.8);
        let computed = ScreenMapping::for_size(640, 480);
        assert_eq!(computed, mapping);
    }

    #[test]
    fn save_camera_projects_research_landmarks() {
        let camera = Camera::new([20102.0, 6512.0, 1340.0], [20102.0, 4464.0, 340.0]);
        let projection = Projection::new(camera, ScreenMapping::reference());
        let target = projection.project(20102.0, 4464.0, 340.0).expect("target");
        assert!((target.sx - 267.0).abs() < 0.01);
        assert!((target.sy - 270.0).abs() < 0.01);
        assert!((target.w - 2279.1).abs() < 0.2);

        let ground = projection.project(20102.0, 4464.0, 240.0).expect("ground");
        assert!((ground.sx - 267.0).abs() < 0.01);
        assert!((ground.sy - 289.81).abs() < 0.02);
        assert!((ground.w - 2322.98).abs() < 0.2);

        let start = projection.project(20070.0, 4432.0, 240.0).expect("start");
        assert!((start.sx - 260.03).abs() < 0.02);
        assert!((start.sy - 286.51).abs() < 0.02);
        assert!((start.w - 2351.73).abs() < 0.3);

        let jetty = projection.project(19200.0, 4352.0, 128.0).expect("jetty");
        assert!((jetty.sx - 80.24).abs() < 0.05);
        assert!((jetty.sy - 299.27).abs() < 0.05);
        assert!((jetty.w - 2472.76).abs() < 0.3);
    }

    #[test]
    fn near_clip_w_below_ten_is_rejected() {
        let camera = Camera::new([0.0, 0.0, 0.0], [0.0, -1.0, 0.0]);
        let projection = Projection::new(camera, ScreenMapping::reference());
        assert!(projection.project(0.0, -9.9, 0.0).is_none());
        assert!(projection.project(0.0, -10.0, 0.0).is_some());
        assert!(projection.project(0.0, 1.0, 0.0).is_none());
    }

    #[test]
    fn z_and_rhw_follow_depth_scale() {
        let camera = Camera::new([0.0, 100.0, 0.0], [0.0, 0.0, 0.0]);
        let projection = Projection::new(camera, ScreenMapping::reference());
        let point = projection.project(0.0, 0.0, 0.0).expect("point");
        assert!((point.w - 100.0).abs() < 1e-4);
        assert!((point.z - 100.0 * Z_SCALE).abs() < 1e-6);
        assert!((point.rhw - 0.01).abs() < 1e-6);
    }

    #[test]
    fn inverse_projection_round_trips_on_height_plane() {
        let camera = Camera::new([20102.0, 6512.0, 1340.0], [20102.0, 4464.0, 340.0]);
        let projection = Projection::new(camera, ScreenMapping::reference());
        let point = projection.project(20070.0, 4432.0, 240.0).expect("project");
        let back = projection
            .invert_on_height_plane(point.sx, point.sy, 240.0)
            .expect("invert");
        assert!((back[0] - 20070.0).abs() < 0.05);
        assert!((back[1] - 4432.0).abs() < 0.05);
        assert!((back[2] - 240.0).abs() < 0.001);
    }

    #[test]
    fn roll_rotates_scaled_screen_offset() {
        let base = Camera::new([0.0, 1000.0, 500.0], [0.0, 0.0, 0.0]);
        let projection0 = Projection::new(base, ScreenMapping::reference());
        let projection_roll = Projection::new(
            base.with_roll(std::f32::consts::FRAC_PI_2),
            ScreenMapping::reference(),
        );
        let p0 = projection0.project(0.0, 0.0, 0.0).expect("p0");
        let p1 = projection_roll.project(0.0, 0.0, 0.0).expect("p1");
        // Center stays centered under roll.
        assert!((p0.sx - p1.sx).abs() < 1e-3);
        assert!((p0.sy - p1.sy).abs() < 1e-3);
    }

    #[test]
    fn rotated_preserves_orbit_radius_and_rotates_eye() {
        let base = Camera::new([0.0, 2048.0, 2048.0], [0.0, 0.0, 0.0]);
        let radius = |camera: Camera| {
            let dx = camera.eye[0] - camera.target[0];
            let dy = camera.eye[1] - camera.target[1];
            let dz = camera.eye[2] - camera.target[2];
            (dx * dx + dy * dy + dz * dz).sqrt()
        };
        let base_radius = radius(base);

        let yawed = base.with_yaw(std::f32::consts::FRAC_PI_2).rotated();
        assert_eq!(yawed.yaw, 0.0);
        assert_eq!(yawed.pitch, 0.0);
        assert!((radius(yawed) - base_radius).abs() < 0.01);
        assert!((yawed.eye[0] + 2048.0).abs() < 0.1);
        assert!(yawed.eye[1].abs() < 0.1);
        assert!((yawed.eye[2] - 2048.0).abs() < 0.1);

        let pitched = base.with_pitch(0.5).rotated();
        assert!((radius(pitched) - base_radius).abs() < 0.01);
        assert!(pitched.eye[2] > base.eye[2]);
        // Projection built from a rotated camera keeps the target centered.
        let centered = Projection::new(
            base.with_yaw(0.75).with_pitch(0.2).rotated(),
            ScreenMapping::reference(),
        )
        .project(0.0, 0.0, 0.0)
        .expect("target");
        assert!((centered.sx - 267.0).abs() < 0.05);
        assert!((centered.sy - 270.0).abs() < 0.05);
    }

    #[test]
    fn camera_validation_rejects_non_finite_values() {
        let mut camera = Camera::new([0.0; 3], [1.0, 2.0, 3.0]);
        assert!(camera.is_valid());
        camera.eye[0] = f32::NAN;
        assert!(!camera.is_valid());
        camera = Camera::new([0.0; 3], [1.0, 2.0, 3.0]).with_zoom(-1.0);
        assert!(!camera.is_valid());
    }
}
