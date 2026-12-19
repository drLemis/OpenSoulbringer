//! Deterministic AI engine: clock, dt substep splitting, actor loop, hooks.
//!
//! # Verified tick shape
//!
//! `AI+0x10` (`0x10002da0`) receives `(ai, mapHandle, dt)`:
//!
//! 1. Optional fixed-dt override (`DAT_10085b4c`/`DAT_10085b50`).
//! 2. Add `dt` to the double timer at `context+0x10`.
//! 3. Choose outer substep count from `dt` using the test
//!    `context+0x24 < 2 * (step * 120.0f)` and the `0.1` double constant.
//! 4. Repeat outer substeps, and inside each outer substep repeat inner
//!    substeps computed from `step` and `0.1`, calling the simulation step
//!    `FUN_1001a4b0(map, step2)`.
//!
//! The exact meaning of `context+0x24` and the actor-list order inside
//! `map+0x3c` are open. This implementation:
//!
//! - Uses `context_0x24 = 24.0` by default, which makes the verified test
//!   stop at an outer step of `0.1` seconds (`2 * 0.1 * 120 = 24`).
//! - Splits each outer step into inner substeps of at most `0.1` seconds.
//! - Updates actors in newest-first / reverse-insertion order, matching
//!   `FUN_10038830` prepending each node to `map+0x3c`/`map+0x54` and
//!   `FUN_1001a4b0` walking from the list head. Normal monotonic spawns map to
//!   descending [`ActorId`]; explicit restore order is tracked separately so
//!   the update list always reflects insertion order.

use std::collections::BTreeMap;
use std::fmt;

use super::actor::{ActorId, ActorKind, ActorSpawn, AiActor, CharacterRef, WalkMode};
use super::controller::{
    AiAttackTiming, AttackController, AttackPhase, AttackStyle, Controller, ControllerKind,
    ControllerLabel, EngageController, EngageTarget, FollowController, LookAtController,
    LookAtTarget, MoveToController, MovementState, RESTRICTED_WANDER_LEASH_DISTANCE,
    RESTRICTED_WANDER_RETURN_DISTANCE, WanderController, WanderPhase,
};
use super::error::AiError;
use super::geometry::{GridCoord, WORLD_UNITS_PER_CELL, WorldPoint, angle_to, normalize_angle};
use super::nav::{NavGrid, PathProvider};
use super::snapshot::{ActorSnapshot, AiSnapshot};

/// Double constant at `0x1007c498` (`0.1`).
pub const ACP_SUBSTEP_CONSTANT: f64 = 0.1;
/// Float constant at `0x1007c4a0` (`120.0f`).
pub const ACP_SUBSTEP_RATE: f32 = 120.0;
/// Default approximation for the open `context+0x24` value.
pub const DEFAULT_CONTEXT_0X24: f32 = 24.0;
/// Default maximum outer substeps per frame (safety clamp; original loop is
/// open at extreme dt values).
pub const DEFAULT_MAX_OUTER_SUBSTEPS: u32 = 16;
/// Default maximum inner substeps per outer substep (safety clamp).
pub const DEFAULT_MAX_INNER_SUBSTEPS: u32 = 64;

const WAYPOINT_EPSILON: f32 = 0.25;
const ARRIVAL_EPSILON: f32 = 0.01;

/// Exact `AI+0xb4` busy guard formula (`FUN_100046e0` / `0x100046e0`):
/// `if actor[0x114] == 0 { return actor[0] } else { return actor[0x98] == 0 }`.
pub const fn original_busy_guard_with_root(field_0: u32, field_114: u32, field_98: u32) -> bool {
    if field_114 == 0 {
        field_0 != 0
    } else {
        field_98 == 0
    }
}

/// Two-field convenience wrapper preserved for public API compatibility;
/// equivalent to `original_busy_guard_with_root(0, field_114, field_98)`.
pub const fn original_busy_guard(field_114: u32, field_98: u32) -> bool {
    original_busy_guard_with_root(0, field_114, field_98)
}

/// Tunable AI parameters. Defaults match constants confirmed in
/// `ghidra/notes/ai-combat.md` where known, and are marked approximations
/// where the original value is open.
#[derive(Debug, Clone, PartialEq)]
pub struct AiConfig {
    /// Seed for the deterministic wander PRNG.
    pub seed: u64,
    /// Fixed `dt` override (`DAT_10085b4c`/`DAT_10085b50`). When `Some`, the
    /// value passed to [`AiEngine::tick`] is ignored.
    pub forced_dt: Option<f32>,
    /// Approximation of the open `context+0x24` field used by the outer
    /// substep test.
    pub context_0x24: f32,
    /// Safety cap for outer substeps per frame.
    pub max_outer_substeps: u32,
    /// Safety cap for inner substeps per outer substep.
    pub max_inner_substeps: u32,
    /// Walk speed in world units per second at the 100 ms session tick.
    ///
    /// The original controller factor is `2000.0f` (`0x1007d974`); calibrated
    /// by `0.24` to `480.0` units/s (`48` units/tick) for issue #112 so normal
    /// NPC walking matches the calibrated player walk speed and does not sprint.
    pub walk_speed: f32,
    /// Run speed in world units per second at the 100 ms session tick.
    ///
    /// The original controller factor is `2500.0f` (`0x1007d978`); the
    /// calibrated ambient default is `600.0` units/s (`60` units/tick) for
    /// issue #112, preserving the source 1.25 walk:run ratio.
    pub run_speed: f32,
    /// Scripted `MoveC`/`MoveCDir` walk speed in world units per second.
    ///
    /// `MoveC`/`MoveCDir` install the original approach controller, whose base
    /// walk factor is `2000.0f` (`0x1007d974`) times the actor scale (default
    /// `1.0`). Issue #122 keeps this source speed separate from the calibrated
    /// ambient AI speed so cutscene markpoint walks are not slowed by the
    /// #112 gameplay pacing scale.
    pub scripted_walk_speed: f32,
    /// Scripted `MoveC`/`MoveCDir` run speed in world units per second.
    ///
    /// Source base run factor `2500.0f` (`0x1007d978`), preserving the 1.25
    /// source walk:run ratio for `MoveC ... run` and `SetWalkType ... run`.
    pub scripted_run_speed: f32,
    /// Global speed scale (`[DAT_100a5c00+0x1c]` in the original speed
    /// formulas; default `1.0`).
    pub speed_scale: f32,
    /// Arrival radius used by movement controllers (`70.0f` threshold
    /// observed in base controller update `0x100201f0`).
    pub arrival_radius: f32,
    /// Default `Engage` / `EngagePoint` radius (scripts pass explicit values;
    /// `500.0` is the observed `Follow` and common default).
    pub default_engage_radius: f32,
    /// Default `Follow` distance (`AI+0x144` passes `500.0f`).
    pub default_follow_distance: f32,
    /// Default wander half-extent radius (approximation; `2` tiles).
    pub default_wander_radius: f32,
    /// Pause between wander legs (approximation).
    pub wander_pause_seconds: f32,
    /// Fallback wind-up before an attack request when no decoded
    /// [`crate::combat::AttackActionProfile`] was attached to the controller.
    /// Decoded action timing supplies `AiAttackTiming::windup_seconds` when
    /// available; `0.4` remains the documented legacy fallback used only for
    /// synthetic/scripted attacks without action data (the original model
    /// animation keyframes are open).
    pub attack_windup_seconds: f32,
    /// Fallback cooldown after a looping moving attack when no decoded action
    /// profile is attached. `1.2` remains the documented legacy fallback; the
    /// verified wrapper base cooldown is `2500 ms`.
    pub attack_cooldown_seconds: f32,
    /// Fallback cooldown after a looping static attack (verified wrapper base
    /// `2500 ms`).
    pub static_attack_cooldown_seconds: f32,
    /// Shared fallback melee reach used for attack approach and requests when
    /// no decoded action range is attached (the original per-class collision
    /// shape is open; see `combat::spatial::MELEE_ATTACK_REACH`).
    pub attack_range: f32,
    /// Sight range for `WanderButAttackOnSight` wrappers (open).
    pub sight_range: f32,
    /// Replan path when the goal moves farther than this (approximation).
    pub path_replan_distance: f32,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            seed: 0,
            forced_dt: None,
            context_0x24: DEFAULT_CONTEXT_0X24,
            max_outer_substeps: DEFAULT_MAX_OUTER_SUBSTEPS,
            max_inner_substeps: DEFAULT_MAX_INNER_SUBSTEPS,
            walk_speed: 480.0,
            run_speed: 600.0,
            scripted_walk_speed: 2000.0,
            scripted_run_speed: 2500.0,
            speed_scale: 1.0,
            arrival_radius: 70.0,
            default_engage_radius: 500.0,
            default_follow_distance: 500.0,
            default_wander_radius: 512.0,
            wander_pause_seconds: 0.5,
            attack_windup_seconds: 0.4,
            attack_cooldown_seconds: 1.2,
            static_attack_cooldown_seconds: 2.5,
            attack_range: 70.0,
            sight_range: 1500.0,
            path_replan_distance: 64.0,
        }
    }
}

