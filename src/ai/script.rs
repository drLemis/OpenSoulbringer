//! Script-facing AI/controller command and predicate handling.
//!
//! These handlers cover the AI-related commands observed in the shipped
//! scripts and mapped in `ghidra/notes/ai-combat.md` and
//! `ghidra/notes/entities.md`. They operate on plain [`AiEngine`] state and
//! never depend on `crate::script`, `crate::entity`, `crate::session`, or
//! `crate::combat`; the VM/session converts its script values to `&str`
//! arguments and supplies named positions through [`ScriptWorld`].
//!
//! Unsupported AI-adjacent commands return [`AiError::UnsupportedCommand`]
//! with a clear reason instead of silently succeeding. Unknown names return
//! [`AiError::UnknownCommand`].

use std::collections::BTreeMap;

use super::actor::{ActorId, WalkMode};
use super::controller::{
    AttackController, AttackPhase, AttackStyle, Controller, ControllerKind, EngageTarget,
    LookAtController, LookAtTarget, MoveToController, MovementState, WANDER_MAX_REFILL_WAYPOINTS,
    WanderController, WanderPhase,
};
use super::engine::AiEngine;
use super::error::AiError;
use super::geometry::{WorldPoint, WorldRect};

/// Result of an accepted script action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandOutcome {
    /// Command changed AI state.
    Applied,
    /// Command was recognized but rejected by a guard.
    Rejected(CommandRejectReason),
}

/// Reason a command was rejected without changing controller state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandRejectReason {
    /// The actor busy guard (`AI+0xb4`) is set.
    BusyGuard,
    /// The actor is dead.
    ActorDead,
}

impl CommandRejectReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BusyGuard => "busy guard",
            Self::ActorDead => "actor dead",
        }
    }
}

/// World hooks needed by AI script commands.
///
/// The session implements this with its `spos.dat`/`tele.dat`/`hexstone.dat`
/// named-position table. `()` is a valid empty implementation.
pub trait ScriptWorld {
    /// Resolve a named map position to world coordinates.
    fn resolve_position(&self, _name: &str) -> Option<WorldPoint> {
        None
    }

    /// Resolve a named map position's facing angle in radians
    /// (`MoveCDir` stores the `spos.dat` record angle as its arrival facing).
    fn resolve_angle(&self, _name: &str) -> Option<f32> {
        None
    }
}

impl ScriptWorld for () {}

/// Simple case-insensitive named-position table (used by tests and sessions).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NamedPositions {
    entries: BTreeMap<String, WorldPoint>,
    angles: BTreeMap<String, f32>,
}

