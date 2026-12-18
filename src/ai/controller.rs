//! Controller objects and their plain state.
//!
//! The original stores one active controller pointer at `actor+0x130`;
//! wrappers hold the previous controller at `+0x08` in a 0x10-byte object
//! (`AI+0x1b4`) and pop/push helpers manipulate `actor+0x130` directly
//! (`AI+0x1cc`, `AI+0x1d0`, `AI+0x1d8`). This module models that as an
//! execution-ordered stack: index `0` is active, a regular `push` puts the new
//! controller at the front, and a pop reveals the next controller.

use super::actor::ActorId;
use super::geometry::{WorldPoint, WorldRect};
use super::nav::Path;

/// Short controller label for snapshots, logs, and renderer overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControllerLabel {
    Idle,
    Engage,
    Wander,
    Follow,
    Attack,
    MoveTo,
    LookAt,
}

impl ControllerLabel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Engage => "engage",
            Self::Wander => "wander",
            Self::Follow => "follow",
            Self::Attack => "attack",
            Self::MoveTo => "move_to",
            Self::LookAt => "look_at",
        }
    }
}

/// Path state shared by movement controllers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MovementState {
    /// Most recently computed path.
    pub path: Option<Path>,
    /// Goal point for which the path or failure was computed.
    pub goal: Option<WorldPoint>,
    /// Index into `path.waypoints` for the next cell-center waypoint.
    pub next_waypoint: usize,
    /// True when the last path query failed (unreachable/blocked) for `goal`.
    pub path_failed: bool,
}

impl MovementState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear the path and failure state (for example on arrival or when
    /// switching to a new destination).
    pub fn reset(&mut self) {
        self.path = None;
        self.goal = None;
        self.next_waypoint = 0;
        self.path_failed = false;
    }

    /// Current path for snapshots/readers.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_ref()
    }
}

/// Target of an engage controller.
#[derive(Debug, Clone, PartialEq)]
pub enum EngageTarget {
    /// Track a live actor; if it dies/lost, fall back to `last_known`
    /// (`Engage` command falls back to target position like `EngagePoint`).
    Actor {
        actor: ActorId,
        last_known: WorldPoint,
    },
    /// Move to a point (`EngagePoint`).
    Point(WorldPoint),
}

impl EngageTarget {
    /// Current target point.
    pub fn point(&self) -> WorldPoint {
        match self {
            Self::Actor { last_known, .. } => *last_known,
            Self::Point(point) => *point,
        }
    }

    /// Target actor when the engage tracks an actor.
    pub fn actor(&self) -> Option<ActorId> {
        match self {
            Self::Actor { actor, .. } => Some(*actor),
            Self::Point(_) => None,
        }
    }
}

/// Constants confirmed from the controller constructors and update paths.
/// Engage/Wander path requests use a `100.0` grid margin; Engage's base
/// arrival threshold is `70.0`. Wander refills at most 10 waypoints per path
/// request. Follow thresholds are squared distances `750^2` (normal) and
/// `1000^2` (long-range flag).
pub const ENGAGE_PATH_MARGIN: f32 = 100.0;
pub const ENGAGE_BASE_ARRIVAL: f32 = 70.0;
pub const WANDER_PATH_MARGIN: f32 = 100.0;
pub const WANDER_MAX_REFILL_WAYPOINTS: u32 = 10;
pub const FOLLOW_RANGE_NORMAL: f32 = 750.0;
pub const FOLLOW_RANGE_LONG: f32 = 1000.0;
/// Restricted-wander wrapper thresholds from EXE `0x5cafa0` / `0x5cac20`
/// (`AI+0x1b8` with `350.0` and `2800.0`, or `3938.0` for the attack arm).
/// The wrapper spawns an Engage back toward the stored origin when farther
/// than the trigger and releases it inside the return radius.
pub const RESTRICTED_WANDER_RETURN_DISTANCE: f32 = 350.0;
pub const RESTRICTED_WANDER_LEASH_DISTANCE: f32 = 2800.0;
pub const RESTRICTED_ATTACK_LEASH_DISTANCE: f32 = 3938.0;
/// Attack wrapper `0x1007c54c` (`FUN_1002b550`) thresholds installed by
/// `FUN_10004940` and the other attack commands: `+0x10 = 1200.0f`,
/// `+0x14 = 2500.0f`, `+0x18 = 2500.0f`; the cooldown timer is reset to
/// `FUN_1005c5f0(1100.0) + 2500.0`.
pub const ATTACK_APPROACH_EXIT_DISTANCE: f32 = 1200.0;
pub const ATTACK_APPROACH_START_DISTANCE: f32 = 2500.0;
pub const ATTACK_COOLDOWN_BASE: f32 = 2500.0;
pub const ATTACK_COOLDOWN_JITTER: f32 = 1100.0;