/// Substep split computed for one frame of `dt`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubstepPlan {
    /// Number of outer substeps.
    pub outer_substeps: u32,
    /// Outer step duration (`_DAT_10085a8c`).
    pub outer_step: f64,
    /// Inner substeps per outer substep (`DAT_10085528`).
    pub inner_substeps: u32,
    /// Inner step duration (`step2` passed to `FUN_1001a4b0`).
    pub inner_step: f64,
}

/// Compute the outer/inner substep split for `dt`.
///
/// Approximation of `0x10002da0`: the outer count increments while
/// `context_0x24 < 2 * (step * 120.0f)` where `step = dt / outer`, and the
/// inner count increments until `step / inner <= 0.1`.
pub fn plan_substeps(
    dt: f64,
    context_0x24: f32,
    max_outer_substeps: u32,
    max_inner_substeps: u32,
) -> SubstepPlan {
    let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let max_outer = max_outer_substeps.max(1);
    let mut outer = 1u32;
    let mut step;
    loop {
        step = dt / outer as f64;
        let threshold = 2.0 * step * ACP_SUBSTEP_RATE as f64;
        let keep_splitting = (context_0x24 as f64) + 1.0e-5 < threshold;
        if !keep_splitting || outer >= max_outer {
            break;
        }
        outer += 1;
    }
    let max_inner = max_inner_substeps.max(1);
    let mut inner = 1u32;
    loop {
        let inner_step = step / inner as f64;
        if inner_step <= ACP_SUBSTEP_CONSTANT + 1.0e-12 || inner >= max_inner {
            break;
        }
        inner += 1;
    }
    SubstepPlan {
        outer_substeps: outer,
        outer_step: step,
        inner_substeps: inner,
        inner_step: step / inner as f64,
    }
}

/// AI clock and frame/substep counters.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AiClock {
    /// Accumulated `dt` (the original double timer at `context+0x10`).
    pub total_time: f64,
    /// Sum of inner substep durations (should match `total_time` modulo
    /// clamping/safety limits).
    pub total_simulation_time: f64,
    /// Number of `tick` calls (frames).
    pub frame_index: u64,
    /// Last effective frame `dt` after fixed-dt override and clamping.
    pub last_frame_dt: f32,
    /// Last outer step duration.
    pub last_outer_step: f64,
    /// Last inner step duration.
    pub last_inner_step: f64,
    /// Last outer substep count.
    pub last_outer_substeps: u32,
    /// Last inner substep count per outer substep.
    pub last_inner_substeps: u32,
    /// Total outer substeps since engine creation.
    pub total_outer_substeps: u64,
    /// Total inner substeps since engine creation.
    pub total_inner_substeps: u64,
    /// Actor IDs processed in the most recent inner substep (stable order).
    pub last_update_order: Vec<ActorId>,
}

/// Deterministic splitmix64 PRNG used for wander target selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiRng {
    state: u64,
}

impl AiRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn state(&self) -> u64 {
        self.state
    }

    pub fn set_state(&mut self, state: u64) {
        self.state = state;
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Attack request emitted by an attack controller toward the combat hook.
///
/// The AI module never depends on `crate::combat`; the session/combat adapter
/// subscribes with [`CombatRequestHook`] and translates the request into the
/// original collision/damage steps. `actor_kind` preserves the kind queried by
/// `AI+0x25c`: kind `4` selects the engine `+0xc8` contact response (base
/// damage 50 in the observed wrapper), kind `2` selects the `HR`/`EF` script
/// branch, and other kinds use the generic collision path.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackRequest {
    pub attacker: ActorId,
    pub character: CharacterRef,
    pub actor_kind: ActorKind,
    pub style: AttackStyle,
    pub target: Option<ActorId>,
    pub target_point: Option<WorldPoint>,
    pub origin: WorldPoint,
    pub facing: f32,
    pub range: f32,
    pub swing_index: u32,
    /// Decoded action timing when the session resolved an action profile.
    pub timing: Option<AiAttackTiming>,
    /// Engine frame index when the attack was emitted.
    pub frame: u64,
}

/// Hook for combat attack requests.
pub trait CombatRequestHook {
    fn on_attack_request(&mut self, request: &AttackRequest);
}

impl CombatRequestHook for () {
    fn on_attack_request(&mut self, _request: &AttackRequest) {}
}

#[derive(Debug, Clone, Copy)]
struct ActorView {
    position: WorldPoint,
    alive: bool,
}

impl ActorView {
    fn from_actor(actor: &AiActor) -> Self {
        Self {
            position: actor.position,
            alive: actor.alive,
        }
    }
}

struct SubstepContext<'a> {
    config: &'a AiConfig,
    nav: Option<&'a dyn PathProvider>,
    views: &'a BTreeMap<ActorId, ActorView>,
    rng: &'a mut AiRng,
    frame: u64,
    attack_requests: &'a mut Vec<AttackRequest>,
    hook: &'a mut dyn CombatRequestHook,
}

enum ControllerAction {
    Continue,
    Complete,
    Replace(ControllerKind),
}

enum MoveOutcome {
    Moving,
    Arrived,
    Blocked,
}

/// Deterministic AI engine owning actors, controllers, clock, navigation, and
/// combat hooks.
pub struct AiEngine {
    config: AiConfig,
    clock: AiClock,
    actors: BTreeMap<ActorId, AiActor>,
    /// Actor insertion order, newest first (original prepended list order).
    actor_update_order: Vec<ActorId>,
    next_actor_id: u32,
    nav: Option<Box<dyn PathProvider>>,
    rng: AiRng,
    combat_hook: Box<dyn CombatRequestHook>,
    attack_requests: Vec<AttackRequest>,
    save_passthrough: Vec<u8>,
}

