use std::cell::RefCell;
use std::rc::Rc;

use opensoulbringer::ai::{
    ActorId, ActorKind, ActorSpawn, AiConfig, AiEngine, AttackRequest, AttackStyle, CharacterRef,
    CombatRequestHook, CommandOutcome, CommandRejectReason, Controller, ControllerKind,
    ControllerLabel, EngageTarget, GridCoord, MovementState, NavGrid,
    RESTRICTED_ATTACK_LEASH_DISTANCE, RESTRICTED_WANDER_LEASH_DISTANCE,
    RESTRICTED_WANDER_RETURN_DISTANCE, WANDER_MAX_REFILL_WAYPOINTS, WalkMode, WanderController,
    WanderPhase, WorldPoint, WorldRect, plan_substeps,
};

fn open_grid(width: u32, height: u32) -> NavGrid {
    NavGrid::from_walkable_fn(width, height, |_, _| true).unwrap()
}

fn cell_center(x: u32, y: u32) -> WorldPoint {
    GridCoord::new(x, y).center_world()
}

fn spawn_named(engine: &mut AiEngine, name: &str, character: u32, position: WorldPoint) -> ActorId {
    engine
        .spawn_actor(ActorSpawn::new(CharacterRef(character), name, position))
        .unwrap()
}

#[test]
fn ai_plan_substeps_splits_dt_deterministically() {
    let plan = plan_substeps(0.5, 24.0, 16, 64);
    assert_eq!(plan.outer_substeps, 5);
    assert!((plan.outer_step - 0.1).abs() < 1.0e-9);
    assert_eq!(plan.inner_substeps, 1);
    assert!((plan.inner_step - 0.1).abs() < 1.0e-9);

    let small = plan_substeps(0.04, 24.0, 16, 64);
    assert_eq!(small.outer_substeps, 1);
    assert!((small.outer_step - 0.04).abs() < 1.0e-9);
    assert_eq!(small.inner_substeps, 1);

    // Outer cap forces inner splitting of the remaining step.
    let capped = plan_substeps(2.0, 24.0, 16, 64);
    assert_eq!(capped.outer_substeps, 16);
    assert!((capped.outer_step - 0.125).abs() < 1.0e-9);
    assert_eq!(capped.inner_substeps, 2);
    assert!((capped.inner_step - 0.0625).abs() < 1.0e-9);

    let zero = plan_substeps(0.0, 24.0, 16, 64);
    assert_eq!(zero.outer_substeps, 1);
    assert_eq!(zero.inner_substeps, 1);
    assert_eq!(zero.outer_step, 0.0);

    let negative = plan_substeps(-1.0, 24.0, 16, 64);
    assert_eq!(negative.outer_step, 0.0);
}

#[test]
fn ai_clock_accumulates_time_and_substep_counters() {
    let mut engine = AiEngine::new(AiConfig {
        forced_dt: None,
        ..AiConfig::default()
    });
    engine.tick(0.5);
    engine.tick(0.04);
    let clock = engine.clock();
    assert_eq!(clock.frame_index, 2);
    assert!((clock.total_time - 0.54).abs() < 1.0e-9);
    assert!((clock.total_simulation_time - 0.54).abs() < 1.0e-6);
    assert_eq!(clock.last_outer_substeps, 1);
    assert_eq!(clock.total_outer_substeps, 6);
    assert_eq!(clock.total_inner_substeps, 6);
    assert_outcome_eq(engine.snapshot().clock, clock.clone());

    // Fixed dt override (debug DAT_10085b4c/b50).
    let mut fixed = AiEngine::new(AiConfig {
        forced_dt: Some(0.04),
        ..AiConfig::default()
    });
    fixed.tick(0.5);
    assert_eq!(fixed.clock().frame_index, 1);
    assert!((fixed.clock().total_time - 0.04).abs() < 1.0e-9);
    assert!((fixed.clock().last_frame_dt - 0.04).abs() < 1.0e-7);
    assert_eq!(fixed.clock().last_outer_substeps, 1);

    // Negative / NaN dt clamps to zero time but still advances the frame.
    let mut clamped = AiEngine::new(AiConfig::default());
    clamped.tick(-1.0);
    clamped.tick(f32::NAN);
    assert_eq!(clamped.clock().frame_index, 2);
    assert_eq!(clamped.clock().total_time, 0.0);
}

