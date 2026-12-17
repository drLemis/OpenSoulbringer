//! Collision filtering masks, broad-phase AABBs, narrow-phase shapes, and
//! callback dispatch matching `FUN_10018de0` / `FUN_1001a6a0` from the
//! `ghidra/notes/gameplay-gaps.md` section 2.5.2 research.
//!
//! Confirmed original behavior modeled here:
//! - Four bounding extents at moving-object `+0x34..+0x40` form the
//!   broad-phase AABB; `+0x50` is the exact narrow-phase overlap test.
//! - Collision filters read flags at `+0x58` and owner/group at `+0x2c`:
//!   skip same owner/group (`other+0x2c == self+0x2c` when nonzero), skip on
//!   `other & 0x800`, `self & 0xb00`, `other & 0x300`, and the symmetric
//!   `(flags & 0x41) == 0x41` with the other side `0x80` pair.
//! - Primary shape dispatch reaches stub `+0x150` or live contact callback
//!   `+0x198` (base 30, weights `0.1/0.1/0.8`); secondary shape dispatch
//!   reaches stub `+0x19c` or `+0x1a0`.
//!
//! The exact per-class narrow-phase math (`+0x50`) and the condition that
//! selects the stub versus live callback are still open; [`CollisionShape`]
//! provides axis-aligned box and circle narrow-phase tests and
//! [`CollisionProxy::live_contact`] models the primary/secondary live slot.

use super::geometry::WorldPoint;

/// `other flags & 0x800`: skip collision.
pub const COLLISION_FLAG_OTHER_SKIP_800: u32 = 0x800;
/// `self flags & 0xb00`: skip collision.
pub const COLLISION_FLAG_SELF_SKIP_MASK: u32 = 0xB00;
/// `other flags & 0x300`: skip collision.
pub const COLLISION_FLAG_OTHER_SKIP_300: u32 = 0x300;
/// Low-byte pair mask `0x41` used with the `0x80` blocker bit.
pub const COLLISION_FLAG_LOW_PAIR_MASK: u32 = 0x41;
/// `0x80` blocker bit paired with a `0x41` low-byte match on the other proxy.
pub const COLLISION_FLAG_BLOCKER_80: u32 = 0x80;
/// `0x10` facing/turn limiter bit (`1001ba00`), not a collision filter.
pub const COLLISION_FLAG_FACING_LIMITER: u32 = 0x10;
/// `0x41` low-byte pair value that skips collision when the other side has
/// bit `0x80`.
pub const COLLISION_FLAG_LOW_PAIR_VALUE: u32 = 0x41;
/// Bit cleared on moving objects attached to a cell during the `AI+0x2c`
/// special-cell pass (`FUN_10003f20`: `flags &= ~0x2000`).
pub const COLLISION_FLAG_SPECIAL_CELL_CLEAR: u32 = 0x2000;

/// Four bounding extents (`+0x34..+0x40`) used as the broad-phase AABB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundingExtents {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl BoundingExtents {
    /// Construct extents, ordering the corners.
    pub fn from_corners(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x: min_x.min(max_x),
            min_y: min_y.min(max_y),
            max_x: min_x.max(max_x),
            max_y: min_y.max(max_y),
        }
    }

    /// Box centered on `center` with half extents `(half_width, half_height)`.
    pub fn from_center(center: WorldPoint, half_width: f32, half_height: f32) -> Self {
        let hw = half_width.abs();
        let hh = half_height.abs();
        Self {
            min_x: center.x - hw,
            min_y: center.y - hh,
            max_x: center.x + hw,
            max_y: center.y + hh,
        }
    }

    /// Inclusive broad-phase AABB overlap test.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_y <= other.max_y
            && self.max_y >= other.min_y
    }

    /// Cell coordinates (`>> 6` in the original collision hash) for the
    /// lower-left and upper-right corners.
    pub fn cell_bounds(&self) -> (i32, i32, i32, i32) {
        (
            (self.min_x / 64.0).floor() as i32,
            (self.min_y / 64.0).floor() as i32,
            (self.max_x / 64.0).floor() as i32,
            (self.max_y / 64.0).floor() as i32,
        )
    }
}

/// Narrow-phase collision shape (`+0x50` virtual overlap test).
///
/// Per-class original implementations are open; box and circle cover the
/// actor/projectile shapes used by the collision tests and hooks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CollisionShape {
    /// Axis-aligned box using the proxy's bounding extents.
    Aabb,
    /// Circle centered at [`CollisionProxy::position`].
    Circle { radius: f32 },
}