impl fmt::Debug for AiEngine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiEngine")
            .field("config", &self.config)
            .field("clock", &self.clock)
            .field("actor_count", &self.actors.len())
            .field("next_actor_id", &self.next_actor_id)
            .field("has_nav", &self.nav.is_some())
            .field("rng_state", &self.rng.state())
            .field("queued_attack_requests", &self.attack_requests.len())
            .field("save_passthrough_len", &self.save_passthrough.len())
            .finish()
    }
}

impl AiEngine {
    /// Create an engine with the given configuration and no navigation
    /// provider (direct steering fallback until one is attached).
    pub fn new(config: AiConfig) -> Self {
        let rng = AiRng::new(config.seed);
        Self {
            config,
            clock: AiClock::default(),
            actors: BTreeMap::new(),
            actor_update_order: Vec::new(),
            next_actor_id: 1,
            nav: None,
            rng,
            combat_hook: Box::new(()),
            attack_requests: Vec::new(),
            save_passthrough: Vec::new(),
        }
    }

    /// Engine with default config.
    pub fn with_default_config() -> Self {
        Self::new(AiConfig::default())
    }

    /// Engine with a fallback grid attached from a `WorldMap`-like source.
    pub fn from_map_source(
        config: AiConfig,
        source: &dyn super::nav::AiMapSource,
    ) -> Result<Self, AiError> {
        let grid = NavGrid::from_map_source(source)?;
        let mut engine = Self::new(config);
        engine.set_nav_grid(grid);
        Ok(engine)
    }

    pub fn config(&self) -> &AiConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut AiConfig {
        &mut self.config
    }

    pub fn clock(&self) -> &AiClock {
        &self.clock
    }

    pub fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// Restore the wander RNG state from a saved snapshot.
    pub fn set_rng_state(&mut self, state: u64) {
        self.rng.set_state(state);
    }

    /// Next actor ID that will be allocated by [`AiEngine::spawn_actor`].
    pub fn next_actor_id(&self) -> u32 {
        self.next_actor_id
    }

    /// Restore the monotonic next-actor ID allocator.
    pub fn set_next_actor_id(&mut self, next: u32) {
        self.next_actor_id = next.max(1);
    }

    pub fn set_nav_grid(&mut self, grid: NavGrid) {
        self.nav = Some(Box::new(grid));
    }

    pub fn set_path_provider(&mut self, provider: Box<dyn PathProvider>) {
        self.nav = Some(provider);
    }

    pub fn clear_nav(&mut self) {
        self.nav = None;
    }

    pub fn nav(&self) -> Option<&dyn PathProvider> {
        self.nav.as_deref()
    }

    /// Replace the combat hook. The default hook is a no-op.
    pub fn set_combat_hook(&mut self, hook: Box<dyn CombatRequestHook>) {
        self.combat_hook = hook;
    }

    /// Attack requests emitted since the last drain.
    pub fn attack_requests(&self) -> &[AttackRequest] {
        &self.attack_requests
    }

    /// Drain queued attack requests.
    pub fn take_attack_requests(&mut self) -> Vec<AttackRequest> {
        std::mem::take(&mut self.attack_requests)
    }

    pub fn clear_attack_requests(&mut self) {
        self.attack_requests.clear();
    }

    /// Opaque `s_ai.sav` bytes preserved across engine operations.
    pub fn save_passthrough(&self) -> &[u8] {
        &self.save_passthrough
    }

    pub fn set_save_passthrough(&mut self, bytes: Vec<u8>) {
        self.save_passthrough = bytes;
    }

    /// Spawn an actor with the next monotonic ID.
    pub fn spawn_actor(&mut self, spawn: ActorSpawn) -> Result<ActorId, AiError> {
        if !spawn.script_name.is_empty() && self.find_actor_by_name(&spawn.script_name).is_some() {
            return Err(AiError::DuplicateActorName {
                name: spawn.script_name,
            });
        }
        let id = ActorId(self.next_actor_id);
        self.next_actor_id = self.next_actor_id.wrapping_add(1).max(1);
        let actor = AiActor::from_spawn(id, spawn);
        self.actors.insert(id, actor);
        self.actor_update_order.insert(0, id);
        Ok(id)
    }

    /// Restore an actor with a specific ID (for save/state import).
    pub fn restore_actor(&mut self, id: ActorId, spawn: ActorSpawn) -> Result<(), AiError> {
        if self.actors.contains_key(&id) {
            return Err(AiError::InvalidState(format!(
                "actor ID {} is already in use",
                id.0
            )));
        }
        if !spawn.script_name.is_empty() && self.find_actor_by_name(&spawn.script_name).is_some() {
            return Err(AiError::DuplicateActorName {
                name: spawn.script_name,
            });
        }
        let actor = AiActor::from_spawn(id, spawn);
        self.actors.insert(id, actor);
        self.actor_update_order.insert(0, id);
        self.next_actor_id = self.next_actor_id.max(id.0.saturating_add(1)).max(1);
        Ok(())
    }

    /// Remove an actor and clear targets that point to it.
    pub fn remove_actor(&mut self, actor: ActorId) -> Option<AiActor> {
        let removed = self.actors.remove(&actor)?;
        self.actor_update_order
            .retain(|existing| *existing != actor);
        for other in self.actors.values_mut() {
            other.clear_target_if(actor);
        }
        Some(removed)
    }

    pub fn actor_count(&self) -> usize {
        self.actors.len()
    }

    /// Actors in stable ascending [`ActorId`] order.
    pub fn actors(&self) -> impl Iterator<Item = &AiActor> {
        self.actors.values()
    }

    pub fn actor(&self, actor: ActorId) -> Option<&AiActor> {
        self.actors.get(&actor)
    }

    pub fn actor_mut(&mut self, actor: ActorId) -> Option<&mut AiActor> {
        self.actors.get_mut(&actor)
    }

    pub fn actor_required(&self, actor: ActorId) -> Result<&AiActor, AiError> {
        self.actors
            .get(&actor)
            .ok_or(AiError::ActorNotFound { actor })
    }

    pub fn actor_required_mut(&mut self, actor: ActorId) -> Result<&mut AiActor, AiError> {
        self.actors
            .get_mut(&actor)
            .ok_or(AiError::ActorNotFound { actor })
    }

    /// Case-insensitive linear lookup by script name, matching the original
    /// character array scan.
    pub fn find_actor_by_name(&self, name: &str) -> Option<ActorId> {
        self.actors
            .values()
            .find(|actor| actor.script_name.eq_ignore_ascii_case(name))
            .map(|actor| actor.id)
    }

    pub fn actor_by_name(&self, name: &str) -> Option<&AiActor> {
        self.actors
            .values()
            .find(|actor| actor.script_name.eq_ignore_ascii_case(name))
    }

    /// Push a controller as the new active controller (`AI+0x1d0` analogue).
    pub fn push_controller(
        &mut self,
        actor_id: ActorId,
        mut controller: Controller,
    ) -> Result<(), AiError> {
        controller.created_frame = self.clock.frame_index;
        let actor = self.actor_required_mut(actor_id)?;
        actor.push_controller(controller);
        Ok(())
    }