fn assert_outcome_eq(a: opensoulbringer::ai::AiClock, b: opensoulbringer::ai::AiClock) {
    assert_eq!(a, b);
}

#[test]
fn ai_update_order_is_newest_first_reverse_insertion() {
    let mut engine = AiEngine::new(AiConfig::default());
    let a = spawn_named(&mut engine, "A", 1, cell_center(1, 1));
    let b = spawn_named(&mut engine, "B", 2, cell_center(2, 1));
    let c = spawn_named(&mut engine, "C", 3, cell_center(3, 1));
    assert_eq!((a.0, b.0, c.0), (1, 2, 3));
    engine.tick(0.1);
    // Original FUN_10038830 prepends nodes and FUN_1001a4b0 walks head->tail.
    assert_eq!(engine.clock().last_update_order, vec![c, b, a]);

    engine.remove_actor(b);
    engine.tick(0.1);
    assert_eq!(engine.clock().last_update_order, vec![c, a]);

    let d = spawn_named(&mut engine, "D", 4, cell_center(4, 1));
    assert_eq!(d.0, 4);
    engine.tick(0.1);
    assert_eq!(engine.clock().last_update_order, vec![d, c, a]);
}

#[test]
fn ai_same_seed_and_commands_yield_identical_snapshots() {
    fn build_and_run() -> opensoulbringer::ai::AiSnapshot {
        let config = AiConfig {
            seed: 0x1234_5678,
            wander_pause_seconds: 0.25,
            ..AiConfig::default()
        };
        let mut engine = AiEngine::new(config);
        engine.set_nav_grid(open_grid(16, 16));
        let actor = spawn_named(&mut engine, "WANDERER", 10, cell_center(8, 8));
        let outcome = engine
            .handle_script_command("Wander", &["WANDERER"], &())
            .unwrap();
        assert_eq!(outcome, CommandOutcome::Applied);
        engine.run_frames(0.05, 30);
        assert!(!engine.actor(actor).unwrap().is_idle());
        engine.snapshot()
    }
    let first = build_and_run();
    let second = build_and_run();
    assert_eq!(first, second);
    assert!(!first.clock.last_update_order.is_empty());
}

#[test]
fn ai_controller_stack_push_pop_and_idle_reveal() {
    let mut engine = AiEngine::new(AiConfig::default());
    let a = spawn_named(&mut engine, "A", 1, cell_center(1, 1));
    let b = spawn_named(&mut engine, "B", 2, cell_center(5, 1));
    let b_pos = engine.actor(b).unwrap().position;

    engine
        .push_controller(
            a,
            Controller::engage(EngageTarget::Point(b_pos), 100.0, false),
        )
        .unwrap();
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Engage
    );
    assert!(!engine.actor(a).unwrap().is_idle());

    // A pushed explicit Idle controller completes on the next tick and reveals
    // the suspended Engage controller.
    engine.push_controller(a, Controller::idle()).unwrap();
    assert_eq!(engine.actor(a).unwrap().controllers.len(), 2);
    engine.tick(0.01);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Engage
    );
    assert_eq!(engine.actor(a).unwrap().controllers.len(), 1);

    let popped = engine.pop_controller(a).unwrap().unwrap();
    assert_eq!(popped.kind.label(), ControllerLabel::Engage);
    assert!(engine.actor(a).unwrap().is_idle());
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Idle
    );
    assert!(engine.pop_controller(a).unwrap().is_none());
}