/// Collision proxy corresponding to a moving object.
#[derive(Debug, Clone, PartialEq)]
pub struct CollisionProxy {
    /// Unique moving-object identity (`other == self` check).
    pub id: u32,
    /// Owner/character index (`+0x2c` group/owner; zero means no owner).
    pub owner: u32,
    /// Group/owner field at `+0x2c`; nonzero equal values skip collision.
    pub group: u32,
    /// Proxy center in world units.
    pub position: WorldPoint,
    /// Bounding extents `+0x34..+0x40`.
    pub extents: BoundingExtents,
    /// Narrow-phase shape.
    pub shape: CollisionShape,
    /// Moving-object flags at `+0x58`.
    pub flags: u32,
    /// True when this is the primary shape (`param_1[1] != 0`).
    pub primary: bool,
    /// When true, the live contact callback is installed (`+0x198` for
    /// primary, stubs otherwise). The original selection condition is open.
    pub live_contact: bool,
}

impl CollisionProxy {
    /// Construct an AABB proxy centered on `position`.
    pub fn aabb(
        id: u32,
        owner: u32,
        group: u32,
        position: WorldPoint,
        half_width: f32,
        half_height: f32,
        flags: u32,
    ) -> Self {
        Self {
            id,
            owner,
            group,
            position,
            extents: BoundingExtents::from_center(position, half_width, half_height),
            shape: CollisionShape::Aabb,
            flags,
            primary: true,
            live_contact: true,
        }
    }

    /// Construct a circle proxy.
    pub fn circle(
        id: u32,
        owner: u32,
        group: u32,
        position: WorldPoint,
        radius: f32,
        flags: u32,
    ) -> Self {
        let radius = radius.abs();
        Self {
            id,
            owner,
            group,
            position,
            extents: BoundingExtents::from_center(position, radius, radius),
            shape: CollisionShape::Circle { radius },
            flags,
            primary: true,
            live_contact: true,
        }
    }

    /// Set the primary/secondary shape bit.
    pub fn with_primary(mut self, primary: bool) -> Self {
        self.primary = primary;
        self
    }

    /// Set whether the live contact callback is installed.
    pub fn with_live_contact(mut self, live: bool) -> Self {
        self.live_contact = live;
        self
    }

    /// True when broad-phase AABB and narrow-phase shape overlap.
    pub fn geometry_overlaps(&self, other: &Self) -> bool {
        if !self.extents.overlaps(&other.extents) {
            return false;
        }
        match (self.shape, other.shape) {
            (CollisionShape::Aabb, CollisionShape::Aabb) => self.extents.overlaps(&other.extents),
            (CollisionShape::Circle { radius: ra }, CollisionShape::Circle { radius: rb }) => {
                let distance_sq = self.position.distance_sq(other.position);
                distance_sq <= (ra + rb) * (ra + rb)
            }
            (CollisionShape::Circle { radius: _ }, CollisionShape::Aabb)
            | (CollisionShape::Aabb, CollisionShape::Circle { radius: _ }) => {
                let (circle, aabb) = if matches!(self.shape, CollisionShape::Circle { .. }) {
                    (self, other)
                } else {
                    (other, self)
                };
                let radius = match circle.shape {
                    CollisionShape::Circle { radius } => radius,
                    CollisionShape::Aabb => 0.0,
                };
                let closest_x = circle
                    .position
                    .x
                    .clamp(aabb.extents.min_x, aabb.extents.max_x);
                let closest_y = circle
                    .position
                    .y
                    .clamp(aabb.extents.min_y, aabb.extents.max_y);
                let dx = circle.position.x - closest_x;
                let dy = circle.position.y - closest_y;
                dx * dx + dy * dy <= radius * radius
            }
        }
    }

    /// True when the two proxies pass collision filtering and overlap.
    pub fn collides_with(&self, other: &Self) -> bool {
        collision_filters_allow(self, other) && self.geometry_overlaps(other)
    }
}

/// Collision filter test from the confirmed moving-object mask rules.
///
/// Returns false when the pair must be skipped, true when collision proceeds
/// to the narrow-phase overlap test.
pub fn collision_filters_allow(a: &CollisionProxy, b: &CollisionProxy) -> bool {
    if a.id == b.id {
        return false;
    }
    if a.group != 0 && a.group == b.group {
        return false;
    }
    if b.flags & COLLISION_FLAG_OTHER_SKIP_800 != 0
        || a.flags & COLLISION_FLAG_SELF_SKIP_MASK != 0
        || b.flags & COLLISION_FLAG_OTHER_SKIP_300 != 0
    {
        return false;
    }
    let a_low_pair =
        (a.flags & 0xFF) & COLLISION_FLAG_LOW_PAIR_MASK == COLLISION_FLAG_LOW_PAIR_VALUE;
    let b_low_pair =
        (b.flags & 0xFF) & COLLISION_FLAG_LOW_PAIR_MASK == COLLISION_FLAG_LOW_PAIR_VALUE;
    if b_low_pair && (a.flags & COLLISION_FLAG_BLOCKER_80 != 0) {
        return false;
    }
    if a_low_pair && (b.flags & COLLISION_FLAG_BLOCKER_80 != 0) {
        return false;
    }
    true
}