    /// Append a controller after the active/pending stack.
    pub fn schedule_controller(
        &mut self,
        actor_id: ActorId,
        mut controller: Controller,
    ) -> Result<(), AiError> {
        controller.created_frame = self.clock.frame_index;
        let actor = self.actor_required_mut(actor_id)?;
        actor.schedule_controller(controller);
        Ok(())
    }

    /// Replace the stack with a single active controller.
    pub fn replace_controller(
        &mut self,
        actor_id: ActorId,
        mut controller: Controller,
    ) -> Result<(), AiError> {
        controller.created_frame = self.clock.frame_index;
        let actor = self.actor_required_mut(actor_id)?;
        actor.replace_controller(controller);
        Ok(())
    }

    /// Pop the active controller (`AI+0x1cc` analogue).
    pub fn pop_controller(&mut self, actor_id: ActorId) -> Result<Option<Controller>, AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        Ok(actor.pop_controller())
    }

    /// Clear all controllers and become idle.
    pub fn clear_controllers(&mut self, actor_id: ActorId) -> Result<(), AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.clear_controllers();
        actor.velocity = WorldPoint::ZERO;
        Ok(())
    }

    /// Set or clear the actor target.
    pub fn set_target(
        &mut self,
        actor_id: ActorId,
        target: Option<ActorId>,
    ) -> Result<(), AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.target = target;
        Ok(())
    }

    /// Mark an actor provoked and target the source (combat/session hook).
    pub fn notify_provoked(&mut self, actor_id: ActorId, source: ActorId) -> Result<(), AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.provoked = true;
        actor.target = Some(source);
        Ok(())
    }

    /// Attach decoded action timing to the actor's active attack controller,
    /// if one is installed. Returns true when a controller was updated.
    pub fn set_active_attack_timing(
        &mut self,
        actor_id: ActorId,
        timing: Option<AiAttackTiming>,
    ) -> Result<bool, AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        let Some(controller) = actor.active_controller_mut() else {
            return Ok(false);
        };
        if let ControllerKind::Attack(attack) = &mut controller.kind {
            attack.timing = timing;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Set the busy guard (`AI+0xb4`). Non-zero/busy rejects new controller
    /// commands.
    pub fn set_busy_guard(&mut self, actor_id: ActorId, busy: bool) -> Result<(), AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.busy_guard = busy;
        actor.busy_guard_root = 0;
        actor.busy_guard_114 = u32::from(busy);
        actor.busy_guard_98 = 0;
        Ok(())
    }

    /// Set the two preserved original busy-guard fields (`actor[0x114]` and
    /// `actor[0x98]`) and derive [`AiActor::busy_guard`] with the exact
    /// `0x100046e0` rule using the actor root field (`actor[0]`, default 0).
    pub fn set_busy_guard_fields(
        &mut self,
        actor_id: ActorId,
        field_114: u32,
        field_98: u32,
    ) -> Result<bool, AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.busy_guard_114 = field_114;
        actor.busy_guard_98 = field_98;
        actor.busy_guard =
            original_busy_guard_with_root(actor.busy_guard_root, field_114, field_98);
        Ok(actor.busy_guard)
    }

    /// Set all three fields used by `FUN_100046e0` (`actor[0]`, `actor[0x114]`,
    /// `actor[0x98]`) and derive [`AiActor::busy_guard`].
    pub fn set_busy_guard_fields_with_root(
        &mut self,
        actor_id: ActorId,
        field_root: u32,
        field_114: u32,
        field_98: u32,
    ) -> Result<bool, AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.busy_guard_root = field_root;
        actor.busy_guard_114 = field_114;
        actor.busy_guard_98 = field_98;
        actor.busy_guard = original_busy_guard_with_root(field_root, field_114, field_98);
        Ok(actor.busy_guard)
    }

    /// Damage notification (`AI+0xa4` / `0x10006e50`): interrupts controllers,
    /// clears the target to "nobody", and marks the damaged flag.
    pub fn notify_damaged(&mut self, actor_id: ActorId, _amount: i32) -> Result<(), AiError> {
        let actor = self.actor_required_mut(actor_id)?;
        actor.damaged = true;
        actor.target = None;
        actor.velocity = WorldPoint::ZERO;
        actor.controllers.clear();
        Ok(())
    }

    /// Hurt/death notification (`AI+0xa8` / `0x1000a780`).
    ///
    /// Stores the hurt animation request and code (`actor+0x120 = 1`,
    /// `actor+0x124 = code`) and clears controllers unless actor kind is `4`
    /// (verified exception in the notes). Targets pointing at the victim are
    /// cleared on other actors so controllers observe the loss.
    pub fn notify_death(&mut self, actor_id: ActorId, code: u8) -> Result<(), AiError> {
        {
            let actor = self.actor_required_mut(actor_id)?;
            actor.alive = false;
            actor.target = None;
            actor.velocity = WorldPoint::ZERO;
            actor.animation.hurt_requested = true;
            actor.animation.hurt_code = code;
            if !actor.kind.is_combat_callback() {
                actor.controllers.clear();
            }
        }
        let other_ids: Vec<ActorId> = self
            .actors
            .keys()
            .copied()
            .filter(|id| *id != actor_id)
            .collect();
        for other_id in other_ids {
            if let Some(other) = self.actors.get_mut(&other_id) {
                other.clear_target_if(actor_id);
            }
        }
        Ok(())
    }

    /// Advance the AI by one frame of `dt` seconds.
    ///
    /// `dt` is overridden by [`AiConfig::forced_dt`] when set, added to the
    /// double clock, split into outer/inner substeps, and each inner substep
    /// updates actors newest-first (reverse insertion order).
    pub fn tick(&mut self, dt: f32) {
        let frame_dt = self.config.forced_dt.unwrap_or(dt);
        let effective = if frame_dt.is_finite() && frame_dt > 0.0 {
            frame_dt as f64
        } else {
            0.0
        };
        self.clock.total_time += effective;
        self.clock.frame_index = self.clock.frame_index.wrapping_add(1);
        self.clock.last_frame_dt = effective as f32;
        let plan = plan_substeps(
            effective,
            self.config.context_0x24,
            self.config.max_outer_substeps,
            self.config.max_inner_substeps,
        );
        self.clock.last_outer_step = plan.outer_step;
        self.clock.last_inner_step = plan.inner_step;
        self.clock.last_outer_substeps = plan.outer_substeps;
        self.clock.last_inner_substeps = plan.inner_substeps;
        for _ in 0..plan.outer_substeps {
            // Original calls engine stub +0x194 between outer substeps and
            // dispatch list hooks (`FUN_1000cda0`/`10002660`); no engine hook
            // is required for the pure state machine.
            for _ in 0..plan.inner_substeps {
                self.run_inner_substep(plan.inner_step as f32);
                self.clock.total_inner_substeps = self.clock.total_inner_substeps.wrapping_add(1);
            }
            self.clock.total_outer_substeps = self.clock.total_outer_substeps.wrapping_add(1);
        }
    }

    fn run_inner_substep(&mut self, dt: f32) {
        // Original `FUN_1001a4b0` walks the prepended list from head to tail:
        // newest inserted actor updates first.
        let ids: Vec<ActorId> = self.actor_update_order.clone();
        let views: BTreeMap<ActorId, ActorView> = self
            .actors
            .iter()
            .map(|(id, actor)| (*id, ActorView::from_actor(actor)))
            .collect();
        {
            let this = &mut *self;
            let AiEngine {
                config,
                clock,
                actors,
                nav,
                rng,
                combat_hook,
                attack_requests,
                ..
            } = this;
            let mut ctx = SubstepContext {
                config,
                nav: nav.as_deref(),
                views: &views,
                rng,
                frame: clock.frame_index,
                attack_requests,
                hook: &mut **combat_hook,
            };
            for id in &ids {
                if let Some(actor) = actors.get_mut(id) {
                    update_actor(actor, &mut ctx, dt);
                }
            }
        }
        self.clock.last_update_order = ids;
        self.clock.total_simulation_time += dt as f64;
    }

    /// Build a read-only snapshot of the current engine state.
    pub fn snapshot(&self) -> AiSnapshot {
        AiSnapshot {
            clock: self.clock.clone(),
            rng_state: self.rng.state(),
            next_actor_id: self.next_actor_id,
            actors: self.actors.values().map(ActorSnapshot::from).collect(),
            queued_attack_requests: self.attack_requests.clone(),
            save_passthrough: self.save_passthrough.clone(),
        }
    }

    /// Convenience: run `frames` simulation frames with floating-point `dt`.
    pub fn run_frames(&mut self, dt: f32, frames: u32) {
        for _ in 0..frames {
            self.tick(dt);
        }
    }
}