#[test]
fn ai_idle_engage_attack_idle_transitions() {
    let mut engine = AiEngine::new(AiConfig {
        attack_windup_seconds: 0.2,
        attack_range: 70.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(open_grid(16, 16));
    let a = spawn_named(&mut engine, "A", 1, cell_center(1, 1));
    let b = spawn_named(&mut engine, "B", 2, cell_center(5, 1));

    // Idle -> engage via script command.
    assert_eq!(
        engine
            .handle_script_command("Engage", &["A", "B", "100"], &())
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Engage
    );
    assert_eq!(engine.actor(a).unwrap().target, Some(b));

    for _ in 0..30 {
        engine.tick(0.1);
        if engine.actor(a).unwrap().is_idle() {
            break;
        }
    }
    let actor_a = engine.actor(a).unwrap();
    let actor_b = engine.actor(b).unwrap();
    assert!(actor_a.is_idle());
    assert!(actor_a.position.distance(actor_b.position) <= 100.0 + 0.5);
    assert_eq!(actor_a.target, Some(b));

    // Engage -> attack (single AttackDemo, optional target argument).
    assert_eq!(
        engine
            .handle_script_command("AttackDemo", &["A", "B"], &())
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Attack
    );
    for _ in 0..30 {
        engine.tick(0.1);
        if engine.actor(a).unwrap().is_idle() {
            break;
        }
    }
    let requests = engine.take_attack_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].style, AttackStyle::AttackDemo);
    assert_eq!(requests[0].attacker, a);
    assert_eq!(requests[0].target, Some(b));
    assert_eq!(requests[0].swing_index, 0);
    assert!(engine.actor(a).unwrap().is_idle());
    assert_eq!(engine.actor(a).unwrap().target, None);
}

#[test]
fn ai_wander_stays_in_home_area_and_returns_home() {
    let config = AiConfig {
        seed: 99,
        wander_pause_seconds: 0.1,
        default_wander_radius: 512.0,
        ..AiConfig::default()
    };
    let mut engine = AiEngine::new(config.clone());
    engine.set_nav_grid(open_grid(32, 32));
    let home = cell_center(16, 16);
    let a = spawn_named(&mut engine, "WANDERER", 1, home);
    assert_eq!(
        engine
            .handle_script_command("Wander", &["WANDERER"], &())
            .unwrap(),
        CommandOutcome::Applied
    );
    let bounds = match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => wander.bounds,
        other => panic!("expected wander controller, got {other:?}"),
    };
    assert!(bounds.contains(home));

    let mut max_distance = 0.0f32;
    let mut returned_after_moving = false;
    let mut moved = false;
    for _ in 0..240 {
        engine.tick(0.05);
        let position = engine.actor(a).unwrap().position;
        assert!(
            position.x >= bounds.min_x - 0.5
                && position.x <= bounds.max_x + 0.5
                && position.y >= bounds.min_y - 0.5
                && position.y <= bounds.max_y + 0.5,
            "wander left bounds: {position:?} outside {bounds:?}"
        );
        let distance = position.distance(home);
        if distance > 200.0 {
            moved = true;
        }
        max_distance = max_distance.max(distance);
        if moved && distance <= engine.config().arrival_radius + 0.5 {
            returned_after_moving = true;
        }
    }
    assert!(moved, "wander did not move far enough from home");
    assert!(max_distance > 300.0);
    assert!(
        returned_after_moving,
        "wander did not return within arrival radius of home"
    );
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Wander
    );
}

#[test]
fn ai_follow_approaches_to_distance_and_clears_on_target_death() {
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(open_grid(24, 16));
    let follower = spawn_named(&mut engine, "FOLLOWER", 1, cell_center(1, 1));
    let leader = spawn_named(&mut engine, "LEADER", 2, cell_center(12, 1));
    assert_eq!(
        engine
            .handle_script_command("Follow", &["FOLLOWER", "LEADER", "200"], &())
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(follower).unwrap().active_label(),
        ControllerLabel::Follow
    );
    assert_eq!(engine.actor(follower).unwrap().target, Some(leader));

    for _ in 0..60 {
        engine.tick(0.1);
        let distance = engine
            .actor(follower)
            .unwrap()
            .position
            .distance(engine.actor(leader).unwrap().position);
        if distance <= 200.5 {
            break;
        }
    }
    let distance = engine
        .actor(follower)
        .unwrap()
        .position
        .distance(engine.actor(leader).unwrap().position);
    assert!(
        distance <= 200.5 && distance >= 0.0,
        "distance was {distance}"
    );
    assert_eq!(
        engine.actor(follower).unwrap().active_label(),
        ControllerLabel::Follow
    );

    engine.notify_death(leader, 4).unwrap();
    assert_eq!(engine.actor(follower).unwrap().target, None);
    engine.tick(0.1);
    assert!(engine.actor(follower).unwrap().is_idle());
    assert_eq!(engine.actor(follower).unwrap().target, None);
}