impl NamedPositions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a position under a case-insensitive name.
    pub fn insert(&mut self, name: impl Into<String>, point: WorldPoint) {
        self.entries.insert(name.into().to_ascii_lowercase(), point);
    }

    /// Insert a position with an explicit arrival/facing angle.
    pub fn insert_angle(&mut self, name: impl Into<String>, angle: f32) {
        self.angles.insert(name.into().to_ascii_lowercase(), angle);
    }

    /// Builder-style insert.
    pub fn with(mut self, name: impl Into<String>, point: WorldPoint) -> Self {
        self.insert(name, point);
        self
    }

    /// Builder-style insert with an arrival/facing angle.
    pub fn with_angle(mut self, name: impl Into<String>, point: WorldPoint, angle: f32) -> Self {
        let key = name.into().to_ascii_lowercase();
        self.entries.insert(key.clone(), point);
        self.angles.insert(key, angle);
        self
    }

    pub fn get(&self, name: &str) -> Option<WorldPoint> {
        self.entries.get(&name.to_ascii_lowercase()).copied()
    }

    pub fn get_angle(&self, name: &str) -> Option<f32> {
        self.angles.get(&name.to_ascii_lowercase()).copied()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl ScriptWorld for NamedPositions {
    fn resolve_position(&self, name: &str) -> Option<WorldPoint> {
        self.get(name)
    }

    fn resolve_angle(&self, name: &str) -> Option<f32> {
        self.get_angle(name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// Replace the actor controller stack (direct script command).
    Direct,
    /// Append behind the current stack (`AddControl` emulation).
    Scheduled,
}

/// Predicate prefixes handled by this module.
pub const AI_PREDICATE_PREFIXES: &[&str] = &[
    "CANBEHIT-",
    "ISFROZEN-",
    "LOCKED-",
    "ISDEAD-",
    "DAMAGED-",
    "INCOMBAT-",
];

impl AiEngine {
    /// Execute one AI/controller script command.
    pub fn handle_script_command<W: ScriptWorld + ?Sized>(
        &mut self,
        command: &str,
        args: &[&str],
        world: &W,
    ) -> Result<CommandOutcome, AiError> {
        crate::ai::script::handle_script_command(self, command, args, world)
    }

    /// Evaluate one AI-owned predicate atom.
    pub fn handle_script_predicate(&self, atom: &str) -> Result<bool, AiError> {
        crate::ai::script::handle_script_predicate(self, atom)
    }
}

/// Execute one AI/controller script command.
pub fn handle_script_command<W: ScriptWorld + ?Sized>(
    engine: &mut AiEngine,
    command: &str,
    args: &[&str],
    world: &W,
) -> Result<CommandOutcome, AiError> {
    let command_lower = command.trim().to_ascii_lowercase();
    if let Some(reason) = unsupported_reason(&command_lower) {
        return Err(AiError::UnsupportedCommand {
            command: command_lower,
            reason: reason.to_owned(),
        });
    }
    if command_lower == "addcontrol" {
        if args.len() < 2 {
            return Err(invalid_args(
                &command_lower,
                "expected <actor> <subcommand> [args...]",
            ));
        }
        let actor_id = resolve_actor(engine, args[0])?;
        let subcommand = args[1].trim().to_ascii_lowercase();
        if let Some(reason) = unsupported_reason(&subcommand) {
            return Err(AiError::UnsupportedCommand {
                command: subcommand,
                reason: reason.to_owned(),
            });
        }
        return execute_for_actor(
            engine,
            actor_id,
            &subcommand,
            &args[2..],
            world,
            Placement::Scheduled,
        );
    }
    if !is_supported_command(&command_lower) {
        return Err(AiError::UnknownCommand {
            command: command_lower,
        });
    }
    if args.is_empty() {
        return Err(invalid_args(&command_lower, "missing actor name"));
    }
    let actor_id = resolve_actor(engine, args[0])?;
    execute_for_actor(
        engine,
        actor_id,
        &command_lower,
        &args[1..],
        world,
        Placement::Direct,
    )
}

/// Evaluate one AI-owned predicate atom (`CANBEHIT-<name>`, `ISFROZEN-<name>`,
/// `LOCKED-<name>`, `ISDEAD-<name>`, `DAMAGED-<name>`, `INCOMBAT-<name>`).
pub fn handle_script_predicate(engine: &AiEngine, atom: &str) -> Result<bool, AiError> {
    let lower = atom.trim().to_ascii_lowercase();
    let Some((prefix, name)) = lower.split_once('-') else {
        return Err(AiError::UnknownPredicate {
            atom: atom.to_owned(),
        });
    };
    let name = name.trim();
    match prefix {
        "canbehit" => Ok(engine
            .actor_by_name(name)
            .is_some_and(|actor| actor.can_be_hit)),
        "isfrozen" => Ok(engine.actor_by_name(name).is_some_and(|actor| actor.frozen)),
        "locked" => Ok(engine.actor_by_name(name).is_some_and(|actor| actor.locked)),
        "isdead" => Ok(engine.actor_by_name(name).is_none_or(|actor| !actor.alive)),
        "damaged" => Ok(engine
            .actor_by_name(name)
            .is_some_and(|actor| actor.damaged)),
        "incombat" => Ok(engine
            .actor_by_name(name)
            .is_some_and(|actor| actor.in_combat())),
        _ => Err(AiError::UnknownPredicate {
            atom: atom.to_owned(),
        }),
    }
}

fn is_supported_command(command: &str) -> bool {
    matches!(
        command,
        "engage"
            | "engageandface"
            | "engagepoint"
            | "wander"
            | "wandernotfar"
            | "wanderinrectangle"
            | "wanderbutattackonsight"
            | "wanderbutattackifprovoked"
            | "restrictedwanderbutattackonsight"
            | "restrictedwanderbutattackifprovoked"
            | "brigandcontrol6"
            | "follow"
            | "attackdemo"
            | "attackdemo2"
            | "attackdemoifprovoked"
            | "staticattack"
            | "meleeattack"
            | "staticmeleeattack"
            | "meleeattackblands"
            | "staticmeleeattackblands"
            | "freezec"
            | "unfreezec"
            | "stopc"
            | "setwalktype"
            | "canbehit"
            | "cannotbehit"
            | "lock"
            | "unlock"
            | "face"
            | "lookat"
            | "lookatfollow"
            | "lookatturn"
            | "lookatturnfollow"
            | "movec"
            | "movecdir"
    )
}

fn unsupported_reason(command: &str) -> Option<&'static str> {
    match command {
        "capture" | "tcapture" | "tdcapture" => {
            Some("capture animation sequencing is handled by the session animation layer")
        }
        "delaycontrol"
        | "sequenceloops"
        | "sequencerandomlyselects"
        | "popcontrol"
        | "pushcontrol" => Some(
            "control-sequence wrappers are not modeled; use AddControl or the engine controller-stack API",
        ),
        "filter" | "addfilter" => {
            Some("controller filter wrappers are not modeled; use the engine controller-stack API")
        }
        "waituntildamaged" => Some("blocking script wait is handled by the session scheduler"),
        "runawayfrom" => Some("RunAwayFrom movement is not modeled"),
        "switchonsightofplayer" | "givesightofplayerto" => Some(
            "sight triggers are handled by the session/script G7 layer; use set_target/notify_provoked",
        ),
        "movec_1tel" => Some("teleport/position-linked movement is handled by the session"),
        "killc" | "removec" | "placec" => {
            Some("character lifecycle is handled by the entity store")
        }
        "setscriptflagcontrol" | "synchronizewith" => {
            Some("this control hook is handled by the session script host")
        }
        "spiderattack" | "spideron" | "spiderbite" | "aggressivespider" => {
            Some("special spider behavior is not modeled")
        }
        _ => None,
    }
}

fn execute_for_actor<W: ScriptWorld + ?Sized>(
    engine: &mut AiEngine,
    actor_id: ActorId,
    command: &str,
    args: &[&str],
    world: &W,
    placement: Placement,
) -> Result<CommandOutcome, AiError> {
    match command {
        "engage" | "engageandface" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(command, args, &[1, 2], "expected <actor> <target> [radius]")?;
            let target_name = require_arg(command, args, 0, "target character name")?;
            let target_id = resolve_actor(engine, target_name)?;
            let radius = optional_radius(
                engine,
                command,
                args.get(1).copied(),
                engine.config().default_engage_radius,
            )?;
            let (target_position, target_alive) = {
                let target = engine.actor_required(target_id)?;
                (target.position, target.alive)
            };
            let engage_target = if target_alive {
                if let Some(actor) = engine.actor_mut(actor_id) {
                    actor.target = Some(target_id);
                }
                EngageTarget::Actor {
                    actor: target_id,
                    last_known: target_position,
                }
            } else {
                if let Some(actor) = engine.actor_mut(actor_id) {
                    actor.target = None;
                }
                EngageTarget::Point(target_position)
            };
            let controller = Controller::engage(engage_target, radius, command == "engageandface");
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "engagepoint" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(
                command,
                args,
                &[1, 2],
                "expected <actor> <position> [radius]",
            )?;
            let position_name = require_arg(command, args, 0, "named position")?;
            let point = resolve_position(world, position_name)?;
            let radius = optional_radius(
                engine,
                command,
                args.get(1).copied(),
                engine.config().default_engage_radius,
            )?;
            if let Some(actor) = engine.actor_mut(actor_id) {
                actor.target = None;
            }
            let controller = Controller::engage(EngageTarget::Point(point), radius, false);
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "wander" | "wandernotfar" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            let home = actor_position(engine, actor_id)?;
            let (half_w, half_h) = match args {
                [] => {
                    let radius = engine.config().default_wander_radius;
                    (radius, radius)
                }
                [a, b] => {
                    let a = parse_non_negative_f32(command, "width", a)?;
                    let b = parse_non_negative_f32(command, "height", b)?;
                    (
                        a * super::geometry::WORLD_UNITS_PER_CELL,
                        b * super::geometry::WORLD_UNITS_PER_CELL,
                    )
                }
                _ => {
                    return Err(invalid_args(command, "expected <actor> [<width> <height>]"));
                }
            };
            let bounds = WorldRect::centered(home, half_w, half_h);
            if let Some(actor) = engine.actor_mut(actor_id) {
                actor.target = None;
            }
            let controller = make_wander(
                engine,
                home,
                bounds,
                command == "wandernotfar",
                true,
                false,
                false,
            );
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "wanderinrectangle" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(
                command,
                args,
                &[2],
                "expected <actor> <position1> <position2>",
            )?;
            let first = require_arg(command, args, 0, "first rectangle position")?;
            let second = require_arg(command, args, 1, "second rectangle position")?;
            let a = resolve_position(world, first)?;
            let b = resolve_position(world, second)?;
            let bounds = WorldRect::from_corners(a, b);
            let home = bounds.center();
            if let Some(actor) = engine.actor_mut(actor_id) {
                actor.target = None;
            }
            let controller = make_wander(engine, home, bounds, true, true, false, false);
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "wanderbutattackonsight"
        | "wanderbutattackifprovoked"
        | "restrictedwanderbutattackonsight"
        | "restrictedwanderbutattackifprovoked"
        | "brigandcontrol6" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let home = actor_position(engine, actor_id)?;
            let radius = engine.config().default_wander_radius;
            let bounds = WorldRect::centered(home, radius, radius);
            let if_provoked = command.contains("ifprovoked");
            let restricted = command.contains("restricted") || command == "brigandcontrol6";
            if let Some(actor) = engine.actor_mut(actor_id) {
                actor.target = None;
            }
            let controller = make_wander(engine, home, bounds, restricted, true, true, if_provoked);
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "follow" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(
                command,
                args,
                &[1, 2],
                "expected <actor> <target> [distance]",
            )?;
            let target_name = require_arg(command, args, 0, "target character name")?;
            let target_id = resolve_actor(engine, target_name)?;
            let distance = optional_non_negative_f32(
                command,
                "distance",
                args.get(1).copied(),
                engine.config().default_follow_distance,
            )?;
            if let Some(actor) = engine.actor_mut(actor_id) {
                actor.target = Some(target_id);
            }
            let controller = Controller::follow(target_id, distance);
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "attackdemo"
        | "attackdemo2"
        | "attackdemoifprovoked"
        | "staticattack"
        | "meleeattack"
        | "staticmeleeattack"
        | "meleeattackblands"
        | "staticmeleeattackblands" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            let style = match command {
                "attackdemo" => AttackStyle::AttackDemo,
                "attackdemo2" | "attackdemoifprovoked" => AttackStyle::AttackDemo2,
                "staticattack" => AttackStyle::StaticAttack,
                "meleeattack" => AttackStyle::MeleeAttack,
                "staticmeleeattack" => AttackStyle::StaticMeleeAttack,
                "meleeattackblands" => AttackStyle::MeleeAttackBlands,
                "staticmeleeattackblands" => AttackStyle::StaticMeleeAttackBlands,
                _ => unreachable!("matched attack command"),
            };
            require_arg_count(command, args, &[0, 1], "expected <actor> [target]")?;
            if let Some(target_name) = args.first() {
                let target_id = resolve_actor(engine, target_name)?;
                if let Some(actor) = engine.actor_mut(actor_id) {
                    actor.target = Some(target_id);
                }
            }
            let current_target = engine.actor_required(actor_id)?.target;
            let controller = Controller::new(ControllerKind::Attack(AttackController {
                style,
                target: current_target,
                if_provoked_only: command == "attackdemoifprovoked",
                phase: AttackPhase::Approach,
                timer: 0.0,
                swing_index: 0,
                timing: None,
                movement: MovementState::new(),
            }));
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "movec" | "movecdir" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(command, args, &[1, 2], "expected <actor> <position> [mode]")?;
            let position_name = require_arg(command, args, 0, "named position")?;
            let destination = resolve_position(world, position_name)?;
            let mode = args.get(1).map(|value| (*value).to_owned());
            let force_run = mode
                .as_deref()
                .map(|value| {
                    if value.eq_ignore_ascii_case("run") {
                        Some(true)
                    } else if value.eq_ignore_ascii_case("walk")
                        || value.eq_ignore_ascii_case("march")
                        || value.eq_ignore_ascii_case("back")
                    {
                        Some(false)
                    } else {
                        None
                    }
                })
                .flatten();
            let face_angle = if command == "movecdir" {
                world
                    .resolve_angle(position_name)
                    .filter(|angle| angle.is_finite())
            } else {
                None
            };
            if let Some(actor) = engine.actor_mut(actor_id) {
                actor.target = None;
            }
            let controller = Controller::new(ControllerKind::MoveTo(MoveToController {
                destination,
                mode,
                force_run,
                face_angle,
                movement: MovementState::new(),
            }));
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "face" => {
            require_arg_count(command, args, &[1], "expected <actor> <target>")?;
            let target_name = require_arg(command, args, 0, "target name")?;
            let point = resolve_target_point(engine, world, target_name)?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.face_point(point);
            Ok(CommandOutcome::Applied)
        }
        "lookat" | "lookatfollow" | "lookatturn" | "lookatturnfollow" => {
            if let Some(rejected) = check_controller_guard(engine, actor_id)? {
                return Ok(rejected);
            }
            require_arg_count(command, args, &[1], "expected <actor> <target>")?;
            let target_name = require_arg(command, args, 0, "target name")?;
            let target = if let Some(target_id) = engine.find_actor_by_name(target_name) {
                LookAtTarget::Actor(target_id)
            } else {
                let point = resolve_position(world, target_name)?;
                LookAtTarget::Point(point)
            };
            let follow = command.contains("follow");
            let turn = command.contains("turn");
            let controller = Controller::new(ControllerKind::LookAt(LookAtController {
                target,
                follow,
                turn,
            }));
            install(engine, actor_id, controller, placement)?;
            Ok(CommandOutcome::Applied)
        }
        "freezec" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.frozen = true;
            actor.velocity = WorldPoint::ZERO;
            Ok(CommandOutcome::Applied)
        }
        "unfreezec" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.frozen = false;
            Ok(CommandOutcome::Applied)
        }
        "stopc" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.controllers.clear();
            actor.target = None;
            actor.velocity = WorldPoint::ZERO;
            Ok(CommandOutcome::Applied)
        }
        "setwalktype" => {
            require_arg_count(command, args, &[1], "expected <actor> <walk|run>")?;
            let token = require_arg(command, args, 0, "walk mode (walk or run)")?;
            let mode = WalkMode::parse(token)
                .ok_or_else(|| invalid_args(command, format!("unknown walk mode '{token}'")))?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.walk_mode = mode;
            Ok(CommandOutcome::Applied)
        }
        "canbehit" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.can_be_hit = true;
            Ok(CommandOutcome::Applied)
        }
        "cannotbehit" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.can_be_hit = false;
            Ok(CommandOutcome::Applied)
        }
        "lock" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.locked = true;
            Ok(CommandOutcome::Applied)
        }
        "unlock" => {
            require_arg_count(command, args, &[0], "expected <actor>")?;
            let actor = engine.actor_required_mut(actor_id)?;
            actor.locked = false;
            Ok(CommandOutcome::Applied)
        }
        _ => Err(AiError::UnknownCommand {
            command: command.to_owned(),
        }),
    }
}