impl Default for AiEngine {
    fn default() -> Self {
        Self::with_default_config()
    }
}

fn update_actor(actor: &mut AiActor, ctx: &mut SubstepContext, dt: f32) {
    actor.velocity = WorldPoint::ZERO;
    if !actor.alive || actor.frozen || actor.controllers.is_empty() {
        return;
    }
    let mut active = actor.controllers.remove(0);
    active.elapsed += dt;
    let action = update_controller(&mut active, actor, ctx, dt);
    match action {
        ControllerAction::Continue => actor.controllers.insert(0, active),
        ControllerAction::Complete => {}
        ControllerAction::Replace(kind) => {
            let mut replacement = Controller::new(kind);
            replacement.created_frame = ctx.frame;
            actor.controllers.insert(0, replacement);
        }
    }
}

fn update_controller(
    active: &mut Controller,
    actor: &mut AiActor,
    ctx: &mut SubstepContext,
    dt: f32,
) -> ControllerAction {
    match &mut active.kind {
        ControllerKind::Idle => ControllerAction::Complete,
        ControllerKind::Engage(controller) => update_engage(controller, actor, ctx, dt),
        ControllerKind::Wander(controller) => update_wander(controller, actor, ctx, dt),
        ControllerKind::Follow(controller) => update_follow(controller, actor, ctx, dt),
        ControllerKind::Attack(controller) => update_attack(controller, actor, ctx, dt),
        ControllerKind::MoveTo(controller) => update_move_to(controller, actor, ctx, dt),
        ControllerKind::LookAt(controller) => update_look_at(controller, actor, ctx),
    }
}

fn update_engage(
    controller: &mut EngageController,
    actor: &mut AiActor,
    ctx: &mut SubstepContext,
    dt: f32,
) -> ControllerAction {
    // FUN_10020cf0: `+0x88` path-failed flag clears and returns 2 (complete);
    // `+0x8c` wait flag clears and returns 1 (skip the base update).
    if controller.path_failed_flag {
        controller.path_failed_flag = false;
        controller.movement.reset();
        actor.velocity = WorldPoint::ZERO;
        return ControllerAction::Complete;
    }
    if controller.movement.path_failed {
        controller.path_failed_flag = true;
        controller.movement.reset();
        actor.velocity = WorldPoint::ZERO;
        return ControllerAction::Continue;
    }
    if controller.wait_flag {
        controller.wait_flag = false;
        actor.velocity = WorldPoint::ZERO;
        return ControllerAction::Continue;
    }
    let (point, live_target) = match &mut controller.target {
        EngageTarget::Point(point) => (*point, None),
        EngageTarget::Actor {
            actor: target_id,
            last_known,
        } => match ctx.views.get(target_id) {
            Some(view) if view.alive => {
                *last_known = view.position;
                (view.position, Some(*target_id))
            }
            _ => {
                actor.clear_target_if(*target_id);
                (*last_known, None)
            }
        },
    };
    if let Some(target_id) = live_target {
        if actor.target != Some(target_id) {
            actor.target = Some(target_id);
        }
    }
    let radius = controller.radius.max(0.0);
    // Constructor clamps the destination cell against the map dimensions
    // (`FUN_10020890` uses `FUN_100429f0`/`FUN_10042a00`).
    controller.destination_cell = point.to_cell().map(|cell| {
        let (max_x, max_y) = ctx
            .nav
            .and_then(|nav| nav.grid_bounds())
            .map(|(w, h)| (w.saturating_sub(1), h.saturating_sub(1)))
            .unwrap_or((u16::MAX as u32, u16::MAX as u32));
        (
            cell.x.min(max_x).min(u16::MAX as u32) as u16,
            cell.y.min(max_y).min(u16::MAX as u32) as u16,
        )
    });
    controller.path_distance = actor.position.distance(point);
    controller.path_failed_flag = controller.movement.path_failed;
    if actor.position.distance(point) <= radius + ARRIVAL_EPSILON {
        actor.velocity = WorldPoint::ZERO;
        if controller.face_on_arrival || live_target.is_some() {
            actor.face_point(point);
        }
        controller.movement.reset();
        return ControllerAction::Complete;
    }
    let outcome = steer_toward(
        actor,
        point,
        radius,
        None,
        &mut controller.movement,
        ctx.config,
        ctx.nav,
        dt,
    );
    match outcome {
        MoveOutcome::Arrived => {
            actor.velocity = WorldPoint::ZERO;
            if controller.face_on_arrival || live_target.is_some() {
                actor.face_point(point);
            }
            controller.movement.reset();
            ControllerAction::Complete
        }
        MoveOutcome::Blocked => {
            actor.velocity = WorldPoint::ZERO;
            if controller.movement.path_failed {
                controller.path_failed_flag = true;
                controller.movement.reset();
            }
            ControllerAction::Continue
        }
        MoveOutcome::Moving => ControllerAction::Continue,
    }
}