#[test]
fn ai_busy_guard_and_dead_actor_reject_controller_commands() {
    let mut engine = AiEngine::new(AiConfig::default());
    let a = spawn_named(&mut engine, "A", 1, cell_center(1, 1));
    let _b = spawn_named(&mut engine, "B", 2, cell_center(4, 1));

    engine.set_busy_guard(a, true).unwrap();
    assert_eq!(
        engine
            .handle_script_command("Engage", &["A", "B", "100"], &())
            .unwrap(),
        CommandOutcome::Rejected(CommandRejectReason::BusyGuard)
    );
    assert_eq!(
        engine
            .handle_script_command("AttackDemo2", &["A"], &())
            .unwrap(),
        CommandOutcome::Rejected(CommandRejectReason::BusyGuard)
    );
    assert!(engine.actor(a).unwrap().is_idle());
    assert_eq!(engine.actor(a).unwrap().target, None);
    engine.run_frames(0.2, 5);
    assert!(engine.attack_requests().is_empty());

    engine.set_busy_guard(a, false).unwrap();
    assert_eq!(
        engine
            .handle_script_command("Engage", &["A", "B", "100"], &())
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Engage
    );

    engine.notify_death(a, 1).unwrap();
    assert_eq!(
        engine.handle_script_command("Wander", &["A"], &()).unwrap(),
        CommandOutcome::Rejected(CommandRejectReason::ActorDead)
    );
}

#[derive(Debug, Clone, Default)]
struct RecordingHook {
    requests: Rc<RefCell<Vec<AttackRequest>>>,
}

impl CombatRequestHook for RecordingHook {
    fn on_attack_request(&mut self, request: &AttackRequest) {
        self.requests.borrow_mut().push(request.clone());
    }
}

#[test]
fn ai_attack_requests_reach_queue_and_hook_with_actor_kind() {
    let mut engine = AiEngine::new(AiConfig {
        attack_windup_seconds: 0.1,
        attack_cooldown_seconds: 0.2,
        ..AiConfig::default()
    });
    let recorded = Rc::new(RefCell::new(Vec::new()));
    engine.set_combat_hook(Box::new(RecordingHook {
        requests: recorded.clone(),
    }));
    let attacker = engine
        .spawn_actor(
            ActorSpawn::new(CharacterRef(77), "BRUTE", cell_center(3, 3))
                .with_kind(ActorKind::COMBAT_CALLBACK)
                .with_facing(0.0),
        )
        .unwrap();
    assert_eq!(
        engine
            .handle_script_command("AttackDemo2", &["BRUTE"], &())
            .unwrap(),
        CommandOutcome::Applied
    );
    for _ in 0..40 {
        engine.tick(0.05);
        if recorded.borrow().len() >= 2 {
            break;
        }
    }
    let hooked = recorded.borrow().clone();
    let queued = engine.attack_requests().to_vec();
    assert!(hooked.len() >= 2, "expected at least two swings");
    assert_eq!(hooked, queued);
    assert_eq!(hooked[0].attacker, attacker);
    assert_eq!(hooked[0].character, CharacterRef(77));
    assert_eq!(hooked[0].actor_kind, ActorKind::COMBAT_CALLBACK);
    assert!(hooked[0].actor_kind.is_combat_callback());
    assert_eq!(hooked[0].style, AttackStyle::AttackDemo2);
    assert_eq!(hooked[0].swing_index, 0);
    assert_eq!(hooked[1].swing_index, 1);
    assert_eq!(hooked[0].range, 70.0);
    assert_eq!(
        engine.actor(attacker).unwrap().active_label(),
        ControllerLabel::Attack
    );

    // AttackDemoIfProvoked does nothing without provocation.
    let victim = spawn_named(&mut engine, "TARGET", 88, cell_center(4, 3));
    let calm = spawn_named(&mut engine, "CALM", 89, cell_center(5, 3));
    engine.take_attack_requests();
    engine
        .handle_script_command("AttackDemoIfProvoked", &["CALM", "TARGET"], &())
        .unwrap();
    engine.run_frames(0.05, 20);
    assert!(
        engine
            .attack_requests()
            .iter()
            .all(|request| request.attacker != calm),
        "unprovoked AttackDemoIfProvoked must not emit"
    );
    assert!(engine.actor(calm).unwrap().is_idle());

    engine.notify_provoked(calm, victim).unwrap();
    engine
        .handle_script_command("AttackDemoIfProvoked", &["CALM"], &())
        .unwrap();
    engine.run_frames(0.05, 20);
    assert!(
        engine
            .attack_requests()
            .iter()
            .any(|request| request.attacker == calm && request.target == Some(victim))
    );
}

