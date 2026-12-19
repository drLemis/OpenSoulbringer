//! Shared world-space attack geometry and line-of-sight rules.
//!
//! Player and AI attacks both route through these helpers so range, arc, and
//! blocker checks agree. The hit reach is [`MELEE_ATTACK_REACH`] (`70.0` world
//! units), matching `AiConfig::attack_range = 70.0` and the session AI attack
//! bridge range check. The verified `1200.0` wrapper field
//! ([`crate::combat::ATTACK_WRAPPER_ATTACK_DISTANCE`]) is the outer
//! cooldown/approach wrapper distance from `FUN_1002b550` (destroy the inner
//! controller when actor distance `< 1200`), not melee hit reach.
//!
//! The original per-class collision shape `+0x50` and melee swing arc are
//! still open (`ghidra/notes/gameplay-gaps.md` section 2.5.2). This module
//! uses the documented box/circle narrow phase and a conservative
//! [`MELEE_ATTACK_HALF_ARC`] for the swing cone.

use crate::ai::collision::{CollisionProxy, direct_segment_hit};
use crate::ai::geometry::{WorldPoint, angle_to, normalize_angle};

/// Unified melee hit reach in world units.
///
/// Evidence: `AiConfig::attack_range = 70.0` is used by the attack controller
/// and emitted in `ai::AttackRequest::range`; the session AI attack bridge
/// previously applied hits only within that `70.0` reach. The old player
/// value `1200.0` came from `ATTACK_WRAPPER_ATTACK_DISTANCE` (`+0x10`), which
/// `FUN_1002b550` uses as an approach/cooldown exit distance, not a hit test.
pub const MELEE_ATTACK_REACH: f32 = 70.0;

/// Half-angle of the melee swing arc around attacker facing.
///
/// `PI / 3` gives a 120-degree total cone. The exact original arc is not
/// recovered; this value keeps adjacent targets in front of the attacker
/// hittable while rejecting targets behind the attacker.
pub const MELEE_ATTACK_HALF_ARC: f32 = std::f32::consts::FRAC_PI_3;

/// Fallback collision radius for a character body.
///
/// Character model bounding extents are not decoded from `.col` data, so the
/// collision proxies use a small circle that fits the 256-unit cell grid.
pub const CHARACTER_COLLISION_RADIUS: f32 = 16.0;
/// Fallback collision radius for a map object placement.
pub const OBJECT_COLLISION_RADIUS: f32 = 16.0;
/// Fallback collision radius for a door component center.
pub const DOOR_COLLISION_RADIUS: f32 = 32.0;
/// Fallback collision radius for a cart center.
pub const CART_COLLISION_RADIUS: f32 = 32.0;

/// Tolerance for range comparisons, matching the AI attack bridge check.
pub const ATTACK_RANGE_EPSILON: f32 = 1.0e-3;

/// Extra center-distance allowance for melee body contact.
///
/// Movement rejects a whole blocked step, so the player can stop one
/// `48`/`72`-unit movement step outside the `32`-unit combined body radius
/// (`80` units walking, `104` running). Adding both body radii plus an
/// `8`-unit fixed-tick residue margin to the `70`-unit swing reach keeps
/// adjacent characters attackable without widening the swing to a long-range
/// heuristic (`110` units maximum center distance, still far below the
/// `1200`-unit approach wrapper).
pub const MELEE_CONTACT_REACH_MARGIN: f32 = 2.0 * CHARACTER_COLLISION_RADIUS + 8.0;

/// Effective melee center-distance reach including body contact.
///
/// Non-finite or negative inputs are returned unchanged so invalid ranges
/// continue to fail validation.
pub fn melee_contact_reach(reach: f32) -> f32 {
    if reach.is_finite() && reach >= 0.0 {
        reach + MELEE_CONTACT_REACH_MARGIN
    } else {
        reach
    }
}

/// Reason a spatial attack check rejected a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttackGeometryMiss {
    /// Target is beyond the attack reach.
    OutOfRange,
    /// Target is outside the attacker's swing arc.
    OutOfArc,
    /// A blocker intersects the line between attacker and target.
    LineOfSightBlocked,
}