fn update_wander(
    controller: &mut WanderController,
    actor: &mut AiActor,
    ctx: &mut SubstepContext,
    dt: f32,
) -> ControllerAction {
    if controller.attack_on_sight {
        if let Some(target_id) = actor.target {
            if let Some(view) = ctx.views.get(&target_id) {
                let line_of_sight = ctx
                    .nav
                    .is_none_or(|nav| nav.direct_segment_clear(actor.position, view.position));
                if view.alive
                    && line_of_sight
                    && (!controller.attack_if_provoked_only || actor.provoked)
                    && actor.position.distance(view.position) <= ctx.config.sight_range
                {
                    return ControllerAction::Replace(ControllerKind::Attack(AttackController {
                        style: AttackStyle::AttackDemo2,
                        target: Some(target_id),
                        if_provoked_only: false,
                        phase: AttackPhase::Approach,
                        timer: 0.0,
                        swing_index: 0,
                        timing: None,
                        movement: MovementState::new(),
                    }));
                }
            }
        }
    }
    // Restricted wrappers (`RestrictedWander...`, `BrigandControl6`) install
    // the 1007c54c wrapper around Wander with enter `2800.0` / exit `350.0`
    // (`0x43af0000`, `0x452f0000`): straying past the trigger spawns an Engage
    // back to the wrapper origin until inside the return distance.
    if controller.restricted
        && controller.phase != WanderPhase::ReturningHome
        && actor.position.distance(controller.home) > RESTRICTED_WANDER_LEASH_DISTANCE
    {
        controller.phase = WanderPhase::ReturningHome;
        controller.destination = Some(controller.home);
        controller.movement.reset();
    }
    match controller.phase {
        WanderPhase::MovingToTarget | WanderPhase::ReturningHome => {
            let Some(destination) = controller.destination else {
                controller.phase = WanderPhase::WaitingAtHome;
                controller.wait_remaining = 0.0;
                return ControllerAction::Continue;
            };
            let returning_with_leash = controller.restricted
                && controller.phase == WanderPhase::ReturningHome
                && destination.distance(controller.home) <= ARRIVAL_EPSILON;
            let stop_distance = if returning_with_leash {
                RESTRICTED_WANDER_RETURN_DISTANCE
            } else {
                ctx.config.arrival_radius
            };
            let outcome = steer_toward(
                actor,
                destination,
                stop_distance,
                None,
                &mut controller.movement,
                ctx.config,
                ctx.nav,
                dt,
            );
            if controller.movement.goal.is_some() {
                let distance =
                    movement_remaining_distance(actor.position, destination, &controller.movement);
                controller.path_distance = distance;
                let speed = ctx.config.run_speed * ctx.config.speed_scale;
                controller.path_length_threshold = if distance > speed { speed } else { 0.0 };
            }
            match outcome {
                MoveOutcome::Arrived => {
                    actor.velocity = WorldPoint::ZERO;
                    if controller.phase == WanderPhase::MovingToTarget {
                        controller.cycle = controller.cycle.wrapping_add(1);
                        if controller.return_home
                            && destination.distance(controller.home) > ARRIVAL_EPSILON
                        {
                            controller.phase = WanderPhase::ReturningHome;
                            controller.destination = Some(controller.home);
                            controller.movement.reset();
                        } else if controller.return_home {
                            controller.phase = WanderPhase::WaitingAtHome;
                            controller.destination = None;
                            controller.wait_remaining = controller.pause_seconds.max(0.0);
                            controller.movement.reset();
                        } else {
                            controller.phase = WanderPhase::WaitingAtTarget;
                            controller.destination = None;
                            controller.wait_remaining = controller.pause_seconds.max(0.0);
                            controller.movement.reset();
                        }
                    } else {
                        controller.phase = WanderPhase::WaitingAtHome;
                        controller.destination = None;
                        controller.wait_remaining = controller.pause_seconds.max(0.0);
                        controller.movement.reset();
                    }
                }
                MoveOutcome::Blocked => {
                    actor.velocity = WorldPoint::ZERO;
                    if controller.movement.path_failed {
                        // FUN_10021220 sets `+0x80 = 1` (done) when no path
                        // points can be built; FUN_100215c0 clears it and
                        // returns 2, removing the controller.
                        controller.destination = None;
                        controller.movement.reset();
                        return ControllerAction::Complete;
                    }
                    controller.phase = WanderPhase::Blocked;
                    controller.destination = None;
                    controller.wait_remaining = controller.pause_seconds.max(0.0);
                    controller.movement.reset();
                }
                MoveOutcome::Moving => {}
            }
        }
        WanderPhase::WaitingAtTarget => {
            controller.wait_remaining -= dt;
            if controller.wait_remaining <= 0.0 {
                controller.wait_remaining = 0.0;
                if controller.return_home {
                    controller.phase = WanderPhase::ReturningHome;
                    controller.destination = Some(controller.home);
                    controller.movement.reset();
                } else {
                    controller.destination = Some(choose_wander_destination(controller, ctx));
                    controller.phase = WanderPhase::MovingToTarget;
                    controller.movement.reset();
                }
            }
        }
        WanderPhase::WaitingAtHome => {
            controller.wait_remaining -= dt;
            if controller.wait_remaining <= 0.0 {
                controller.wait_remaining = 0.0;
                controller.destination = Some(choose_wander_destination(controller, ctx));
                controller.phase = WanderPhase::MovingToTarget;
                controller.movement.reset();
            }
        }
        WanderPhase::Blocked => {
            controller.wait_remaining -= dt;
            if controller.wait_remaining <= 0.0 {
                controller.wait_remaining = 0.0;
                controller.phase = WanderPhase::WaitingAtHome;
                controller.destination = None;
                controller.movement.reset();
            }
        }
    }
    ControllerAction::Continue
}

/// Remaining polyline length from `from` through pending waypoints to `to`.
fn movement_remaining_distance(from: WorldPoint, to: WorldPoint, movement: &MovementState) -> f32 {
    let Some(path) = movement.path.as_ref() else {
        return from.distance(to);
    };
    let mut total = 0.0;
    let mut previous = from;
    for waypoint in path.waypoints.iter().skip(movement.next_waypoint) {
        total += previous.distance(*waypoint);
        previous = *waypoint;
    }
    total + previous.distance(to)
}

fn choose_wander_destination(
    controller: &WanderController,
    ctx: &mut SubstepContext,
) -> WorldPoint {
    let home_cell = controller.home.to_cell().unwrap_or(GridCoord::new(0, 0));
    let bounds = controller.bounds;
    let min_cx = (bounds.min_x / WORLD_UNITS_PER_CELL).floor();
    let max_cx = (bounds.max_x / WORLD_UNITS_PER_CELL).floor();
    let min_cy = (bounds.min_y / WORLD_UNITS_PER_CELL).floor();
    let max_cy = (bounds.max_y / WORLD_UNITS_PER_CELL).floor();
    let (grid_w, grid_h) = ctx
        .nav
        .and_then(|nav| nav.grid_bounds())
        .unwrap_or((u32::MAX, u32::MAX));
    let clamp_max_x = grid_w.saturating_sub(1) as i64;
    let clamp_max_y = grid_h.saturating_sub(1) as i64;
    let min_cx = (min_cx as i64).max(0);
    let max_cx = (max_cx as i64).max(0).min(clamp_max_x);
    let min_cy = (min_cy as i64).max(0);
    let max_cy = (max_cy as i64).max(0).min(clamp_max_y);
    if min_cx > max_cx || min_cy > max_cy {
        return controller.home;
    }
    let span_x = (max_cx - min_cx + 1) as u64;
    let span_y = (max_cy - min_cy + 1) as u64;
    let mut fallback: Option<WorldPoint> = None;
    let stop_radius = ctx.config.arrival_radius.max(1.0);
    for _ in 0..32 {
        let cx = min_cx + (ctx.rng.next_u64() % span_x) as i64;
        let cy = min_cy + (ctx.rng.next_u64() % span_y) as i64;
        let coord = GridCoord::new(cx as u32, cy as u32);
        if let Some(nav) = ctx.nav {
            if !nav.is_walkable_cell(coord) {
                continue;
            }
        }
        let point = coord.center_world();
        if !bounds.contains(point) {
            continue;
        }
        if fallback.is_none() {
            fallback = Some(point);
        }
        if point.distance(controller.home) > stop_radius {
            return point;
        }
    }
    if let Some(point) = fallback {
        return point;
    }
    if let Some(nav) = ctx.nav {
        if let Some(cell) = nav.nearest_walkable_cell(home_cell) {
            return cell.center_world();
        }
    }
    controller.home
}

