//! Combat module (Phase 4.4).
//!
//! This module owns deterministic armored damage (`0x0045ce20`), the scripted
//! elemental resistance core (`0x0045df48`), hit callbacks (`+0x198`/`+0xc8`),
//! shared HP/death/respawn rules (`0x0045e1ac`), attack controller timing and
//! the shared busy guard, reward hooks, script command/predicate dispatch, and
//! read-only snapshots.
//!
//! It is independent of the live entity and AI types. `CombatWorld` is the
//! adapter trait implemented by the session/entity layer; the mapping to
//! character offsets is documented on the trait in [`state`].
//! See `docs/notes/combat-implementation.md` for the full API and integration
//! notes.

mod actions;
mod damage;
mod error;
mod rng;
mod spatial;
mod state;
mod types;

pub use actions::{
    ACTION_ANIMATION_FRAME_MS, ACTION_FALLBACK_RANGED_REACH, AbilityTimingData,
    ActionAnimationSelection, AttackActionError, AttackActionKind, AttackActionProfile,
    AttackHitShape, UNARMED_ACTION_ID, UNARMED_ANIMATION_CLIP,
};
pub use damage::{
    CONTACT_198_BASE_DAMAGE, CONTACT_198_WEIGHTS, CONTACT_C8_BASE_DAMAGE, CONTACT_C8_WEIGHTS,
    LEVEL_VARIANCE_CLAMP_INDEX, LEVEL_VARIANCE_HIGH_LEVEL_STEP, LEVEL_VARIANCE_TABLE, RAND_SCALE,
    armored_damage, elemental_resistance_delta, level_variance_range, trunc_f64_to_i32,
};
pub use error::CombatError;
pub use rng::{CombatRng, MsVcRand, StubRng};
pub use spatial::{
    ATTACK_RANGE_EPSILON, AttackGeometryMiss, CART_COLLISION_RADIUS, CHARACTER_COLLISION_RADIUS,
    DOOR_COLLISION_RADIUS, MELEE_ATTACK_HALF_ARC, MELEE_ATTACK_REACH, MELEE_CONTACT_REACH_MARGIN,
    OBJECT_COLLISION_RADIUS, check_attack_geometry, check_attack_range_and_arc,
    line_of_sight_clear, melee_contact_reach,
};
pub use state::{
    ATTACK_COMMANDS, ATTACK_WRAPPER_ATTACK_DISTANCE, ATTACK_WRAPPER_COOLDOWN_JITTER_MS,
    ATTACK_WRAPPER_COOLDOWN_MAX_MS, ATTACK_WRAPPER_COOLDOWN_MIN_MS, ATTACK_WRAPPER_COOLDOWN_MS,
    ATTACK_WRAPPER_ENGAGE_DISTANCE, ATTACK_WRAPPER_WINDOW_MS, AttackActorSnapshot, AttackCommand,
    AttackIssueOutcome, AttackPhase, AttackRequest, AttackTiming, CombatCommandResult, CombatEvent,
    CombatSlotState, CombatSnapshot, CombatState, CombatTickReport, CombatWorld,
    DEFAULT_ATTACK_COOLDOWN_MS, DEFAULT_ATTACK_WINDOW_MS, DamageOutcome, DamageSkipReason,
    RewardHook, select_death_animation_code, select_death_animation_code_with_flag,
    wrapper_attack_timing,
};
pub use types::{
    CombatantId, DamageMode, DamageWeights, DefenseGroup, DefenseProfile, Element,
    weapon_damage_mode,
};

/// Canonical lowercase script command names handled by
/// [`CombatState::handle_command`]. Sorted.
pub const COMBAT_COMMANDS: &[&str] = &[
    "airdamage",
    "airdamagena",
    "attackdemo",
    "attackdemo2",
    "awardep",
    "changexp",
    "cleardamaged",
    "earthdamage",
    "earthdamagena",
    "firedamage",
    "firedamagena",
    "meleeattack",
    "meleeattackblands",
    "normaldamage",
    "normaldamagena",
    "spiritdamage",
    "spiritdamagena",
    "staticattack",
    "staticmeleeattack",
    "staticmeleeattackblands",
    "subtracthp",
    "waterdamage",
    "waterdamagena",
];

/// Canonical lowercase predicate prefixes handled by
/// [`CombatState::handle_predicate`]. Sorted.
pub const COMBAT_PREDICATE_PREFIXES: &[&str] = &["damaged-", "incombat-", "isdead-"];

/// Return true when `name` is a combat script command (case-insensitive).
pub fn handles_command(name: &str) -> bool {
    COMBAT_COMMANDS
        .iter()
        .any(|command| command.eq_ignore_ascii_case(name))
}

/// Return true when `atom` starts with a combat predicate prefix
/// (case-insensitive).
pub fn handles_predicate(atom: &str) -> bool {
    COMBAT_PREDICATE_PREFIXES.iter().any(|prefix| {
        atom.get(..prefix.len())
            .map(|head| head.eq_ignore_ascii_case(prefix))
            .unwrap_or(false)
    })
}
