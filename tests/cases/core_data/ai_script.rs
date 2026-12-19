use opensoulbringer::ai::{
    AiConfig, AiEngine, AiError, AttackStyle, CommandOutcome, CommandRejectReason, ControllerKind,
    ControllerLabel, GridCoord, NamedPositions, WorldPoint, angle_to, is_ai_command,
    is_ai_predicate, normalize_angle, plan_substeps,
};

fn center(x: u32, y: u32) -> WorldPoint {
    GridCoord::new(x, y).center_world()
}

fn new_engine() -> AiEngine {
    let mut engine = AiEngine::new(AiConfig {
        seed: 55,
        attack_windup_seconds: 0.1,
        attack_range: 100.0,
        sight_range: 4096.0,
        ..AiConfig::default()
    });
    engine
        .set_nav_grid(opensoulbringer::ai::NavGrid::from_walkable_fn(32, 32, |_, _| true).unwrap());
    engine
}

fn spawn(
    engine: &mut AiEngine,
    name: &str,
    character: u32,
    x: u32,
    y: u32,
) -> opensoulbringer::ai::ActorId {
    engine
        .spawn_actor(opensoulbringer::ai::ActorSpawn::new(
            opensoulbringer::ai::CharacterRef(character),
            name,
            center(x, y),
        ))
        .unwrap()
}

fn positions() -> NamedPositions {
    NamedPositions::new()
        .with("pSTART", center(2, 2))
        .with("pEND", center(10, 2))
        .with("pA", center(1, 1))
        .with("pB", center(3, 2))
}