/// Engage/approach controller (`0xa0` bytes, constructor `0x10020890`).
///
/// Approximated high-level behavior: approach the target until within
/// `radius`, face the target, then complete and return to idle. The original
/// controller uses path helpers (`FUN_10020a40`, `FUN_1001b1b0`,
/// `FUN_10062030`) with arrival thresholds `70.0f` and `0.349...`.
#[derive(Debug, Clone, PartialEq)]
pub struct EngageController {
    pub target: EngageTarget,
    /// Arrival radius in world units (script argument; `500.0` default).
    pub radius: f32,
    /// Face target on arrival (`EngageAndFace`).
    pub face_on_arrival: bool,
    /// Path search margin (`0x10020a40` passes `100.0`).
    pub path_margin: f32,
    /// Destination cell `+0x84/+0x86` (clamped to map bounds in original).
    pub destination_cell: Option<(u16, u16)>,
    /// Path-failed flag `+0x88` (also tracked in `movement.path_failed`).
    pub path_failed_flag: bool,
    /// Wait flag `+0x8c`.
    pub wait_flag: bool,
    /// Path distance/time value `+0x90/+0x94`.
    pub path_distance: f32,
    pub movement: MovementState,
}

/// Phase of a wander controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WanderPhase {
    MovingToTarget,
    WaitingAtTarget,
    ReturningHome,
    WaitingAtHome,
    Blocked,
}

/// Wander controller (`0x98` bytes, constructor `0x100210d0`, `AI+0x188` and
/// rectangle wrapper `AI+0x1b8`).
///
/// The exact fields `+0x80..+0x90` are open. This approximation picks
/// deterministic cell targets inside `bounds` using the engine PRNG, walks to
/// them, pauses, returns home, and repeats. `attack_on_sight` models the
/// `WanderButAttackOnSight` / `...IfProvoked` wrappers.
#[derive(Debug, Clone, PartialEq)]
pub struct WanderController {
    /// Home point captured at command time (or rectangle center for
    /// `WanderInRectangle`).
    pub home: WorldPoint,
    /// Area bounds for wander targets.
    pub bounds: WorldRect,
    /// Restricted wander wrapper flag (`RestrictedWanderButAttack...`).
    pub restricted: bool,
    /// Return to `home` after each target (`WanderNotFar` approximation).
    pub return_home: bool,
    /// Pause duration after arrival.
    pub pause_seconds: f32,
    /// Attack when a target is visible (`WanderButAttackOnSight` family).
    pub attack_on_sight: bool,
    /// Only attack when `actor.provoked` is true (`...IfProvoked` family).
    pub attack_if_provoked_only: bool,
    pub phase: WanderPhase,
    /// Number of completed targets.
    pub cycle: u32,
    /// Current movement destination.
    pub destination: Option<WorldPoint>,
    /// Remaining pause timer while waiting/blocked.
    pub wait_remaining: f32,
    /// Path length threshold `+0x88` / total distance `+0x8c` from
    /// `0x10021220` (`+0x8c > +0x78` clamps to `+0x78`).
    pub path_length_threshold: f32,
    pub path_distance: f32,
    /// Maximum waypoints refilled per path request (`0x10021220` loops up to
    /// 10 times).
    pub max_refill_waypoints: u32,
    pub movement: MovementState,
}

