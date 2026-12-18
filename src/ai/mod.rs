//! AI module (Phase 4.3).
//!
//! Clean-room deterministic model of `data\ai.dll`'s NPC AI: frame time
//! accumulation and outer/inner substep splitting, plain actor state, a
//! stackable controller state machine (engage, wander, follow, attack, move,
//! look-at), a fallback navigation grid and `pathfind.tyy`/`pathfind.tyz`
//! loaders, script-facing AI command/predicate handlers, and read-only
//! snapshots.
//!
//! The module is independent of `crate::entity`, `crate::session`,
//! `crate::world`, `crate::script`, and `crate::combat`. Integration hooks:
//!
//! - **Entity store**: [`ActorSpawn::character`] stores a [`CharacterRef`].
//!   The session maps it to its character record and calls [`AiEngine`]
//!   hooks (`notify_damaged`, `notify_death`, `set_target`,
//!   `notify_provoked`, `set_busy_guard`) when combat/script events happen.
//! - **World map**: implement [`nav::AiMapSource`] for `WorldMap`-like data
//!   using `surface_at` (category/params from `hcoll.dat`, `invis.dat`, `.spt`)
//!   and `walkable` (`hcoll == 0`), then call [`NavGrid::from_map_source`] or
//!   [`AiEngine::from_map_source`]. [`NavGrid::from_hcoll_invis`] is a
//!   flat-cell fallback helper.
//! - **Combat**: install a [`engine::CombatRequestHook`] or drain
//!   [`AiEngine::take_attack_requests`]. [`AttackRequest::actor_kind`] carries
//!   the actor kind used by the engine contact responses (kind `4` base 50,
//!   kind `2` script/FX branch).
//! - **Script VM**: convert `crate::script::host::Value` arguments to `&str`
//!   and call [`script::handle_script_command`] with a [`script::ScriptWorld`]
//!   that resolves `spos.dat`/`tele.dat`/`hexstone.dat` names. Route
//!   [`script::is_ai_predicate`] atoms to
//!   [`script::handle_script_predicate`].
//! - **Save**: preserve opaque `s_ai.sav` bytes with
//!   [`AiEngine::set_save_passthrough`]; they are carried through
//!   [`snapshot::AiSnapshot::save_passthrough`].
//!
//! See `docs/notes/ai-implementation.md` for verified versus approximated
//! behavior and full integration notes.

pub mod actor;
pub mod collision;
pub mod controller;
pub mod engine;
pub mod error;
pub mod geometry;
pub mod nav;
pub mod pathfind;
pub mod script;
pub mod snapshot;

pub use actor::{ActorAnimation, ActorId, ActorKind, ActorSpawn, AiActor, CharacterRef, WalkMode};
pub use collision::{
    BoundingExtents, COLLISION_FLAG_BLOCKER_80, COLLISION_FLAG_FACING_LIMITER,
    COLLISION_FLAG_LOW_PAIR_MASK, COLLISION_FLAG_LOW_PAIR_VALUE, COLLISION_FLAG_OTHER_SKIP_300,
    COLLISION_FLAG_OTHER_SKIP_800, COLLISION_FLAG_SELF_SKIP_MASK,
    COLLISION_FLAG_SPECIAL_CELL_CLEAR, CollisionContactCallback, CollisionProxy, CollisionShape,
    clear_special_cell_flag, collision_filters_allow, direct_segment_hit, dispatch_collision,
    has_facing_limiter, segment_intersects_extents, segment_intersects_proxy,
};
pub use controller::{
    ATTACK_APPROACH_EXIT_DISTANCE, ATTACK_APPROACH_START_DISTANCE, ATTACK_COOLDOWN_BASE,
    ATTACK_COOLDOWN_JITTER, AiAttackTiming, AttackController, AttackPhase, AttackStyle, Controller,
    ControllerKind, ControllerLabel, ENGAGE_BASE_ARRIVAL, ENGAGE_PATH_MARGIN, EngageController,
    EngageTarget, FOLLOW_RANGE_LONG, FOLLOW_RANGE_NORMAL, FollowController, LookAtController,
    LookAtTarget, MoveToController, MovementState, RESTRICTED_ATTACK_LEASH_DISTANCE,
    RESTRICTED_WANDER_LEASH_DISTANCE, RESTRICTED_WANDER_RETURN_DISTANCE,
    WANDER_MAX_REFILL_WAYPOINTS, WANDER_PATH_MARGIN, WanderController, WanderPhase,
};
pub use engine::{
    ACP_SUBSTEP_CONSTANT, ACP_SUBSTEP_RATE, AiClock, AiConfig, AiEngine, AiRng, AttackRequest,
    CombatRequestHook, DEFAULT_CONTEXT_0X24, DEFAULT_MAX_INNER_SUBSTEPS,
    DEFAULT_MAX_OUTER_SUBSTEPS, SubstepPlan, original_busy_guard, original_busy_guard_with_root,
    plan_substeps,
};
pub use error::AiError;
pub use geometry::{
    GridCoord, WORLD_UNITS_PER_CELL, WORLD_UNITS_PER_CELL_I32, WorldPoint, WorldRect, angle_to,
    normalize_angle,
};
pub use nav::{
    AI_SURFACE_CATEGORY_REMAP, AI_SURFACE_RAW_CATEGORY, AiMapSource, AiSurface, DirectPathProvider,
    GridSearchWindow, NavCell, NavGrid, Path, PathEnd, PathError, PathProvider,
    remap_surface_category,
};
pub use pathfind::{
    PATHFIND_TYY_HEADER_LEN, PATHFIND_TYZ_HEADER_LEN, PathfindError, PathfindTyy,
    PathfindTyyBRecord, PathfindTyyCRecord, PathfindTyyHeader, PathfindTyz, load_pathfind_tyy,
    load_pathfind_tyz,
};
pub use script::{
    AI_PREDICATE_PREFIXES, CommandOutcome, CommandRejectReason, NamedPositions, ScriptWorld,
    handle_script_command, handle_script_command_without_world, handle_script_predicate,
    is_ai_command, is_ai_predicate,
};
pub use snapshot::{ActorSnapshot, AiSnapshot, ControllerStackSnapshot};