fn make_wander(
    engine: &AiEngine,
    home: WorldPoint,
    bounds: WorldRect,
    restricted: bool,
    return_home: bool,
    attack_on_sight: bool,
    attack_if_provoked_only: bool,
) -> Controller {
    Controller::new(ControllerKind::Wander(WanderController {
        home,
        bounds,
        restricted,
        return_home,
        pause_seconds: engine.config().wander_pause_seconds,
        attack_on_sight,
        attack_if_provoked_only,
        phase: WanderPhase::WaitingAtHome,
        cycle: 0,
        destination: None,
        wait_remaining: 0.0,
        path_length_threshold: 0.0,
        path_distance: 0.0,
        max_refill_waypoints: WANDER_MAX_REFILL_WAYPOINTS,
        movement: MovementState::new(),
    }))
}

fn install(
    engine: &mut AiEngine,
    actor_id: ActorId,
    controller: Controller,
    placement: Placement,
) -> Result<(), AiError> {
    match placement {
        Placement::Direct => engine.replace_controller(actor_id, controller),
        Placement::Scheduled => engine.schedule_controller(actor_id, controller),
    }
}

fn check_controller_guard(
    engine: &AiEngine,
    actor_id: ActorId,
) -> Result<Option<CommandOutcome>, AiError> {
    let actor = engine.actor_required(actor_id)?;
    if !actor.alive {
        return Ok(Some(CommandOutcome::Rejected(
            CommandRejectReason::ActorDead,
        )));
    }
    if actor.busy_guard {
        return Ok(Some(CommandOutcome::Rejected(
            CommandRejectReason::BusyGuard,
        )));
    }
    Ok(None)
}