/// Resolved contact callback slot from `FUN_10018de0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CollisionContactCallback {
    /// Primary shape, live contact callback `0x005344b0` (`+0x198`, base 30).
    PrimaryContact198,
    /// Primary shape, stub callback `+0x150`.
    PrimaryStub150,
    /// Secondary shape, stub callback `+0x19c`.
    SecondaryStub19C,
    /// Secondary shape, stub callback `+0x1a0`.
    SecondaryStub1A0,
}

/// Run filtering, broad-phase, narrow-phase, and callback slot selection for
/// one pair of proxies. Returns `None` when no collision is reported.
pub fn dispatch_collision(
    self_proxy: &CollisionProxy,
    other_proxy: &CollisionProxy,
) -> Option<CollisionContactCallback> {
    if !self_proxy.collides_with(other_proxy) {
        return None;
    }
    if self_proxy.primary {
        if self_proxy.live_contact {
            Some(CollisionContactCallback::PrimaryContact198)
        } else {
            Some(CollisionContactCallback::PrimaryStub150)
        }
    } else if self_proxy.live_contact {
        // No live secondary callback exists in this build; both secondary
        // slots are stubs.
        Some(CollisionContactCallback::SecondaryStub19C)
    } else {
        Some(CollisionContactCallback::SecondaryStub1A0)
    }
}

/// True when the proxy has the facing/turn limiter bit `0x10` (`1001ba00`).
pub const fn has_facing_limiter(flags: u32) -> bool {
    flags & COLLISION_FLAG_FACING_LIMITER != 0
}

/// Apply the `FUN_10003f20` special-cell pass (`invis != 0`, `hcoll != 0`, or
/// slope threshold `< 350`) to one moving object's `+0x58` flags: clear bit
/// `0x2000`.
pub const fn clear_special_cell_flag(flags: u32) -> u32 {
    flags & !COLLISION_FLAG_SPECIAL_CELL_CLEAR
}

/// Segment versus axis-aligned bounding box (slab test).
pub fn segment_intersects_extents(
    from: WorldPoint,
    to: WorldPoint,
    extents: &BoundingExtents,
) -> bool {
    if !from.is_finite() || !to.is_finite() {
        return false;
    }
    let mut t_min = 0.0f32;
    let mut t_max = 1.0f32;
    let axes = [
        (from.x, to.x - from.x, extents.min_x, extents.max_x),
        (from.y, to.y - from.y, extents.min_y, extents.max_y),
    ];
    for (origin, delta, min, max) in axes {
        if delta.abs() <= f32::EPSILON {
            if origin < min || origin > max {
                return false;
            }
            continue;
        }
        let mut t1 = (min - origin) / delta;
        let mut t2 = (max - origin) / delta;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        t_min = t_min.max(t1);
        t_max = t_max.min(t2);
        if t_min > t_max {
            return false;
        }
    }
    true
}

fn point_segment_distance_sq(point: WorldPoint, from: WorldPoint, to: WorldPoint) -> f32 {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON {
        return point.distance_sq(from);
    }
    let t = (((point.x - from.x) * dx + (point.y - from.y) * dy) / len_sq).clamp(0.0, 1.0);
    let closest = WorldPoint::new(from.x + dx * t, from.y + dy * t);
    point.distance_sq(closest)
}

/// True when a segment intersects the proxy's narrow-phase shape (`+0x50`).
pub fn segment_intersects_proxy(from: WorldPoint, to: WorldPoint, proxy: &CollisionProxy) -> bool {
    if !segment_intersects_extents(from, to, &proxy.extents) {
        return false;
    }
    match proxy.shape {
        CollisionShape::Aabb => segment_intersects_extents(from, to, &proxy.extents),
        CollisionShape::Circle { radius } => {
            point_segment_distance_sq(proxy.position, from, to) <= radius * radius
        }
    }
}

/// Direct-segment query modelled on `FUN_1001b1b0`:
///
/// - `FUN_1001ba90` filter rules are the same masks/groups implemented by
///   [`collision_filters_allow`].
/// - `FUN_1001bb10` broad-phase AABB then narrow-phase `+0x50` is modelled by
///   [`segment_intersects_proxy`].
///
/// Returns the first blocking candidate id in slice order. The original walks
/// a spatial-hash cell list; a caller with a spatial index supplies candidates
/// in its own deterministic order.
pub fn direct_segment_hit(
    from: WorldPoint,
    to: WorldPoint,
    self_proxy: &CollisionProxy,
    candidates: &[CollisionProxy],
) -> Option<u32> {
    for candidate in candidates {
        if !collision_filters_allow(self_proxy, candidate) {
            continue;
        }
        if segment_intersects_proxy(from, to, candidate) {
            return Some(candidate.id);
        }
    }
    None
}