/// Follow controller (`AI+0x144`, constructor `0x10022fa0`).
///
/// Stores the target actor and the 500-unit follow distance passed by the
/// script helper. Original stores the target name string; this model resolves
/// the name once to an actor ID and treats a missing/dead target as lost.
#[derive(Debug, Clone, PartialEq)]
pub struct FollowController {
    pub target: ActorId,
    /// Desired stop distance in world units (`500.0` from `AI+0x144`).
    pub stop_distance: f32,
    /// Original `+0x48` flag: false uses the `750^2` threshold, true uses
    /// `1000^2` (`0x10023b00`).
    pub long_range: bool,
    /// Whether the follower is currently inside the activation radius
    /// (`+0x48` is set to 1 and the path/approach controller is dropped).
    pub within_range: bool,
    pub movement: MovementState,
}

impl FollowController {
    /// Squared activation threshold (`750^2` or `1000^2`).
    pub const fn activation_threshold_sq(&self) -> f32 {
        if self.long_range {
            FOLLOW_RANGE_LONG * FOLLOW_RANGE_LONG
        } else {
            FOLLOW_RANGE_NORMAL * FOLLOW_RANGE_NORMAL
        }
    }
}

/// Attack command variants (`AI+0x124`, `+0x128`, `+0x2d0`, `+0x2d4`,
/// `+0x2e8`, `+0x358`, `+0x35c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttackStyle {
    AttackDemo,
    AttackDemo2,
    StaticAttack,
    MeleeAttack,
    StaticMeleeAttack,
    MeleeAttackBlands,
    StaticMeleeAttackBlands,
}

impl AttackStyle {
    /// Lower-case script command name.
    pub fn script_name(self) -> &'static str {
        match self {
            Self::AttackDemo => "attackdemo",
            Self::AttackDemo2 => "attackdemo2",
            Self::StaticAttack => "staticattack",
            Self::MeleeAttack => "meleeattack",
            Self::StaticMeleeAttack => "staticmeleeattack",
            Self::MeleeAttackBlands => "meleeattackblands",
            Self::StaticMeleeAttackBlands => "staticmeleeattackblands",
        }
    }

    /// Static variants never move toward their target.
    pub fn is_static(self) -> bool {
        matches!(
            self,
            Self::StaticAttack | Self::StaticMeleeAttack | Self::StaticMeleeAttackBlands
        )
    }

    /// Looping variants repeat after cooldown; single variants finish after
    /// one attack request. This is an approximation: the attack setup
    /// allocates cooldown/capture objects with 1200 ms and 2500 ms constants,
    /// and the exact per-variant loop condition is open.
    pub fn loops(self) -> bool {
        !matches!(self, Self::AttackDemo | Self::StaticAttack)
    }
}

/// Phase of an attack controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackPhase {
    Approach,
    Windup,
    Recover,
}

/// Data-derived attack timing shared from the session's decoded action profile
/// into the AI attack controller. When absent, the AI controller uses the
/// configurable fallback fields on [`super::AiConfig`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AiAttackTiming {
    pub action_id: Option<i32>,
    pub frame_index: u16,
    pub windup_seconds: f32,
    pub active_seconds: f32,
    pub recovery_seconds: f32,
    pub cooldown_seconds: f32,
    pub range: f32,
}

/// Attack controller installed by the seven attack commands.
///
/// Approximated behavior: if a target exists, non-static variants approach
/// until within `attack_range`; wind up; emit an [`super::engine::AttackRequest`];
/// then either finish (single variants) or enter cooldown and repeat (looping
/// variants). Static variants wait for a target in range and swing without
/// moving; a controller with no target swings at its current facing.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackController {
    pub style: AttackStyle,
    /// Target actor captured from `actor.target` or the optional attack-command
    /// target argument.
    pub target: Option<ActorId>,
    /// `AttackDemoIfProvoked` gate.
    pub if_provoked_only: bool,
    pub phase: AttackPhase,
    /// Current windup/cooldown timer.
    pub timer: f32,
    /// Monotonic swing counter for emitted requests.
    pub swing_index: u32,
    /// Decoded action timing when the session resolved an action profile.
    pub timing: Option<AiAttackTiming>,
    pub movement: MovementState,
}