fn update_follow(
    controller: &mut FollowController,
    actor: &mut AiActor,
    ctx: &mut SubstepContext,
    dt: f32,
) -> ControllerAction {
    let target_id = controller.target;
    let Some(view) = ctx.views.get(&target_id) else {
        actor.clear_target_if(target_id);
        return ControllerAction::Complete;
    };
    if !view.alive {
        actor.clear_target_if(target_id);
        return ControllerAction::Complete;
    }
    let target_position = view.position;
    if actor.target != Some(target_id) {
        actor.target = Some(target_id);
    }
    let stop = controller.stop_distance.max(0.0);
    let distance = actor.position.distance(target_position);
    controller.within_range = distance * distance <= controller.activation_threshold_sq();
    if distance > stop + ARRIVAL_EPSILON {
        let outcome = steer_toward(
            actor,
            target_position,
            stop,
            None,
            &mut controller.movement,
            ctx.config,
            ctx.nav,
            dt,
        );
        if matches!(outcome, MoveOutcome::Arrived) {
            actor.velocity = WorldPoint::ZERO;
            actor.face_point(target_position);
        }
    } else {
        actor.velocity = WorldPoint::ZERO;
        actor.face_point(target_position);
        controller.movement.reset();
    }
    ControllerAction::Continue
}

fn update_attack(
    controller: &mut AttackController,
    actor: &mut AiActor,
    ctx: &mut SubstepContext,
    dt: f32,
) -> ControllerAction {
    if controller.if_provoked_only && !actor.provoked {
        return ControllerAction::Complete;
    }
    if controller.target.is_none() {
        if let Some(target_id) = actor.target {
            controller.target = Some(target_id);
        }
    }
    if let Some(target_id) = controller.target {
        match ctx.views.get(&target_id) {
            Some(view) if view.alive => {}
            _ => {
                actor.clear_target_if(target_id);
                controller.target = None;
                return ControllerAction::Complete;
            }
        }
    }
    let target_position = controller
        .target
        .and_then(|target_id| ctx.views.get(&target_id))
        .map(|view| view.position);
    let timing = controller.timing;
    let attack_range = timing
        .map(|timing| timing.range)
        .unwrap_or(ctx.config.attack_range);
    let windup_seconds = timing
        .map(|timing| timing.windup_seconds)
        .unwrap_or(ctx.config.attack_windup_seconds);
    let cooldown_seconds = timing
        .map(|timing| timing.cooldown_seconds)
        .unwrap_or_else(|| {
            if controller.style.is_static() {
                ctx.config.static_attack_cooldown_seconds
            } else {
                ctx.config.attack_cooldown_seconds
            }
        });
    match controller.phase {
        AttackPhase::Approach => {
            if let Some(position) = target_position {
                let distance = actor.position.distance(position);
                if distance > attack_range + ARRIVAL_EPSILON {
                    if controller.style.is_static() {
                        actor.velocity = WorldPoint::ZERO;
                        actor.face_point(position);
                        return ControllerAction::Continue;
                    }
                    let outcome = steer_toward(
                        actor,
                        position,
                        attack_range,
                        None,
                        &mut controller.movement,
                        ctx.config,
                        ctx.nav,
                        dt,
                    );
                    match outcome {
                        MoveOutcome::Arrived => {
                            actor.velocity = WorldPoint::ZERO;
                            actor.face_point(position);
                        }
                        MoveOutcome::Blocked => {
                            actor.velocity = WorldPoint::ZERO;
                            return ControllerAction::Continue;
                        }
                        MoveOutcome::Moving => return ControllerAction::Continue,
                    }
                } else {
                    actor.face_point(position);
                }
            }
            actor.velocity = WorldPoint::ZERO;
            controller.phase = AttackPhase::Windup;
            controller.timer = windup_seconds.max(0.0);
            ControllerAction::Continue
        }
        AttackPhase::Windup => {
            controller.timer -= dt;
            if controller.timer <= 0.0 {
                if let Some(position) = target_position {
                    actor.face_point(position);
                }
                let request = AttackRequest {
                    attacker: actor.id,
                    character: actor.character,
                    actor_kind: actor.kind,
                    style: controller.style,
                    target: controller.target,
                    target_point: target_position,
                    origin: actor.position,
                    facing: actor.facing,
                    range: attack_range,
                    swing_index: controller.swing_index,
                    timing,
                    frame: ctx.frame,
                };
                ctx.attack_requests.push(request.clone());
                ctx.hook.on_attack_request(&request);
                controller.swing_index = controller.swing_index.wrapping_add(1);
                if controller.style.loops() {
                    controller.phase = AttackPhase::Recover;
                    controller.timer = cooldown_seconds.max(0.0);
                    ControllerAction::Continue
                } else {
                    if let Some(target_id) = controller.target {
                        actor.clear_target_if(target_id);
                    }
                    ControllerAction::Complete
                }
            } else {
                ControllerAction::Continue
            }
        }
        AttackPhase::Recover => {
            controller.timer -= dt;
            if controller.timer <= 0.0 {
                controller.timer = 0.0;
                controller.phase = AttackPhase::Approach;
            }
            ControllerAction::Continue
        }
    }
}

fn update_move_to(
    controller: &mut MoveToController,
    actor: &mut AiActor,
    ctx: &mut SubstepContext,
    dt: f32,
) -> ControllerAction {
    let stop = ctx.config.arrival_radius.max(0.0);
    if actor.position.distance(controller.destination) <= stop + ARRIVAL_EPSILON {
        return complete_move_to(controller, actor);
    }
    let outcome = steer_toward_ignoring_steps(
        actor,
        controller.destination,
        stop,
        controller.force_run,
        &mut controller.movement,
        ctx.config,
        ctx.nav,
        dt,
    );
    match outcome {
        MoveOutcome::Arrived => complete_move_to(controller, actor),
        MoveOutcome::Blocked => {
            // Original `MoveC`/`MoveCDir` install the Engage controller
            // (`FUN_10020890`); its path-failure flag makes the next update
            // complete (`FUN_10020cf0`), so a blocked scripted move can never
            // leave `UUComplete` waiting forever.
            actor.velocity = WorldPoint::ZERO;
            controller.movement.reset();
            ControllerAction::Complete
        }
        MoveOutcome::Moving => ControllerAction::Continue,
    }
}

fn complete_move_to(controller: &mut MoveToController, actor: &mut AiActor) -> ControllerAction {
    actor.velocity = WorldPoint::ZERO;
    if let Some(angle) = controller.face_angle.filter(|angle| angle.is_finite()) {
        actor.facing = normalize_angle(angle);
    }
    controller.movement.reset();
    ControllerAction::Complete
}