#[test]
fn ai_damage_and_death_hooks_clear_state_and_preserve_kind4_controllers() {
    let mut engine = AiEngine::new(AiConfig::default());
    let a = spawn_named(&mut engine, "A", 1, cell_center(1, 1));
    let b = spawn_named(&mut engine, "B", 2, cell_center(4, 1));
    let kind4 = engine
        .spawn_actor(
            ActorSpawn::new(CharacterRef(4), "KIND4", cell_center(6, 1))
                .with_kind(ActorKind::COMBAT_CALLBACK),
        )
        .unwrap();

    engine
        .handle_script_command("Engage", &["A", "B", "100"], &())
        .unwrap();
    assert_eq!(engine.actor(a).unwrap().target, Some(b));
    assert!(!engine.actor(a).unwrap().is_idle());

    engine.notify_damaged(a, 12).unwrap();
    let actor_a = engine.actor(a).unwrap();
    assert!(actor_a.damaged);
    assert_eq!(actor_a.target, None);
    assert!(actor_a.is_idle());
    assert_eq!(actor_a.velocity, WorldPoint::ZERO);

    // Re-engage and verify normal death clears controllers, target, and bumps hurt animation.
    engine
        .handle_script_command("Engage", &["A", "B", "100"], &())
        .unwrap();
    engine.notify_death(b, 3).unwrap();
    let actor_b = engine.actor(b).unwrap();
    assert!(!actor_b.alive);
    assert_eq!(actor_b.target, None);
    assert!(actor_b.animation.hurt_requested);
    assert_eq!(actor_b.animation.hurt_code, 3);
    assert!(actor_b.is_idle());
    assert_eq!(engine.actor(a).unwrap().target, None);

    // Kind 4 keeps controllers on death (verified exception).
    engine.push_controller(kind4, Controller::idle()).unwrap();
    // Replace the idle marker with a long-lived engage to make the check meaningful.
    engine
        .handle_script_command("Engage", &["KIND4", "B", "50"], &())
        .unwrap();
    assert!(!engine.actor(kind4).unwrap().is_idle());
    engine.notify_death(kind4, 5).unwrap();
    let actor_kind4 = engine.actor(kind4).unwrap();
    assert!(!actor_kind4.alive);
    assert!(!actor_kind4.is_idle());
    assert!(actor_kind4.animation.hurt_requested);
    assert_eq!(actor_kind4.animation.hurt_code, 5);
}

/// Minimal resolver used in the damage test to avoid a separate import.
struct NamedPositionsProbe;

impl opensoulbringer::ai::ScriptWorld for NamedPositionsProbe {
    fn resolve_position(&self, name: &str) -> Option<WorldPoint> {
        if name.eq_ignore_ascii_case("FAR") {
            Some(cell_center(6, 6))
        } else {
            None
        }
    }
}

#[test]
fn ai_attack_target_lost_returns_to_idle() {
    let mut engine = AiEngine::new(AiConfig {
        attack_windup_seconds: 1.0,
        attack_range: 10_000.0,
        ..AiConfig::default()
    });
    let a = spawn_named(&mut engine, "A", 1, cell_center(2, 2));
    let b = spawn_named(&mut engine, "B", 2, cell_center(4, 2));
    engine
        .handle_script_command("MeleeAttack", &["A", "B"], &())
        .unwrap();
    assert_eq!(engine.actor(a).unwrap().target, Some(b));
    engine.tick(0.1);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Attack
    );
    engine.notify_death(b, 6).unwrap();
    assert_eq!(engine.actor(a).unwrap().target, None);
    engine.tick(0.1);
    assert!(engine.actor(a).unwrap().is_idle());
    assert!(engine.attack_requests().is_empty());
}

