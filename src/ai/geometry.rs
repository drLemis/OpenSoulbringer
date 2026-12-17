//! Small world-space geometry types shared by the AI module.
//!
//! World coordinates are the raw integer units used by the original game:
//! one cell is `256 x 256` units, `cell_x = floor(x / 256)`. The AI keeps
//! positions as `f32` because controller speed integration mixes fractional
//! units per tick.

use std::ops::{Add, AddAssign, Div, Mul, Sub, SubAssign};

/// World units per map cell (`256`, matching `X >> 8`).
pub const WORLD_UNITS_PER_CELL: f32 = 256.0;
/// Integer form of [`WORLD_UNITS_PER_CELL`].
pub const WORLD_UNITS_PER_CELL_I32: i32 = 256;

/// Planar world position or vector in raw world units.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorldPoint {
    pub x: f32,
    pub y: f32,
}

/// Alias for callers that use the shorter vector name.
pub type Vec2 = WorldPoint;
/// Alias used for actor velocity fields.
pub type Velocity = WorldPoint;

impl WorldPoint {
    /// Origin `(0, 0)`.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    #[inline]
    pub fn from_cell(x: u32, y: u32) -> Self {
        Self::new(
            x as f32 * WORLD_UNITS_PER_CELL,
            y as f32 * WORLD_UNITS_PER_CELL,
        )
    }

    #[inline]
    pub fn distance_sq(self, other: Self) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }

    #[inline]
    pub fn distance(self, other: Self) -> f32 {
        self.distance_sq(other).sqrt()
    }

    #[inline]
    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    #[inline]
    pub fn length(self) -> f32 {
        self.length_sq().sqrt()
    }

    #[inline]
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    /// Raw floating cell coordinate (`floor(x / 256)`, `floor(y / 256)`).
    ///
    /// Returns `None` when the point is not finite.
    #[inline]
    pub fn cell_f64(self) -> Option<(f64, f64)> {
        if !self.is_finite() {
            return None;
        }
        let x = (self.x as f64 / WORLD_UNITS_PER_CELL as f64).floor();
        let y = (self.y as f64 / WORLD_UNITS_PER_CELL as f64).floor();
        Some((x, y))
    }

    /// Cell coordinate when the point is finite and lies in non-negative
    /// cells that fit in `u32`.
    #[inline]
    pub fn to_cell(self) -> Option<GridCoord> {
        let (x, y) = self.cell_f64()?;
        if x < 0.0 || y < 0.0 || x > u32::MAX as f64 || y > u32::MAX as f64 {
            return None;
        }
        Some(GridCoord {
            x: x as u32,
            y: y as u32,
        })
    }
}

impl Add for WorldPoint {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for WorldPoint {
    #[inline]
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for WorldPoint {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl SubAssign for WorldPoint {
    #[inline]
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Mul<f32> for WorldPoint {
    type Output = Self;
    #[inline]
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

impl Div<f32> for WorldPoint {
    type Output = Self;
    #[inline]
    fn div(self, rhs: f32) -> Self {
        Self::new(self.x / rhs, self.y / rhs)
    }
}

/// Integer map cell coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct GridCoord {
    pub x: u32,
    pub y: u32,
}

impl GridCoord {
    #[inline]
    pub const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }

    /// World position at the center of this cell.
    #[inline]
    pub fn center_world(self) -> WorldPoint {
        WorldPoint::new(
            (self.x as f32 + 0.5) * WORLD_UNITS_PER_CELL,
            (self.y as f32 + 0.5) * WORLD_UNITS_PER_CELL,
        )
    }
}

/// Axis-aligned world-space rectangle used for wander limits and areas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldRect {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl WorldRect {
    /// Construct a rectangle, ordering the corners.
    pub fn from_corners(a: WorldPoint, b: WorldPoint) -> Self {
        Self {
            min_x: a.x.min(b.x),
            min_y: a.y.min(b.y),
            max_x: a.x.max(b.x),
            max_y: a.y.max(b.y),
        }
    }

    /// Rectangle centered on `center` with half extents `(half_width, half_height)`.
    pub fn centered(center: WorldPoint, half_width: f32, half_height: f32) -> Self {
        let hw = half_width.abs();
        let hh = half_height.abs();
        Self {
            min_x: center.x - hw,
            min_y: center.y - hh,
            max_x: center.x + hw,
            max_y: center.y + hh,
        }
    }

    #[inline]
    pub fn contains(&self, point: WorldPoint) -> bool {
        point.x >= self.min_x
            && point.x <= self.max_x
            && point.y >= self.min_y
            && point.y <= self.max_y
    }

    #[inline]
    pub fn center(&self) -> WorldPoint {
        WorldPoint::new(
            (self.min_x + self.max_x) * 0.5,
            (self.min_y + self.max_y) * 0.5,
        )
    }
}

/// Normalize an angle in radians to `[-PI, PI)`.
pub fn normalize_angle(radians: f32) -> f32 {
    if !radians.is_finite() {
        return 0.0;
    }
    let tau = std::f32::consts::TAU;
    let mut angle = (radians + std::f32::consts::PI) % tau;
    if angle < 0.0 {
        angle += tau;
    }
    angle - std::f32::consts::PI
}

/// Facing angle from `from` to `to`, normalized to `[-PI, PI)`.
pub fn angle_to(from: WorldPoint, to: WorldPoint) -> f32 {
    normalize_angle((to.y - from.y).atan2(to.x - from.x))
}
