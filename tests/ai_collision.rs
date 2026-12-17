//! Synthetic tests for P6.4 wave 1 collision masks, geometry, controller
//! wrapper fields, and busy-guard formula.

use opensoulbringer::ai::{
    ActorSpawn, AiConfig, AiEngine, CharacterRef, CollisionContactCallback, CollisionProxy,
    CollisionShape, ENGAGE_BASE_ARRIVAL, ENGAGE_PATH_MARGIN, FOLLOW_RANGE_LONG,
    FOLLOW_RANGE_NORMAL, GridCoord, WANDER_MAX_REFILL_WAYPOINTS, WANDER_PATH_MARGIN, WorldPoint,
    collision_filters_allow, dispatch_collision, has_facing_limiter, original_busy_guard,
};
use opensoulbringer::ai::{AttackPhase, AttackStyle, Controller, ControllerKind, EngageTarget};

fn center(x: u32, y: u32) -> WorldPoint {
    GridCoord::new(x, y).center_world()
}

#[test]
fn collision_broad_phase_and_narrow_phase_shapes_differ() {
    // Two proxies whose broad-phase AABBs overlap but circle narrow-phase
    // shapes (distance 50 > r1+r2 = 20) do not.
    let a = CollisionProxy::circle(1, 1, 0, WorldPoint::new(0.0, 0.0), 10.0, 0);
    let b = CollisionProxy::circle(2, 2, 0, WorldPoint::new(50.0, 0.0), 10.0, 0);
    assert!(!a.extents.overlaps(&b.extents));
    let mut a_wide = a.clone();
    a_wide.extents = opensoulbringer::ai::BoundingExtents::from_center(a.position, 60.0, 60.0);
    let mut b_wide = b.clone();
    b_wide.extents = opensoulbringer::ai::BoundingExtents::from_center(b.position, 60.0, 60.0);
    assert!(a_wide.extents.overlaps(&b_wide.extents));
    assert!(!a_wide.geometry_overlaps(&b_wide));
    assert!(!a_wide.collides_with(&b_wide));
    assert_eq!(dispatch_collision(&a_wide, &b_wide), None);

    // Overlapping circles collide and dispatch the primary live callback.
    let c = CollisionProxy::circle(3, 3, 0, WorldPoint::new(15.0, 0.0), 10.0, 0);
    assert!(a.collides_with(&c));
    assert_eq!(
        dispatch_collision(&a, &c),
        Some(CollisionContactCallback::PrimaryContact198)
    );

    // Circle versus AABB narrow-phase.
    let box_proxy = CollisionProxy::aabb(4, 4, 0, WorldPoint::new(40.0, 0.0), 20.0, 20.0, 0);
    let outside = CollisionProxy::circle(5, 5, 0, WorldPoint::new(0.0, 0.0), 10.0, 0);
    assert!(!outside.geometry_overlaps(&box_proxy));
    let touching = CollisionProxy::circle(6, 6, 0, WorldPoint::new(25.0, 0.0), 8.0, 0);
    assert!(touching.geometry_overlaps(&box_proxy));
    assert!(matches!(touching.shape, CollisionShape::Circle { radius } if radius == 8.0));

    // Secondary / stub dispatch mapping.
    let secondary =
        CollisionProxy::circle(7, 7, 0, WorldPoint::new(0.0, 0.0), 10.0, 0).with_primary(false);
    assert_eq!(
        dispatch_collision(&secondary, &c),
        Some(CollisionContactCallback::SecondaryStub19C)
    );
    let secondary_stub = secondary.clone().with_live_contact(false);
    assert_eq!(
        dispatch_collision(&secondary_stub, &c),
        Some(CollisionContactCallback::SecondaryStub1A0)
    );
    let primary_stub = a.clone().with_live_contact(false);
    assert_eq!(
        dispatch_collision(&primary_stub, &c),
        Some(CollisionContactCallback::PrimaryStub150)
    );
}