#[test]
fn ai_freeze_pauses_controller_updates_until_unfreeze() {
    let mut engine = AiEngine::new(AiConfig {
        walk_speed: 1000.0,
        run_speed: 1000.0,
        ..AiConfig::default()
    });
    let a = spawn_named(&mut engine, "A", 1, cell_center(2, 2));
    let _b = spawn_named(&mut engine, "B", 2, cell_center(8, 2));
    assert_eq!(
        engine
            .handle_script_command("FreezeC", &["A"], &NamedPositionsProbe)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(engine.actor(a).unwrap().frozen);
    assert_eq!(
        engine
            .handle_script_command("Engage", &["A", "B", "100"], &NamedPositionsProbe)
            .unwrap(),
        CommandOutcome::Applied
    );
    let start = engine.actor(a).unwrap().position;
    engine.run_frames(0.1, 10);
    assert_eq!(engine.actor(a).unwrap().position, start);

    assert_eq!(
        engine
            .handle_script_command("UnFreezeC", &["A"], &NamedPositionsProbe)
            .unwrap(),
        CommandOutcome::Applied
    );
    engine.run_frames(0.1, 3);
    assert_ne!(engine.actor(a).unwrap().position, start);
}

#[test]
fn ai_actor_kind_and_walk_mode_helpers() {
    assert!(ActorKind::COMBAT_CALLBACK.is_combat_callback());
    assert!(ActorKind::SCRIPT_FX.is_script_fx());
    assert_eq!(ActorKind::COMBAT_CALLBACK.0, 4);
    assert_eq!(WalkMode::parse("RUN"), Some(WalkMode::Run));
    assert_eq!(WalkMode::parse("walk"), Some(WalkMode::Walk));
    assert_eq!(WalkMode::parse("fly"), None);
    // Avoid unused import warning for CommandOutcome variant helpers in this test.
    let _ = CommandRejectReason::BusyGuard.as_str();
}

#[test]
fn engage_path_failure_completes_and_clears_state() {
    // Solid wall at x=2 makes (0,1) -> (4,1) unreachable.
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap());
    let a = spawn_named(&mut engine, "A", 1, cell_center(0, 1));
    engine
        .push_controller(
            a,
            Controller::engage(EngageTarget::Point(cell_center(4, 1)), 0.0, false),
        )
        .unwrap();
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    assert_eq!(actor.active_label(), ControllerLabel::Engage);
    assert_eq!(actor.velocity, WorldPoint::ZERO);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            assert!(engage.path_failed_flag);
            assert!(engage.movement.path_failed == false);
        }
        other => panic!("expected engage, got {other:?}"),
    }
    engine.tick(0.05);
    assert!(engine.actor(a).unwrap().is_idle());
    assert_eq!(engine.actor(a).unwrap().velocity, WorldPoint::ZERO);
}

#[test]
fn wander_unreachable_target_completes_instead_of_stuck() {
    let mut engine = AiEngine::new(AiConfig {
        seed: 7,
        wander_pause_seconds: 0.1,
        ..AiConfig::default()
    });
    engine.set_nav_grid(NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap());
    let a = spawn_named(&mut engine, "W", 1, cell_center(0, 1));
    let home = cell_center(0, 1);
    let controller = Controller::new(ControllerKind::Wander(WanderController {
        home,
        bounds: WorldRect::centered(home, 2000.0, 2000.0),
        restricted: false,
        return_home: true,
        pause_seconds: 0.1,
        attack_on_sight: false,
        attack_if_provoked_only: false,
        phase: WanderPhase::MovingToTarget,
        cycle: 0,
        destination: Some(cell_center(4, 1)),
        wait_remaining: 0.0,
        path_length_threshold: 0.0,
        path_distance: 0.0,
        max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
        movement: MovementState::new(),
    }));
    engine.push_controller(a, controller).unwrap();
    engine.tick(0.05);
    // Path failure sets the Wander done flag path in original FUN_10021220 /
    // FUN_100215c0 which removes the controller on the next update.
    assert!(engine.actor(a).unwrap().is_idle());
}