/// Movement controller for `MoveC` / `MoveCDir` (`AI+0xf4`, `+0xf8`).
///
/// Both commands install the original Engage-style approach controller and
/// share path/direct-segment movement. `MoveCDir` additionally stores the named
/// point's record angle and turns the actor to that angle on arrival
/// (`AI+0xf8` writes controller `+0x68/+0x6c`; `MoveC` `AI+0xf4` does not).
#[derive(Debug, Clone, PartialEq)]
pub struct MoveToController {
    pub destination: WorldPoint,
    /// Original third-token mode string (for example `run`, `march`, `back`).
    pub mode: Option<String>,
    /// `Some(true)` forces run speed, `Some(false)` forces walk speed,
    /// `None` uses the actor walk mode.
    pub force_run: Option<bool>,
    /// Arrival facing angle in radians (`MoveCDir` only).
    pub face_angle: Option<f32>,
    pub movement: MovementState,
}

/// Target of a look-at controller.
#[derive(Debug, Clone, PartialEq)]
pub enum LookAtTarget {
    Actor(ActorId),
    Point(WorldPoint),
}

/// Look-at controller for `LookAt`, `LookAtFollow`, `LookAtTurn`, and
/// `LookAtTurnFollow` (`0x615A4C` helpers; internals open).
///
/// Non-follow variants set facing once and complete; follow variants keep
/// facing the moving target while active.
#[derive(Debug, Clone, PartialEq)]
pub struct LookAtController {
    pub target: LookAtTarget,
    /// Re-read the target actor position every tick.
    pub follow: bool,
    /// Turn body/facing (`...Turn` variants); this model always updates the
    /// actor facing because head-look state does not exist separately.
    pub turn: bool,
}

/// Controller kind, one variant per script-installed behavior.
#[derive(Debug, Clone, PartialEq)]
pub enum ControllerKind {
    /// Implicit idle marker; never stays on the stack (an explicit Idle
    /// controller completes on the next tick).
    Idle,
    Engage(EngageController),
    Wander(WanderController),
    Follow(FollowController),
    Attack(AttackController),
    MoveTo(MoveToController),
    LookAt(LookAtController),
}

impl ControllerKind {
    /// Short label.
    pub fn label(&self) -> ControllerLabel {
        match self {
            Self::Idle => ControllerLabel::Idle,
            Self::Engage(_) => ControllerLabel::Engage,
            Self::Wander(_) => ControllerLabel::Wander,
            Self::Follow(_) => ControllerLabel::Follow,
            Self::Attack(_) => ControllerLabel::Attack,
            Self::MoveTo(_) => ControllerLabel::MoveTo,
            Self::LookAt(_) => ControllerLabel::LookAt,
        }
    }
}

/// Stackable controller instance with audit fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    pub kind: ControllerKind,
    /// Engine frame index when the controller was installed.
    pub created_frame: u64,
    /// Time elapsed while active on the stack, in seconds.
    pub elapsed: f32,
}

impl Controller {
    pub fn new(kind: ControllerKind) -> Self {
        Self {
            kind,
            created_frame: 0,
            elapsed: 0.0,
        }
    }

    pub fn idle() -> Self {
        Self::new(ControllerKind::Idle)
    }

    pub fn engage(target: EngageTarget, radius: f32, face_on_arrival: bool) -> Self {
        let destination_cell = target.point().to_cell().map(|cell| {
            (
                cell.x.min(u16::MAX as u32) as u16,
                cell.y.min(u16::MAX as u32) as u16,
            )
        });
        Self::new(ControllerKind::Engage(EngageController {
            target,
            radius,
            face_on_arrival,
            path_margin: ENGAGE_PATH_MARGIN,
            destination_cell,
            path_failed_flag: false,
            wait_flag: false,
            path_distance: 0.0,
            movement: MovementState::new(),
        }))
    }

    pub fn follow(target: ActorId, stop_distance: f32) -> Self {
        Self::new(ControllerKind::Follow(FollowController {
            target,
            stop_distance,
            long_range: false,
            within_range: false,
            movement: MovementState::new(),
        }))
    }

    pub fn attack(style: AttackStyle, target: Option<ActorId>) -> Self {
        Self::new(ControllerKind::Attack(AttackController {
            style,
            target,
            if_provoked_only: false,
            phase: AttackPhase::Approach,
            timer: 0.0,
            swing_index: 0,
            timing: None,
            movement: MovementState::new(),
        }))
    }
}