fn resolve_actor(engine: &AiEngine, name: &str) -> Result<ActorId, AiError> {
    engine
        .find_actor_by_name(name)
        .ok_or_else(|| AiError::UnknownActorName {
            name: name.to_owned(),
        })
}

fn resolve_position<W: ScriptWorld + ?Sized>(world: &W, name: &str) -> Result<WorldPoint, AiError> {
    world
        .resolve_position(name)
        .ok_or_else(|| AiError::UnknownPosition {
            name: name.to_owned(),
        })
}

fn resolve_target_point<W: ScriptWorld + ?Sized>(
    engine: &AiEngine,
    world: &W,
    name: &str,
) -> Result<WorldPoint, AiError> {
    if let Some(actor) = engine.actor_by_name(name) {
        return Ok(actor.position);
    }
    world
        .resolve_position(name)
        .ok_or_else(|| AiError::UnknownTargetName {
            name: name.to_owned(),
        })
}

fn actor_position(engine: &AiEngine, actor_id: ActorId) -> Result<WorldPoint, AiError> {
    Ok(engine.actor_required(actor_id)?.position)
}

fn require_arg<'a>(
    command: &str,
    args: &'a [&'a str],
    index: usize,
    label: &str,
) -> Result<&'a str, AiError> {
    args.get(index)
        .copied()
        .ok_or_else(|| invalid_args(command, format!("missing argument {index} ({label})")))
}