#[test]
fn wander_path_distance_and_threshold_follow_fun_10021220() {
    let mut engine = AiEngine::new(AiConfig {
        walk_speed: 1000.0,
        run_speed: 2000.0,
        speed_scale: 1.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(open_grid(16, 16));
    let a = spawn_named(&mut engine, "W", 1, cell_center(2, 2));
    let home = cell_center(2, 2);
    let make = |destination: WorldPoint| {
        Controller::new(ControllerKind::Wander(WanderController {
            home,
            bounds: WorldRect::centered(home, 4000.0, 4000.0),
            restricted: false,
            return_home: true,
            pause_seconds: 0.1,
            attack_on_sight: false,
            attack_if_provoked_only: false,
            phase: WanderPhase::MovingToTarget,
            cycle: 0,
            destination: Some(destination),
            wait_remaining: 0.0,
            path_length_threshold: 0.0,
            path_distance: 0.0,
            max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
            movement: MovementState::new(),
        }))
    };
    engine.push_controller(a, make(cell_center(12, 2))).unwrap();
    engine.tick(0.0001);
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(
                (wander.path_distance - 2560.0).abs() < 1.0,
                "distance {}",
                wander.path_distance
            );
            assert_eq!(wander.path_length_threshold, 2000.0);
        }
        other => panic!("expected wander, got {other:?}"),
    }

    engine.clear_controllers(a).unwrap();
    engine.actor_mut(a).unwrap().position = cell_center(2, 2);
    engine.push_controller(a, make(cell_center(3, 2))).unwrap();
    engine.tick(0.0001);
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(
                (wander.path_distance - 256.0).abs() < 1.0,
                "distance {}",
                wander.path_distance
            );
            assert_eq!(wander.path_length_threshold, 0.0);
        }
        other => panic!("expected wander, got {other:?}"),
    }
}

#[test]
fn restricted_wander_leash_returns_toward_home() {
    let mut engine = AiEngine::new(AiConfig {
        walk_speed: 2000.0,
        run_speed: 2000.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(open_grid(32, 32));
    let a = spawn_named(&mut engine, "W", 1, cell_center(10, 10));
    let home = cell_center(10, 10);
    engine
        .push_controller(
            a,
            Controller::new(ControllerKind::Wander(WanderController {
                home,
                bounds: WorldRect::centered(home, 9000.0, 9000.0),
                restricted: true,
                return_home: true,
                pause_seconds: 1.0,
                attack_on_sight: false,
                attack_if_provoked_only: false,
                phase: WanderPhase::WaitingAtHome,
                cycle: 0,
                destination: None,
                wait_remaining: 0.0,
                path_length_threshold: 0.0,
                path_distance: 0.0,
                max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
                movement: MovementState::new(),
            })),
        )
        .unwrap();
    // Move the actor outside the 2800 leash without moving home.
    engine.actor_mut(a).unwrap().position = cell_center(25, 10); // 3840 units away
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    assert!(actor.position.distance(home) < 3840.0);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_eq!(wander.phase, WanderPhase::ReturningHome);
            assert_eq!(wander.destination, Some(home));
        }
        other => panic!("expected wander, got {other:?}"),
    }
    // Continue until the leash release distance (350) is reached and the
    // controller stops returning home.
    for _ in 0..120 {
        engine.tick(0.05);
        if engine.actor(a).unwrap().position.distance(home)
            <= RESTRICTED_WANDER_RETURN_DISTANCE + 1.0
        {
            break;
        }
    }
    let actor = engine.actor(a).unwrap();
    assert!(actor.position.distance(home) <= RESTRICTED_WANDER_RETURN_DISTANCE + 1.0);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_ne!(wander.phase, WanderPhase::ReturningHome);
        }
        other => panic!("expected wander, got {other:?}"),
    }
    assert_eq!(RESTRICTED_WANDER_LEASH_DISTANCE, 2800.0);
    assert_eq!(RESTRICTED_ATTACK_LEASH_DISTANCE, 3938.0);
}