#[test]
fn ai_engage_point_and_engage_and_face_commands() {
    let mut engine = new_engine();
    let p = spawn(&mut engine, "P", 1, 1, 1);
    let ash = spawn(&mut engine, "ASH", 2, 10, 1);
    let world = positions();

    assert_eq!(
        engine
            .handle_script_command("EngagePoint", &["P", "pEND", "150"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    let actor = engine.actor(p).unwrap();
    assert_eq!(actor.active_label(), ControllerLabel::Engage);
    assert_eq!(actor.target, None);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            assert_eq!(engage.radius, 150.0);
            assert!(!engage.face_on_arrival);
            assert_eq!(engage.target.point(), center(10, 2));
            assert_eq!(engage.target.actor(), None);
        }
        other => panic!("expected engage, got {other:?}"),
    }

    // EngageAndFace by character name tracks the actor and faces on arrival.
    assert_eq!(
        engine
            .handle_script_command("EngageAndFace", &["P", "ASH", "120"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    let actor = engine.actor(p).unwrap();
    assert_eq!(actor.target, Some(ash));
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            assert!(engage.face_on_arrival);
            assert_eq!(engage.target.actor(), Some(ash));
            assert_eq!(engage.radius, 120.0);
        }
        other => panic!("expected engage, got {other:?}"),
    }

    // 3-token form uses default radius.
    assert_eq!(
        engine
            .handle_script_command("Engage", &["P", "ASH"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(p).unwrap().active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => assert_eq!(engage.radius, 500.0),
        other => panic!("expected engage, got {other:?}"),
    }

    // Engage against a dead target falls back to its last position as point.
    engine.notify_death(ash, 2).unwrap();
    assert_eq!(
        engine
            .handle_script_command("Engage", &["P", "ASH", "90"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    let actor = engine.actor(p).unwrap();
    assert_eq!(actor.target, None);
    match &actor.active_controller().unwrap().kind {
        ControllerKind::Engage(engage) => {
            assert_eq!(engage.target.actor(), None);
            assert_eq!(engage.target.point(), center(10, 1));
        }
        other => panic!("expected engage, got {other:?}"),
    }
}

#[test]
fn ai_wander_commands_set_bounds_and_flags() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 5, 5);
    let b = spawn(&mut engine, "B", 2, 18, 5);
    let world = positions();

    // Wander default 2-token form.
    assert_eq!(
        engine
            .handle_script_command("Wander", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_eq!(wander.home, center(5, 5));
            assert_eq!(wander.bounds.max_x - wander.bounds.min_x, 1024.0);
            assert_eq!(wander.bounds.max_y - wander.bounds.min_y, 1024.0);
            assert!(!wander.restricted);
            assert!(wander.return_home);
            assert!(!wander.attack_on_sight);
        }
        other => panic!("expected wander, got {other:?}"),
    }

    // WanderNotFar with explicit width/height in tile units.
    assert_eq!(
        engine
            .handle_script_command("WanderNotFar", &["A", "2", "6"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_eq!(wander.bounds.max_x - wander.bounds.min_x, 4.0 * 256.0);
            assert_eq!(wander.bounds.max_y - wander.bounds.min_y, 12.0 * 256.0);
            assert!(wander.restricted);
        }
        other => panic!("expected wander, got {other:?}"),
    }

    // WanderInRectangle between two named positions.
    assert_eq!(
        engine
            .handle_script_command("WanderInRectangle", &["A", "pA", "pB"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert_eq!(wander.bounds.min_x, center(1, 1).x);
            assert_eq!(wander.bounds.max_x, center(3, 2).x);
            assert_eq!(wander.bounds.min_y, center(1, 1).y);
            assert_eq!(wander.bounds.max_y, center(3, 2).y);
            assert_eq!(wander.home, wander.bounds.center());
        }
        other => panic!("expected wander, got {other:?}"),
    }

    // Wrapper variants map to wander flags.
    assert_eq!(
        engine
            .handle_script_command("WanderButAttackOnSight", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(wander.attack_on_sight);
            assert!(!wander.attack_if_provoked_only);
            assert!(!wander.restricted);
        }
        other => panic!("expected wander, got {other:?}"),
    }
    assert_eq!(
        engine
            .handle_script_command("RestrictedWanderButAttackIfProvoked", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(wander.attack_on_sight);
            assert!(wander.attack_if_provoked_only);
            assert!(wander.restricted);
        }
        other => panic!("expected wander, got {other:?}"),
    }

    // Wrapper transitions to attack when a live target is in sight (and
    // respects the provoked gate).
    engine.set_target(a, Some(b)).unwrap();
    engine.run_frames(0.05, 5);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Wander,
        "unprovoked IfProvoked wrapper must keep wandering"
    );
    engine.notify_provoked(a, b).unwrap();
    engine.tick(0.05);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::Attack
    );
    assert_eq!(engine.actor(a).unwrap().target, Some(b));

    // BrigandControl6 is the same restricted wander pattern.
    assert_eq!(
        engine
            .handle_script_command("BrigandControl6", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Wander(wander) => {
            assert!(wander.attack_on_sight);
            assert!(wander.restricted);
        }
        other => panic!("expected wander, got {other:?}"),
    }
}

#[test]
fn ai_follow_attack_move_lookat_and_face_commands() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 2, 2);
    let b = spawn(&mut engine, "B", 2, 12, 2);
    let world = positions();

    assert_eq!(
        engine
            .handle_script_command("Follow", &["A", "B"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(engine.actor(a).unwrap().target, Some(b));
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Follow(follow) => {
            assert_eq!(follow.target, b);
            assert_eq!(follow.stop_distance, 500.0);
        }
        other => panic!("expected follow, got {other:?}"),
    }
    assert_eq!(
        engine
            .handle_script_command("Follow", &["A", "B", "250"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::Follow(follow) => assert_eq!(follow.stop_distance, 250.0),
        other => panic!("expected follow, got {other:?}"),
    }

    // All attack command wrappers map to the expected style.
    let attack_cases = [
        ("AttackDemo", AttackStyle::AttackDemo),
        ("AttackDemo2", AttackStyle::AttackDemo2),
        ("StaticAttack", AttackStyle::StaticAttack),
        ("MeleeAttack", AttackStyle::MeleeAttack),
        ("StaticMeleeAttack", AttackStyle::StaticMeleeAttack),
        ("MeleeAttackBLands", AttackStyle::MeleeAttackBlands),
        (
            "StaticMeleeAttackBlands",
            AttackStyle::StaticMeleeAttackBlands,
        ),
    ];
    for (command, expected_style) in attack_cases {
        assert_eq!(
            engine
                .handle_script_command(command, &["A"], &world)
                .unwrap(),
            CommandOutcome::Applied,
            "command {command}"
        );
        match &engine.actor(a).unwrap().active_controller().unwrap().kind {
            ControllerKind::Attack(attack) => {
                assert_eq!(attack.style, expected_style, "command {command}");
                assert_eq!(attack.style.script_name(), command.to_ascii_lowercase());
                assert_eq!(attack.style.is_static(), expected_style.is_static());
            }
            other => panic!("expected attack for {command}, got {other:?}"),
        }
    }

    // AttackDemo optional target argument sets actor target.
    assert_eq!(
        engine
            .handle_script_command("AttackDemo", &["A", "B"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(engine.actor(a).unwrap().target, Some(b));

    // MoveC / MoveCDir with optional run mode.
    assert_eq!(
        engine
            .handle_script_command("MoveC", &["A", "pEND", "run"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(engine.actor(a).unwrap().target, None);
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::MoveTo(move_to) => {
            assert_eq!(move_to.destination, center(10, 2));
            assert_eq!(move_to.mode.as_deref(), Some("run"));
            assert_eq!(move_to.force_run, Some(true));
        }
        other => panic!("expected move_to, got {other:?}"),
    }
    assert_eq!(
        engine
            .handle_script_command("MoveCDir", &["A", "pSTART", "march"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine.actor(a).unwrap().active_controller().unwrap().kind {
        ControllerKind::MoveTo(move_to) => {
            assert_eq!(move_to.destination, center(2, 2));
            assert_eq!(move_to.force_run, Some(false));
        }
        other => panic!("expected move_to, got {other:?}"),
    }

    // Face turns immediately toward named actor or named position.
    let actor_pos = engine.actor(a).unwrap().position;
    let b_pos = engine.actor(b).unwrap().position;
    assert_eq!(
        engine
            .handle_script_command("Face", &["A", "B"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    let expected = angle_to(actor_pos, b_pos);
    assert!(normalize_angle(engine.actor(a).unwrap().facing - expected).abs() < 1.0e-3);
    let end = center(10, 2);
    assert_eq!(
        engine
            .handle_script_command("Face", &["A", "pEND"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    let expected = angle_to(actor_pos, end);
    assert!(normalize_angle(engine.actor(a).unwrap().facing - expected).abs() < 1.0e-3);

    // LookAtFollow stays active and tracks; non-follow completed after one tick.
    assert_eq!(
        engine
            .handle_script_command("LookAtFollow", &["A", "B"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::LookAt
    );
    engine.tick(0.05);
    assert_eq!(
        engine.actor(a).unwrap().active_label(),
        ControllerLabel::LookAt
    );
    assert_eq!(
        engine
            .handle_script_command("LookAt", &["A", "pEND"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    engine.tick(0.05);
    assert!(engine.actor(a).unwrap().is_idle());
}

#[test]
fn ai_state_flag_commands_freeze_stop_walktype_hit_lock() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 3, 3);
    let world = positions();

    assert_eq!(
        engine
            .handle_script_command("FreezeC", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(engine.actor(a).unwrap().frozen);
    assert_eq!(
        engine
            .handle_script_command("UnFreezeC", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(!engine.actor(a).unwrap().frozen);

    assert_eq!(
        engine
            .handle_script_command("CanBeHit", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(engine.actor(a).unwrap().can_be_hit);
    assert_eq!(
        engine
            .handle_script_command("CannotBeHit", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(!engine.actor(a).unwrap().can_be_hit);

    assert_eq!(
        engine
            .handle_script_command("Lock", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(engine.actor(a).unwrap().locked);
    assert_eq!(
        engine
            .handle_script_command("Unlock", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(!engine.actor(a).unwrap().locked);

    assert_eq!(
        engine
            .handle_script_command("SetWalkType", &["A", "run"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(a).unwrap().walk_mode,
        opensoulbringer::ai::WalkMode::Run
    );
    assert_eq!(
        engine
            .handle_script_command("SetWalkType", &["A", "WALK"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine.actor(a).unwrap().walk_mode,
        opensoulbringer::ai::WalkMode::Walk
    );
    assert!(matches!(
        engine.handle_script_command("SetWalkType", &["A", "fly"], &world),
        Err(AiError::InvalidCommandArguments { .. })
    ));

    assert_eq!(
        engine
            .handle_script_command("MoveC", &["A", "pEND"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(!engine.actor(a).unwrap().is_idle());
    assert_eq!(
        engine
            .handle_script_command("StopC", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(engine.actor(a).unwrap().is_idle());
    assert_eq!(engine.actor(a).unwrap().target, None);
    assert_eq!(engine.actor(a).unwrap().velocity, WorldPoint::ZERO);
}

#[test]
fn ai_add_control_schedules_behind_active_controller() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 1, 1);
    let b = spawn(&mut engine, "B", 2, 4, 1);
    let world = positions();

    assert_eq!(
        engine
            .handle_script_command("Engage", &["A", "B", "80"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert_eq!(
        engine
            .handle_script_command("AddControl", &["A", "AttackDemo"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    {
        let actor = engine.actor(a).unwrap();
        assert_eq!(actor.controllers.len(), 2);
        assert_eq!(actor.active_label(), ControllerLabel::Engage);
        assert_eq!(actor.controllers[1].kind.label(), ControllerLabel::Attack);
    }
    for _ in 0..120 {
        engine.tick(0.05);
        if engine.actor(a).unwrap().is_idle() {
            break;
        }
    }
    let requests = engine.take_attack_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].style, AttackStyle::AttackDemo);
    assert_eq!(requests[0].target, Some(b));
    assert!(engine.actor(a).unwrap().is_idle());
}

#[test]
fn ai_unsupported_and_invalid_script_commands_have_clear_errors() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 1, 1);
    let _ = spawn(&mut engine, "B", 2, 2, 1);
    let world = positions();

    for command in [
        "Capture",
        "Filter",
        "AddFilter",
        "PushControl",
        "PopControl",
        "MoveC_1tel",
        "WaitUntilDamaged",
        "RunAwayFrom",
        "SwitchOnSightOfPlayer",
        "KillC",
    ] {
        match engine.handle_script_command(command, &["A"], &world) {
            Err(AiError::UnsupportedCommand {
                command: name,
                reason,
            }) => {
                assert_eq!(name, command.to_ascii_lowercase());
                assert!(!reason.is_empty(), "reason missing for {command}");
            }
            other => panic!("expected unsupported for {command}, got {other:?}"),
        }
    }
    assert!(is_ai_command("Engage"));
    assert!(is_ai_command("AddControl"));
    assert!(is_ai_command("Capture"));
    assert!(!is_ai_command("Say"));

    assert!(matches!(
        engine.handle_script_command("NotARealAICommand", &["A"], &world),
        Err(AiError::UnknownCommand { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("Engage", &["A"], &world),
        Err(AiError::InvalidCommandArguments { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("Engage", &["ness", "B"], &world),
        Err(AiError::UnknownActorName { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("EngagePoint", &["A", "missing"], &world),
        Err(AiError::UnknownPosition { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("Engage", &["A", "B", "not-a-number"], &world),
        Err(AiError::InvalidCommandArguments { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("Wander", &["A", "2"], &world),
        Err(AiError::InvalidCommandArguments { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("SetWalkType", &["A", "run", "extra"], &world),
        Err(AiError::InvalidCommandArguments { .. })
    ));
    assert!(matches!(
        engine.handle_script_command("FreezeC", &["MISSING"], &world),
        Err(AiError::UnknownActorName { .. })
    ));
    assert_eq!(engine.actor(a).unwrap().script_name, "A");
}

#[test]
fn ai_stop_and_attack_rejection_on_busy_guard_via_script() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 1, 1);
    let _b = spawn(&mut engine, "B", 2, 3, 1);
    let world = positions();
    engine.set_busy_guard(a, true).unwrap();
    assert_eq!(
        engine
            .handle_script_command("AddControl", &["A", "AttackDemo2"], &world)
            .unwrap(),
        CommandOutcome::Rejected(CommandRejectReason::BusyGuard)
    );
    assert!(engine.actor(a).unwrap().is_idle());
    // State-flag commands still work while busy.
    assert_eq!(
        engine
            .handle_script_command("CannotBeHit", &["A"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(!engine.actor(a).unwrap().can_be_hit);
    engine.set_busy_guard(a, false).unwrap();
    assert_eq!(
        engine
            .handle_script_command("Engage", &["A", "B", "50"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    assert!(!engine.actor(a).unwrap().is_idle());
}

#[test]
fn ai_predicates_reflect_actor_flags() {
    let mut engine = new_engine();
    let a = spawn(&mut engine, "A", 1, 2, 2);
    let b = spawn(&mut engine, "B", 2, 8, 2);
    let world = positions();

    assert!(engine.handle_script_predicate("CANBEHIT-A").unwrap());
    assert!(!engine.handle_script_predicate("ISFROZEN-A").unwrap());
    assert!(!engine.handle_script_predicate("LOCKED-A").unwrap());
    assert!(!engine.handle_script_predicate("ISDEAD-A").unwrap());
    assert!(!engine.handle_script_predicate("DAMAGED-A").unwrap());
    assert!(!engine.handle_script_predicate("INCOMBAT-A").unwrap());
    // Missing actors: ISDEAD true (verified), other predicates false.
    assert!(engine.handle_script_predicate("ISDEAD-MISSING").unwrap());
    assert!(!engine.handle_script_predicate("CANBEHIT-MISSING").unwrap());
    assert!(!engine.handle_script_predicate("LOCKED-MISSING").unwrap());

    engine
        .handle_script_command("CannotBeHit", &["A"], &world)
        .unwrap();
    engine
        .handle_script_command("FreezeC", &["A"], &world)
        .unwrap();
    engine
        .handle_script_command("Lock", &["A"], &world)
        .unwrap();
    assert!(!engine.handle_script_predicate("canbehit-a").unwrap());
    assert!(engine.handle_script_predicate("isfrozen-a").unwrap());
    assert!(engine.handle_script_predicate("locked-a").unwrap());

    engine.unfreeze_actor(a).unwrap();
    engine
        .handle_script_command("AttackDemo2", &["A", "B"], &world)
        .unwrap();
    assert!(engine.handle_script_predicate("INCOMBAT-A").unwrap());
    engine.notify_damaged(a, 5).unwrap();
    assert!(engine.handle_script_predicate("DAMAGED-A").unwrap());
    assert!(!engine.handle_script_predicate("INCOMBAT-A").unwrap());
    assert!(engine.actor(a).unwrap().is_idle());

    engine.notify_death(b, 1).unwrap();
    assert!(engine.handle_script_predicate("ISDEAD-B").unwrap());

    assert!(matches!(
        engine.handle_script_predicate("UNKNOWN-A"),
        Err(AiError::UnknownPredicate { .. })
    ));
    assert!(matches!(
        engine.handle_script_predicate("no-dash"),
        Err(AiError::UnknownPredicate { .. })
    ));
    assert!(is_ai_predicate("CANBEHIT-P"));
    assert!(is_ai_predicate("isdead-ASH"));
    assert!(!is_ai_predicate("ONESEC"));
    assert!(!is_ai_predicate("POS-P-item"));
}

trait EngineTestExt {
    fn unfreeze_actor(&mut self, actor: opensoulbringer::ai::ActorId) -> Result<(), AiError>;
}

impl EngineTestExt for AiEngine {
    fn unfreeze_actor(&mut self, actor: opensoulbringer::ai::ActorId) -> Result<(), AiError> {
        self.actor_required_mut(actor)?.frozen = false;
        Ok(())
    }
}

#[test]
fn ai_snapshot_contains_clock_controllers_paths_targets_and_passthrough() {
    let mut engine = new_engine();
    engine.set_save_passthrough(vec![0xDE, 0xAD, 0xBE, 0xEF]);
    let a = spawn(&mut engine, "A", 1, 1, 1);
    let b = spawn(&mut engine, "B", 2, 12, 1);
    let world = positions();

    // EngagePoint toward pEND so an engage path is recorded.
    engine
        .handle_script_command("EngagePoint", &["A", "pEND", "100"], &world)
        .unwrap();
    engine.tick(0.05);
    let snap = engine.snapshot();
    assert_eq!(snap.save_passthrough, vec![0xDE, 0xAD, 0xBE, 0xEF]);
    assert_eq!(snap.actors.len(), 2);
    assert_eq!(snap.actors[0].id, a);
    assert_eq!(snap.actors[1].id, b);
    assert_eq!(snap.clock.frame_index, 1);
    assert_eq!(snap.clock.total_outer_substeps, 1);
    assert_eq!(snap.clock.last_update_order, vec![b, a]);
    assert_eq!(snap.queued_attack_requests, Vec::new());
    let actor_snap = snap.actor(a).unwrap();
    assert_eq!(actor_snap.active_controller, ControllerLabel::Engage);
    assert!(!actor_snap.idle);
    assert!(actor_snap.in_combat);
    match &actor_snap.controllers[0].kind {
        ControllerKind::Engage(engage) => {
            let path = engage
                .movement
                .path()
                .expect("engage path should be stored");
            assert!(!path.waypoints.is_empty());
            assert_eq!(engage.target.point(), center(10, 2));
        }
        other => panic!("expected engage in snapshot, got {other:?}"),
    }
    let stack_snap = snap.controller_stack(a).unwrap();
    assert_eq!(stack_snap.active, ControllerLabel::Engage);
    assert!(!stack_snap.idle);
    assert_eq!(snap.idle_actor_count(), 1);

    // Attack queue appears in snapshots until drained.
    engine
        .handle_script_command("AttackDemo", &["A", "B"], &world)
        .unwrap();
    // Calibrated walk speed (480 units/s) needs several seconds to cross the
    // test grid before the attack windup completes.
    engine.run_frames(0.1, 120);
    let snap = engine.snapshot();
    assert_eq!(snap.queued_attack_requests.len(), 1);
    assert_eq!(
        snap.queued_attack_requests[0].style,
        AttackStyle::AttackDemo
    );
    assert_eq!(engine.take_attack_requests().len(), 1);
    assert!(engine.snapshot().queued_attack_requests.is_empty());
}

#[test]
fn ai_scripted_sequences_are_deterministic_in_snapshots() {
    fn run_sequence() -> opensoulbringer::ai::AiSnapshot {
        let mut engine = new_engine();
        engine.set_save_passthrough(vec![7, 8, 9]);
        let _a = spawn(&mut engine, "A", 1, 4, 4);
        let _b = spawn(&mut engine, "B", 2, 14, 4);
        let world = positions();
        engine
            .handle_script_command("Engage", &["A", "B", "150"], &world)
            .unwrap();
        engine
            .handle_script_command("AddControl", &["A", "AttackDemo2"], &world)
            .unwrap();
        engine.run_frames(0.05, 20);
        engine
            .handle_script_command("FreezeC", &["B"], &world)
            .unwrap();
        engine.tick(0.05);
        engine.snapshot()
    }
    let first = run_sequence();
    let second = run_sequence();
    assert_eq!(first, second);
    assert_eq!(first.clock.frame_index, 21);
    assert_eq!(
        plan_substeps(0.05, 24.0, 16, 64).outer_substeps,
        first.clock.last_outer_substeps
    );
    assert_eq!(first.rng_state, second.rng_state);
}

#[test]
fn movecdir_sets_arrival_facing_while_movec_does_not() {
    let mut engine = new_engine();
    let actor = spawn(&mut engine, "A", 1, 1, 1);
    let world = positions().with_angle("pDIR", center(6, 1), 1.25);

    assert_eq!(
        engine
            .handle_script_command("MoveCDir", &["A", "pDIR"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine
        .actor(actor)
        .unwrap()
        .active_controller()
        .unwrap()
        .kind
    {
        ControllerKind::MoveTo(move_to) => assert_eq!(move_to.face_angle, Some(1.25)),
        other => panic!("expected move_to, got {other:?}"),
    }
    let mut ticks = 0;
    while !engine.actor(actor).unwrap().is_idle() && ticks < 100 {
        engine.tick(0.05);
        ticks += 1;
    }
    let arrived = engine.actor(actor).unwrap();
    assert!(arrived.is_idle(), "MoveCDir must arrive");
    assert!(
        arrived.position.distance(center(6, 1)) <= 70.0 + 0.5,
        "MoveCDir must stop within the arrival radius, got {:?}",
        arrived.position
    );
    assert!(normalize_angle(arrived.facing - 1.25).abs() < 1e-4);

    // MoveC shares the approach movement but leaves facing at the movement
    // direction instead of applying the spos record angle.
    assert_eq!(
        engine
            .handle_script_command("MoveC", &["A", "pDIR"], &world)
            .unwrap(),
        CommandOutcome::Applied
    );
    match &engine
        .actor(actor)
        .unwrap()
        .active_controller()
        .unwrap()
        .kind
    {
        ControllerKind::MoveTo(move_to) => assert_eq!(move_to.face_angle, None),
        other => panic!("expected move_to, got {other:?}"),
    }
}

#[test]
fn ambient_controllers_keep_calibrated_speeds_while_movec_uses_source_speed() {
    let mut engine = new_engine();
    let world = positions();
    let ambient_walk = spawn(&mut engine, "AW", 10, 1, 1);
    let ambient_run = spawn(&mut engine, "AR", 11, 2, 1);
    let script_walk = spawn(&mut engine, "SW", 12, 3, 1);
    let script_run = spawn(&mut engine, "SR", 13, 4, 1);
    let starts = [ambient_walk, ambient_run, script_walk, script_run].map(|id| {
        let position = engine.actor(id).unwrap().position;
        (id, position)
    });

    // Ambient EngagePoint uses the calibrated #112 gameplay speed.
    engine
        .handle_script_command("EngagePoint", &["AW", "pEND", "100"], &world)
        .unwrap();
    engine
        .handle_script_command("SetWalkType", &["AR", "run"], &world)
        .unwrap();
    engine
        .handle_script_command("EngagePoint", &["AR", "pEND", "100"], &world)
        .unwrap();
    // Scripted MoveC/MoveCDir use the source approach-controller speeds.
    engine
        .handle_script_command("MoveC", &["SW", "pEND"], &world)
        .unwrap();
    engine
        .handle_script_command("MoveC", &["SR", "pEND", "run"], &world)
        .unwrap();

    engine.tick(0.1);
    let moved = |id| {
        let start = starts.iter().find(|(actor, _)| *actor == id).unwrap().1;
        engine.actor(id).unwrap().position.distance(start)
    };
    assert!((moved(ambient_walk) - 48.0).abs() < 0.5);
    assert!((moved(ambient_run) - 60.0).abs() < 0.5);
    assert!((moved(script_walk) - 200.0).abs() < 0.5);
    assert!((moved(script_run) - 250.0).abs() < 0.5);
}