fn optional_radius(
    engine: &AiEngine,
    command: &str,
    token: Option<&str>,
    default: f32,
) -> Result<f32, AiError> {
    let Some(token) = token else {
        return Ok(default);
    };
    let value = parse_non_negative_f32(command, "radius", token)?;
    let _ = engine;
    Ok(value)
}

fn optional_non_negative_f32(
    command: &str,
    label: &str,
    token: Option<&str>,
    default: f32,
) -> Result<f32, AiError> {
    match token {
        None => Ok(default),
        Some(token) => parse_non_negative_f32(command, label, token),
    }
}

fn parse_non_negative_f32(command: &str, label: &str, token: &str) -> Result<f32, AiError> {
    let value: f32 = token
        .trim()
        .parse()
        .map_err(|_| invalid_args(command, format!("{label} '{token}' is not a number")))?;
    if !value.is_finite() || value < 0.0 {
        return Err(invalid_args(
            command,
            format!("{label} '{token}' must be a finite non-negative number"),
        ));
    }
    Ok(value)
}

fn invalid_args(command: &str, message: impl Into<String>) -> AiError {
    AiError::InvalidCommandArguments {
        command: command.to_owned(),
        message: message.into(),
    }
}

fn require_arg_count(
    command: &str,
    args: &[&str],
    allowed: &[usize],
    usage: &str,
) -> Result<(), AiError> {
    if allowed.contains(&args.len()) {
        Ok(())
    } else {
        Err(invalid_args(
            command,
            format!("{usage}; got {} argument(s) after the actor", args.len()),
        ))
    }
}

/// Helper for sessions that need to check whether a predicate atom is
/// AI-owned before routing it to another handler.
pub fn is_ai_predicate(atom: &str) -> bool {
    let upper = atom.trim();
    AI_PREDICATE_PREFIXES.iter().any(|prefix| {
        upper.len() >= prefix.len() && upper[..prefix.len()].eq_ignore_ascii_case(prefix)
    })
}

/// Helper for sessions that need to check whether an action command is
/// handled or explicitly rejected by this module.
pub fn is_ai_command(command: &str) -> bool {
    let lower = command.trim().to_ascii_lowercase();
    lower == "addcontrol" || is_supported_command(&lower) || unsupported_reason(&lower).is_some()
}

/// Convenience overload using no named positions.
pub fn handle_script_command_without_world(
    engine: &mut AiEngine,
    command: &str,
    args: &[&str],
) -> Result<CommandOutcome, AiError> {
    handle_script_command(engine, command, args, &())
}