#[test]
fn wander_attack_on_sight_requires_line_of_sight_and_provocation_gate() {
    // Solid wall at x=2 splits the map.
    let grid = NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap();
    let mut engine = AiEngine::new(AiConfig {
        seed: 3,
        sight_range: 10_000.0,
        attack_windup_seconds: 0.05,
        wander_pause_seconds: 100.0,
        ..AiConfig::default()
    });
    engine.set_nav_grid(grid);
    let a = spawn_named(&mut engine, "W", 1, cell_center(0, 1));
    let b = spawn_named(&mut engine, "B", 2, cell_center(4, 1));
    engine
        .push_controller(
            a,
            Controller::new(ControllerKind::Wander(WanderController {
                home: cell_center(0, 1),
                bounds: WorldRect::centered(cell_center(0, 1), 500.0, 500.0),
                restricted: false,
                return_home: true,
                pause_seconds: 100.0,
                attack_on_sight: true,
                attack_if_provoked_only: false,
                phase: WanderPhase::WaitingAtHome,
                cycle: 0,
                destination: None,
                wait_remaining: 100.0,
                path_length_threshold: 0.0,
                path_distance: 0.0,
                max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
                movement: MovementState::new(),
            })),
        )
        .unwrap();
    engine.set_target(a, Some(b)).unwrap();
    engine.tick(0.05);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Wander,
        "wall blocks line of sight"
    );

    // Move the target to the same side of the wall.
    engine.actor_mut(b).unwrap().position = cell_center(1, 2);
    engine.tick(0.05);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Attack
    );

    // IfProvoked variant stays on Wander without actor.provoked.
    engine.clear_controllers(a).unwrap();
    let mut engine2 = AiEngine::new(AiConfig {
        seed: 3,
        sight_range: 10_000.0,
        wander_pause_seconds: 100.0,
        ..AiConfig::default()
    });
    engine2.set_nav_grid(open_grid(8, 8));
    let c = spawn_named(&mut engine2, "C", 3, cell_center(1, 1));
    let d = spawn_named(&mut engine2, "D", 4, cell_center(3, 1));
    engine2
        .push_controller(
            c,
            Controller::new(ControllerKind::Wander(WanderController {
                home: cell_center(1, 1),
                bounds: WorldRect::centered(cell_center(1, 1), 1000.0, 1000.0),
                restricted: false,
                return_home: true,
                pause_seconds: 100.0,
                attack_on_sight: true,
                attack_if_provoked_only: true,
                phase: WanderPhase::WaitingAtHome,
                cycle: 0,
                destination: None,
                wait_remaining: 100.0,
                path_length_threshold: 0.0,
                path_distance: 0.0,
                max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
                movement: MovementState::new(),
            })),
        )
        .unwrap();
    engine2.set_target(c, Some(d)).unwrap();
    engine2.tick(0.05);
    assert_eq!(
        engine2.actor(c).unwrap().active_label(),
        ControllerLabel::Wander
    );
    engine2.notify_provoked(c, d).unwrap();
    engine2.tick(0.05);
    assert_eq!(
        engine2.actor(c).unwrap().active_label(),
        ControllerLabel::Attack
    );
}

#[test]
fn move_to_path_failure_completes_instead_of_stuck() {
    // Solid wall at x=2 makes (0,1) -> (4,1) unreachable. MoveC/MoveCDir use
    // the original Engage approach controller, whose path-failure flag
    // completes the controller instead of leaving UUComplete waiting forever.
    let mut engine = AiEngine::new(AiConfig::default());
    engine.set_nav_grid(NavGrid::from_walkable_fn(5, 5, |x, _| x != 2).unwrap());
    let a = spawn_named(&mut engine, "A", 1, cell_center(0, 1));
    let world = opensoulbringer::ai::NamedPositions::new().with("pWALL", cell_center(4, 1));
    assert_eq!(
        engine
            .handle_script_command("MoveC", &["A", "pWALL"], &world)
            .unwrap(),
        opensoulbringer::ai::CommandOutcome::Applied
    );
    engine.tick(0.05);
    let actor = engine.actor(a).unwrap();
    assert!(actor.is_idle(), "blocked MoveC must complete");
    assert_eq!(actor.position, cell_center(0, 1));
    assert_eq!(actor.velocity, WorldPoint::ZERO);
}