fn update_look_at(
    controller: &mut LookAtController,
    actor: &mut AiActor,
    ctx: &SubstepContext,
) -> ControllerAction {
    let point = match &controller.target {
        LookAtTarget::Point(point) => *point,
        LookAtTarget::Actor(target_id) => match ctx.views.get(target_id) {
            Some(view) if view.alive => view.position,
            _ => {
                actor.clear_target_if(*target_id);
                return ControllerAction::Complete;
            }
        },
    };
    if point.is_finite() {
        actor.face_point(point);
    }
    if controller.follow {
        ControllerAction::Continue
    } else {
        ControllerAction::Complete
    }
}

fn actor_speed(actor: &AiActor, config: &AiConfig, force_run: Option<bool>, scripted: bool) -> f32 {
    let (walk_speed, run_speed) = if scripted {
        (config.scripted_walk_speed, config.scripted_run_speed)
    } else {
        (config.walk_speed, config.run_speed)
    };
    let base = match force_run {
        Some(true) => run_speed,
        Some(false) => walk_speed,
        None => match actor.walk_mode {
            WalkMode::Run => run_speed,
            WalkMode::Walk | WalkMode::Other(_) => walk_speed,
        },
    };
    base * config.speed_scale
}

#[allow(clippy::too_many_arguments)]
fn steer_toward(
    actor: &mut AiActor,
    target: WorldPoint,
    stop_distance: f32,
    force_run: Option<bool>,
    movement: &mut MovementState,
    config: &AiConfig,
    nav: Option<&dyn PathProvider>,
    dt: f32,
) -> MoveOutcome {
    steer_toward_inner(
        actor,
        target,
        stop_distance,
        force_run,
        movement,
        config,
        nav,
        true,
        false,
        dt,
    )
}

/// Scripted `MoveC`/`MoveCDir` traversal ignores vertical step limits so
/// cutscene movement remains usable across arbitrary terrain steps.
#[allow(clippy::too_many_arguments)]
fn steer_toward_ignoring_steps(
    actor: &mut AiActor,
    target: WorldPoint,
    stop_distance: f32,
    force_run: Option<bool>,
    movement: &mut MovementState,
    config: &AiConfig,
    nav: Option<&dyn PathProvider>,
    dt: f32,
) -> MoveOutcome {
    steer_toward_inner(
        actor,
        target,
        stop_distance,
        force_run,
        movement,
        config,
        nav,
        false,
        true,
        dt,
    )
}

#[allow(clippy::too_many_arguments)]
fn steer_toward_inner(
    actor: &mut AiActor,
    target: WorldPoint,
    stop_distance: f32,
    force_run: Option<bool>,
    movement: &mut MovementState,
    config: &AiConfig,
    nav: Option<&dyn PathProvider>,
    enforce_step_limits: bool,
    scripted_speed: bool,
    dt: f32,
) -> MoveOutcome {
    if !target.is_finite() || !actor.position.is_finite() {
        actor.velocity = WorldPoint::ZERO;
        return MoveOutcome::Blocked;
    }
    let stop = if stop_distance.is_finite() {
        stop_distance.max(0.0)
    } else {
        0.0
    };
    if actor.position.distance(target) <= stop + ARRIVAL_EPSILON {
        actor.velocity = WorldPoint::ZERO;
        movement.reset();
        return MoveOutcome::Arrived;
    }
    let speed = actor_speed(actor, config, force_run, scripted_speed);
    if !speed.is_finite() || speed <= 0.0 || !dt.is_finite() || dt <= 0.0 {
        actor.velocity = WorldPoint::ZERO;
        return MoveOutcome::Moving;
    }
    let goal_changed = match movement.goal {
        None => true,
        Some(goal) => goal.distance(target) > config.path_replan_distance.max(0.0),
    };
    if goal_changed {
        movement.path = None;
        movement.goal = Some(target);
        movement.next_waypoint = 0;
        movement.path_failed = false;
        if let Some(nav) = nav {
            // FUN_10020a40 / FUN_10021220 try direct-segment queries before
            // falling back to the grid/graph path search.
            let direct = if enforce_step_limits {
                nav.find_direct_path(actor.position, target)
            } else {
                nav.find_direct_path_ignoring_steps(actor.position, target)
            };
            if let Some(direct) = direct {
                movement.path = Some(direct);
            } else {
                let path = if enforce_step_limits {
                    nav.find_path(actor.position, target)
                } else {
                    nav.find_path_ignoring_steps(actor.position, target)
                };
                match path {
                    Ok(path) => movement.path = Some(path),
                    Err(_) => movement.path_failed = true,
                }
            }
        }
    }
    if movement.path_failed {
        actor.velocity = WorldPoint::ZERO;
        return MoveOutcome::Blocked;
    }
    let old_position = actor.position;
    let mut position = old_position;
    let mut remaining = speed * dt;
    if let Some(path) = movement.path.as_ref() {
        loop {
            if movement.next_waypoint < path.waypoints.len() {
                let waypoint = path.waypoints[movement.next_waypoint];
                let to = waypoint - position;
                let dist = to.length();
                if dist <= WAYPOINT_EPSILON {
                    movement.next_waypoint += 1;
                    continue;
                }
                if remaining <= 0.0 {
                    break;
                }
                let step = remaining.min(dist);
                position += to / dist * step;
                remaining -= step;
                if step >= dist - WAYPOINT_EPSILON {
                    movement.next_waypoint += 1;
                    if remaining <= 0.0 {
                        break;
                    }
                    continue;
                }
                break;
            } else {
                let to = target - position;
                let dist = to.length();
                if dist <= stop || remaining <= 0.0 {
                    break;
                }
                let max_move = if stop > 0.0 {
                    (dist - stop).max(0.0)
                } else {
                    dist
                };
                let step = remaining.min(max_move).min(dist);
                if step > 0.0 {
                    position += to / dist * step;
                }
                break;
            }
        }
    } else {
        let to = target - position;
        let dist = to.length();
        let max_move = if stop > 0.0 {
            (dist - stop).max(0.0)
        } else {
            dist
        };
        let step = remaining.min(max_move).min(dist);
        if step > 0.0 && dist > 0.0 {
            position += to / dist * step;
        }
    }
    let delta = position - old_position;
    if enforce_step_limits {
        if let Some(nav) = nav {
            if !nav.step_allowed(old_position, position) {
                actor.velocity = WorldPoint::ZERO;
                return MoveOutcome::Blocked;
            }
        }
    }
    let moved = delta.length_sq() > 1.0e-12;
    actor.position = position;
    if moved {
        actor.velocity = delta / dt;
        actor.facing = normalize_angle(delta.y.atan2(delta.x));
    } else {
        actor.velocity = WorldPoint::ZERO;
    }
    if actor.position.distance(target) <= stop + ARRIVAL_EPSILON {
        movement.reset();
        MoveOutcome::Arrived
    } else {
        MoveOutcome::Moving
    }
}

/// Point a controller at an actor/point target for helpers/tests.
pub fn controller_label(controller: Option<&Controller>) -> ControllerLabel {
    controller.map_or(ControllerLabel::Idle, |controller| controller.kind.label())
}

/// Compute facing toward `target` (exported helper for renderer/tests).
pub fn facing_to(origin: WorldPoint, target: WorldPoint) -> f32 {
    angle_to(origin, target)
}