/// Check world-space range and arc from `from` toward `to` using `facing`.
///
/// Returns the planar distance when the target is inside the reach and cone.
pub fn check_attack_range_and_arc(
    from: WorldPoint,
    facing: f32,
    to: WorldPoint,
    range: f32,
    half_arc: f32,
) -> Result<f32, AttackGeometryMiss> {
    if !from.is_finite() || !to.is_finite() || !range.is_finite() || range < 0.0 {
        return Err(AttackGeometryMiss::OutOfRange);
    }
    let distance = from.distance(to);
    if distance > range + ATTACK_RANGE_EPSILON {
        return Err(AttackGeometryMiss::OutOfRange);
    }
    if distance <= f32::EPSILON {
        return Ok(distance);
    }
    let angle_delta = normalize_angle(angle_to(from, to) - facing).abs();
    let half_arc = half_arc.abs().max(0.0);
    if angle_delta > half_arc + 1.0e-4 {
        return Err(AttackGeometryMiss::OutOfArc);
    }
    Ok(distance)
}

/// True when no collision proxy blocks the segment `from -> to`.
///
/// The caller supplies `self_proxy` for the attacker and deterministic
/// candidate blockers. Candidate order defines the first blocker id, but any
/// blocker returns `false`.
pub fn line_of_sight_clear(
    from: WorldPoint,
    to: WorldPoint,
    self_proxy: &CollisionProxy,
    blockers: &[CollisionProxy],
) -> bool {
    direct_segment_hit(from, to, self_proxy, blockers).is_none()
}

/// Combined range, arc, and line-of-sight attack check.
pub fn check_attack_geometry(
    from: WorldPoint,
    facing: f32,
    to: WorldPoint,
    range: f32,
    half_arc: f32,
    self_proxy: &CollisionProxy,
    blockers: &[CollisionProxy],
) -> Result<f32, AttackGeometryMiss> {
    let distance = check_attack_range_and_arc(from, facing, to, range, half_arc)?;
    if !line_of_sight_clear(from, to, self_proxy, blockers) {
        return Err(AttackGeometryMiss::LineOfSightBlocked);
    }
    Ok(distance)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_blocker(id: u32, position: WorldPoint, radius: f32) -> CollisionProxy {
        CollisionProxy::circle(id, 0, 0, position, radius, 0)
    }

    #[test]
    fn range_and_arc_checks_agree_with_shared_reach() {
        let origin = WorldPoint::new(100.0, 100.0);
        let attacker = CollisionProxy::circle(0, 0, 0, origin, 16.0, 0);
        let blockers = [unit_blocker(1, WorldPoint::new(300.0, 100.0), 16.0)];

        let front = WorldPoint::new(160.0, 100.0);
        assert_eq!(
            check_attack_geometry(
                origin,
                0.0,
                front,
                MELEE_ATTACK_REACH,
                MELEE_ATTACK_HALF_ARC,
                &attacker,
                &blockers
            ),
            Ok(60.0)
        );

        let behind = WorldPoint::new(40.0, 100.0);
        assert_eq!(
            check_attack_range_and_arc(
                origin,
                0.0,
                behind,
                MELEE_ATTACK_REACH,
                MELEE_ATTACK_HALF_ARC
            ),
            Err(AttackGeometryMiss::OutOfArc)
        );

        let far = WorldPoint::new(1000.0, 100.0);
        assert_eq!(
            check_attack_range_and_arc(origin, 0.0, far, MELEE_ATTACK_REACH, MELEE_ATTACK_HALF_ARC),
            Err(AttackGeometryMiss::OutOfRange)
        );
    }

    #[test]
    fn line_of_sight_rejects_blocked_segments_and_allows_clear_ones() {
        let origin = WorldPoint::new(100.0, 100.0);
        let target = WorldPoint::new(160.0, 100.0);
        let attacker = CollisionProxy::circle(0, 0, 0, origin, 16.0, 0);
        let wall = [unit_blocker(1, WorldPoint::new(130.0, 100.0), 8.0)];
        assert!(!line_of_sight_clear(origin, target, &attacker, &wall));

        let offset = [unit_blocker(1, WorldPoint::new(130.0, 150.0), 8.0)];
        assert!(line_of_sight_clear(origin, target, &attacker, &offset));
        assert_eq!(
            check_attack_geometry(
                origin,
                0.0,
                target,
                MELEE_ATTACK_REACH,
                MELEE_ATTACK_HALF_ARC,
                &attacker,
                &wall
            ),
            Err(AttackGeometryMiss::LineOfSightBlocked)
        );
    }
}