#[test]
fn collision_filters_match_group_and_mask_rules() {
    let base = CollisionProxy::circle(1, 1, 10, WorldPoint::ZERO, 10.0, 0);
    let other = CollisionProxy::circle(2, 2, 20, WorldPoint::ZERO, 10.0, 0);
    assert!(collision_filters_allow(&base, &other));

    // Same id or same nonzero group/owner is skipped.
    let same_id = CollisionProxy::circle(1, 2, 20, WorldPoint::ZERO, 10.0, 0);
    assert!(!collision_filters_allow(&base, &same_id));
    let same_group = CollisionProxy::circle(3, 2, 10, WorldPoint::ZERO, 10.0, 0);
    assert!(!collision_filters_allow(&base, &same_group));
    // Group zero never matches.
    let zero_a = CollisionProxy::circle(4, 0, 0, WorldPoint::ZERO, 10.0, 0);
    let zero_b = CollisionProxy::circle(5, 0, 0, WorldPoint::ZERO, 10.0, 0);
    assert!(collision_filters_allow(&zero_a, &zero_b));

    // `other & 0x800`, `self & 0xb00`, `other & 0x300` skip.
    let other_800 = CollisionProxy::circle(2, 2, 20, WorldPoint::ZERO, 10.0, 0x800);
    assert!(!collision_filters_allow(&base, &other_800));
    for bit in [0x800, 0x200, 0x100] {
        let self_flag = CollisionProxy::circle(1, 1, 10, WorldPoint::ZERO, 10.0, bit);
        assert!(!collision_filters_allow(&self_flag, &other));
    }
    for bit in [0x100, 0x200, 0x300] {
        let other_flag = CollisionProxy::circle(2, 2, 20, WorldPoint::ZERO, 10.0, bit);
        assert!(!collision_filters_allow(&base, &other_flag));
    }

    // Low-byte pair `0x41` with the other side `0x80` skips both directions.
    let pair = CollisionProxy::circle(1, 1, 10, WorldPoint::ZERO, 10.0, 0x41);
    let blocker = CollisionProxy::circle(2, 2, 20, WorldPoint::ZERO, 10.0, 0x80);
    assert!(!collision_filters_allow(&pair, &blocker));
    assert!(!collision_filters_allow(&blocker, &pair));
    assert!(has_facing_limiter(0x10));
    assert!(!has_facing_limiter(0x08));
}

#[test]
fn controller_wrapper_fields_and_busy_guard_formula() {
    let engage = Controller::engage(EngageTarget::Point(center(4, 4)), 120.0, true);
    match engage.kind {
        ControllerKind::Engage(controller) => {
            assert_eq!(controller.path_margin, ENGAGE_PATH_MARGIN);
            assert_eq!(ENGAGE_BASE_ARRIVAL, 70.0);
            assert_eq!(controller.destination_cell, Some((4, 4)));
            assert!(!controller.path_failed_flag);
            assert!(!controller.wait_flag);
        }
        other => panic!("unexpected {other:?}"),
    }
    let follow = Controller::follow(opensoulbringer::ai::ActorId(1), 500.0);
    match follow.kind {
        ControllerKind::Follow(controller) => {
            assert_eq!(controller.activation_threshold_sq(), 750.0 * 750.0);
            let mut long = controller;
            long.long_range = true;
            assert_eq!(long.activation_threshold_sq(), 1000.0 * 1000.0);
            assert_eq!(FOLLOW_RANGE_NORMAL, 750.0);
            assert_eq!(FOLLOW_RANGE_LONG, 1000.0);
        }
        other => panic!("unexpected {other:?}"),
    }
    let attack = Controller::attack(AttackStyle::AttackDemo2, None);
    match attack.kind {
        ControllerKind::Attack(controller) => assert_eq!(controller.phase, AttackPhase::Approach),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(WANDER_PATH_MARGIN, 100.0);
    assert_eq!(WANDER_MAX_REFILL_WAYPOINTS, 10);

    // Exact busy guard formula: 0x114 == 0 => false; else 0x98 == 0.
    assert!(!original_busy_guard(0, 0));
    assert!(!original_busy_guard(0, 1));
    assert!(original_busy_guard(1, 0));
    assert!(!original_busy_guard(1, 1));

    let mut engine = AiEngine::new(AiConfig::default());
    let actor = engine
        .spawn_actor(ActorSpawn::new(CharacterRef(1), "A", center(2, 2)))
        .unwrap();
    assert!(engine.set_busy_guard_fields(actor, 1, 0).unwrap());
    let snapshot = engine.snapshot();
    let entry = snapshot.actor(actor).unwrap();
    assert!(entry.busy_guard);
    assert_eq!((entry.busy_guard_114, entry.busy_guard_98), (1, 0));
    assert!(!engine.set_busy_guard_fields(actor, 1, 1).unwrap());
    assert!(!engine.snapshot().actor(actor).unwrap().busy_guard);
    assert!(!engine.set_busy_guard_fields(actor, 0, 0).unwrap());
}
