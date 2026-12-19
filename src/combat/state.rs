//! Combat runtime state, attack controllers, damage/death application, reward
//! hooks, script command/predicate dispatch, and snapshots.
//!
//! The live entity and AI stores are reached through [`CombatWorld`]. This
//! keeps the combat module independent of the evolving `crate::entity` and
//! `crate::ai` types while preserving the verified ordering: set the damaged
//! flag, notify the AI hook, then change HP, then run death/player rules.

use std::collections::BTreeMap;

use super::actions::{ActionAnimationSelection, AttackActionProfile};
use super::damage::{
    CONTACT_198_BASE_DAMAGE, CONTACT_198_WEIGHTS, CONTACT_C8_BASE_DAMAGE, CONTACT_C8_WEIGHTS,
    RAND_SCALE, armored_damage, elemental_resistance_delta, trunc_f64_to_i32,
};
use super::error::CombatError;
use super::rng::CombatRng;
use super::types::{CombatantId, DamageMode, DamageWeights, DefenseProfile, Element};

/// Verified attack-action timing constants from the `0x20`-byte attack helper
/// object (`0x44960000` and `0x451c4000`). The exact meaning of per-action
/// `actions.dat` columns is still open; this model uses them as the active
/// attack window and the shared post-attack cooldown.
pub const DEFAULT_ATTACK_WINDOW_MS: f64 = 1200.0;
/// Post-window cooldown duration in milliseconds.
pub const DEFAULT_ATTACK_COOLDOWN_MS: f64 = 2500.0;

/// Outer attack/approach wrapper (`0x1007c54c`) attack-distance threshold:
/// the wrapper field `+0x10 = 1200.0f`. When an inner controller exists and
/// the actor is within this distance the current attack completes.
pub const ATTACK_WRAPPER_ATTACK_DISTANCE: f32 = 1200.0;
/// Outer attack/approach wrapper engage threshold: field `+0x14 = 2500.0f`.
/// With no inner controller and distance above this value an Engage
/// controller is created.
pub const ATTACK_WRAPPER_ENGAGE_DISTANCE: f32 = 2500.0;
/// Shared timer constant (`+0x18 = 2500.0f`) used for the post-attack delay.
pub const ATTACK_WRAPPER_COOLDOWN_MS: f64 = 2500.0;
/// Active attack window constant (`+0x10 = 1200.0f` as milliseconds in the
/// attack helper object); per-action mapping remains open.
pub const ATTACK_WRAPPER_WINDOW_MS: f64 = 1200.0;
/// Random cooldown jitter range: `FUN_1005c5f0(1100.0)` returns `[0, 1100)`.
pub const ATTACK_WRAPPER_COOLDOWN_JITTER_MS: f64 = 1100.0;
/// Minimum next-attack delay (`2500 + 0`).
pub const ATTACK_WRAPPER_COOLDOWN_MIN_MS: f64 = ATTACK_WRAPPER_COOLDOWN_MS;
/// Maximum next-attack delay (`2500 + 1100`, exclusive upper endpoint).
pub const ATTACK_WRAPPER_COOLDOWN_MAX_MS: f64 =
    ATTACK_WRAPPER_COOLDOWN_MS + ATTACK_WRAPPER_COOLDOWN_JITTER_MS;

/// Attack script commands handled by the combat module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttackCommand {
    AttackDemo,
    AttackDemo2,
    StaticAttack,
    MeleeAttack,
    StaticMeleeAttack,
    MeleeAttackBlands,
    StaticMeleeAttackBlands,
}

/// All seven attack command variants in canonical order.
pub const ATTACK_COMMANDS: [AttackCommand; 7] = [
    AttackCommand::AttackDemo,
    AttackCommand::AttackDemo2,
    AttackCommand::StaticAttack,
    AttackCommand::MeleeAttack,
    AttackCommand::StaticMeleeAttack,
    AttackCommand::MeleeAttackBlands,
    AttackCommand::StaticMeleeAttackBlands,
];

impl AttackCommand {
    /// Parse a script command name (case-insensitive).
    pub fn from_script_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "attackdemo" => Some(Self::AttackDemo),
            "attackdemo2" => Some(Self::AttackDemo2),
            "staticattack" => Some(Self::StaticAttack),
            "meleeattack" => Some(Self::MeleeAttack),
            "staticmeleeattack" => Some(Self::StaticMeleeAttack),
            "meleeattackblands" => Some(Self::MeleeAttackBlands),
            "staticmeleeattackblands" => Some(Self::StaticMeleeAttackBlands),
            _ => None,
        }
    }

    /// Return the canonical lowercase script command name.
    pub const fn script_name(self) -> &'static str {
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

    /// `AttackDemo` accepts both 2-token and 3-token script forms; the third
    /// token is ignored. The other six commands require exactly 2 tokens
    /// (the command plus one actor name).
    pub const fn allows_extra_argument(self) -> bool {
        matches!(self, Self::AttackDemo)
    }
}

/// Attack controller timing in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackTiming {
    pub window_ms: f64,
    pub cooldown_ms: f64,
}

impl AttackTiming {
    /// Verified attack-wrapper defaults (`1200 ms` window, `2500 ms` base
    /// cooldown, plus optional `[0, 1100) ms` jitter through
    /// [`AttackTiming::with_wrapper_cooldown_roll`]).
    pub const fn wrapper() -> Self {
        Self {
            window_ms: ATTACK_WRAPPER_WINDOW_MS,
            cooldown_ms: ATTACK_WRAPPER_COOLDOWN_MS,
        }
    }

    /// Next-attack delay range `[2500, 3600)` ms from the verified wrapper
    /// constants.
    pub const fn wrapper_cooldown_range_ms() -> (f64, f64) {
        (
            ATTACK_WRAPPER_COOLDOWN_MIN_MS,
            ATTACK_WRAPPER_COOLDOWN_MAX_MS,
        )
    }

    /// Apply a deterministic random roll in `[0, 1]` to the wrapper cooldown
    /// (`FUN_1005c5f0(1100.0) + 2500.0`).
    pub fn with_wrapper_cooldown_roll(mut self, roll: f64) -> Self {
        let clamped = if roll.is_finite() {
            roll.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.cooldown_ms = ATTACK_WRAPPER_COOLDOWN_MS + clamped * ATTACK_WRAPPER_COOLDOWN_JITTER_MS;
        self
    }
}

impl Default for AttackTiming {
    fn default() -> Self {
        Self {
            window_ms: DEFAULT_ATTACK_WINDOW_MS,
            cooldown_ms: DEFAULT_ATTACK_COOLDOWN_MS,
        }
    }
}

/// Request to install an attack controller on an actor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttackRequest {
    pub actor: CombatantId,
    pub command: AttackCommand,
    pub timing: AttackTiming,
}

/// Phase of an attack controller slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttackPhase {
    /// No attack controller and no cooldown.
    Idle,
    /// Attack windup from decoded action frame data (not used by legacy
    /// wrapper-only slots, which start directly in `Active`).
    Windup,
    /// The active attack window (`1200 ms` default) is running.
    Active,
    /// Post-active recovery from decoded action frame data.
    Recovery,
    /// The active/recovery window closed; the shared cooldown (`2500 ms`
    /// default) is running.
    Cooldown,
}

/// Outcome of `issue_attack`/`issue_attack_request`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttackIssueOutcome {
    Started {
        actor: CombatantId,
        command: AttackCommand,
    },
    RejectedBusy {
        actor: CombatantId,
        command: AttackCommand,
        /// An active/cooldown combat-owned command when the rejection came
        /// from the combat controller; `None` for an external AI busy guard.
        active: Option<AttackCommand>,
    },
}

/// One reported attack slot.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackActorSnapshot {
    pub actor: CombatantId,
    pub command: AttackCommand,
    /// Decoded action ID for action-driven attacks; `None` for legacy wrapper
    /// command slots.
    pub action_id: Option<i32>,
    /// Decoded action frame index (`actions.dat` token 15) when present.
    pub frame_index: Option<u16>,
    pub phase: AttackPhase,
    /// Shared busy guard state: true while the controller or its cooldown is
    /// active.
    pub busy: bool,
    /// True only while the controller is in the [`AttackPhase::Active`] window.
    pub controller_active: bool,
    pub elapsed_ms: f64,
    pub windup_remaining_ms: f64,
    pub window_remaining_ms: f64,
    pub recovery_remaining_ms: f64,
    pub cooldown_remaining_ms: f64,
    pub cooldown_ms: f64,
}

/// Read-only combat state snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatSnapshot {
    /// Attack slots sorted by actor ID.
    pub actors: Vec<AttackActorSnapshot>,
    /// Pending events since the last `drain_events`, including damage, death,
    /// attack, and reward events.
    pub pending_events: Vec<CombatEvent>,
}

/// Reason a hit or HP change was skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageSkipReason {
    /// Target HP was already zero before the operation.
    AlreadyDead,
    /// Player had the `+0xa8 & 2` skip-damage guard bit set.
    PlayerFlag2Guard,
    /// The simplified relation hook returned `3` (damage suppressed).
    RelationBlocked,
    /// Callback `+0xc8` source actor kind was not `4`.
    ActorKindNotFour,
}

/// Result of applying a hit or scripted damage/HP change.
#[derive(Debug, Clone, PartialEq)]
pub struct DamageOutcome {
    pub target: CombatantId,
    pub applied: bool,
    pub skip_reason: Option<DamageSkipReason>,
    /// Signed HP delta applied (negative reduces HP, positive heals).
    pub delta: i32,
    pub hp_before: i16,
    pub hp_after: i16,
    /// True when the target ended this operation dead at zero HP.
    pub died: bool,
    /// True when a player at zero HP was restored to maximum HP.
    pub respawned: bool,
    /// Death/hurt animation code passed to AI `+0xa8`, when one was selected.
    pub death_code: Option<u8>,
}

/// Reward hook data stored as a pending event. The original EP/XP profile
/// offsets are open, so the module records the key and optional flag value
/// instead of mutating an unverified field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewardHook {
    AwardEp {
        key: String,
        value: Option<i16>,
    },
    ChangeXp {
        target: String,
        key: String,
        value: Option<i16>,
    },
}

impl RewardHook {
    /// Optional flag value looked up through `CombatWorld::lookup_flag`.
    pub fn value(&self) -> Option<i16> {
        match self {
            Self::AwardEp { value, .. } | Self::ChangeXp { value, .. } => *value,
        }
    }
}

/// Pending combat event for snapshots and session integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CombatEvent {
    AttackStarted {
        actor: CombatantId,
        command: AttackCommand,
    },
    /// Action-driven attack started with decoded animation selection and
    /// timing. Emitted in addition to [`CombatEvent::AttackStarted`].
    ActionAttackStarted {
        actor: CombatantId,
        action_id: i32,
        frame_index: u16,
        animation: ActionAnimationSelection,
    },
    /// Action-driven attack entered its active window. Session layers apply
    /// spatial hit checks and damage on this event.
    ActionAttackActive {
        actor: CombatantId,
        action_id: i32,
        frame_index: u16,
    },
    AttackRejectedBusy {
        actor: CombatantId,
        command: AttackCommand,
        active: Option<AttackCommand>,
    },
    AttackControllerInterrupted {
        actor: CombatantId,
        command: AttackCommand,
    },
    AttackWindowClosed {
        actor: CombatantId,
        command: AttackCommand,
    },
    AttackCooldownFinished {
        actor: CombatantId,
        command: AttackCommand,
    },
    DamageApplied {
        target: CombatantId,
        delta: i32,
        source: Option<CombatantId>,
        hp_before: i16,
        hp_after: i16,
        died: bool,
    },
    DeathAnimation {
        target: CombatantId,
        code: u8,
    },
    PlayerRespawned {
        target: CombatantId,
        hp: i16,
    },
    PlayerDied {
        target: CombatantId,
    },
    DamagedCleared {
        target: CombatantId,
    },
    Reward {
        hook: RewardHook,
    },
}

/// Result of `handle_command`.
#[derive(Debug, Clone, PartialEq)]
pub enum CombatCommandResult {
    Attack(AttackIssueOutcome),
    Damage(DamageOutcome),
    DamagedCleared {
        target: CombatantId,
        was_damaged: bool,
    },
    RewardRecorded {
        hook: RewardHook,
    },
}

/// Report returned by `CombatState::tick`.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatTickReport {
    pub events: Vec<CombatEvent>,
}

/// Bridge from combat logic to the live entity/AI stores and hooks.
///
/// Required methods cover character lookup and stats. All hook methods have
/// defaults, so simple test worlds only need the stat methods.
///
/// Mapping notes:
/// - `hp`, `max_hp`, `set_hp`: character `+0x2c` (`i16`) and `+0x2e` (`i16`).
/// - `damage_flags`: character `+0xa8` byte; bit 0 is the damaged flag, bit 1
///   is the skip-FX/player-guard flag.
/// - `set_damaged`: set or clear bit 0 only; preserve the other bits.
/// - `defense_profile`: level at `+0x24`; group stats/factors at `+0x3c`/`+0x40`,
///   `+0x4e`/`+0x50`, `+0x5e`/`+0x60`, `+0x6e`/`+0x70`.
/// - `elemental_resistance`: `+0x90` fire, `+0x94` spirit, `+0x98` air,
///   `+0x9c` earth, `+0xa0` water.
/// - `actor_kind`: AI actor `+0x13c` through engine/AI `vtable+0x25c`; callback
///   `+0xc8` checks for kind `4`.
/// - `ai_busy`: AI `vtable+0xb4` guard; nonzero rejects attack commands.
/// - `clear_controller` / `on_attack_started`: controller destructor at
///   `actor+0x130` and installation hooks.
/// - `notify_damaged`: AI `vtable+0xa4` hook called after setting the damaged
///   bit and before changing HP.
/// - `notify_death_animation`: AI `vtable+0xa8(actor, code)` with codes `0..=7`.
/// - `player_respawn_on_zero`: `DAT_0355632c != 0` (restore max HP).
/// - `generic_death_on_player_zero`: `DAT_0357dbd0 != 0` (player falls through
///   to generic death cleanup instead of the player death handler).
/// - `damage_relation`: simplified `FUN_00689aa0` relation value; `-1` is the
///   "no relation table" path and normalizes to `0`; `3` blocks damage.
/// - `death_animation_style`: simplified `FUN_0045fe8c` outcome.
/// - `lookup_flag`: script flag/CFlags value for `AwardEP`/`ChangeXP`.
/// - `on_award_ep` / `on_change_xp`: reward mutation hooks (`AwardEP` applies
///   EP/level progression; `ChangeXP` writes the matched cinfo profile `+0x4c`).
pub trait CombatWorld {
    fn resolve_name(&self, name: &str) -> Option<CombatantId>;
    fn contains(&self, id: CombatantId) -> bool;
    fn defense_profile(&self, id: CombatantId) -> DefenseProfile;
    fn elemental_resistance(&self, id: CombatantId, element: Element) -> f32;
    fn hp(&self, id: CombatantId) -> i16;
    fn max_hp(&self, id: CombatantId) -> i16;
    fn set_hp(&mut self, id: CombatantId, hp: i16);
    fn damage_flags(&self, id: CombatantId) -> u8;
    fn set_damaged(&mut self, id: CombatantId, damaged: bool);
    fn is_player(&self, id: CombatantId) -> bool;

    fn actor_kind(&self, _id: CombatantId) -> i32 {
        0
    }
    fn ai_busy(&self, _id: CombatantId) -> bool {
        false
    }
    fn clear_controller(&mut self, _id: CombatantId) {}
    fn on_attack_started(&mut self, _id: CombatantId, _request: &AttackRequest) {}
    fn notify_damaged(&mut self, _id: CombatantId, _delta: i32) {}
    fn notify_death_animation(&mut self, _id: CombatantId, _code: u8) {}
    fn damage_relation(&self, _id: CombatantId) -> i32 {
        -1
    }
    fn death_animation_style(&self, _id: CombatantId) -> i32 {
        0
    }
    /// `FUN_00689b20`: cinfo profile `+0x34` special death flag. When
    /// nonzero, `0x0045ff3c` returns death code `4` without consuming RNG.
    fn special_death_flag(&self, _id: CombatantId) -> bool {
        false
    }
    fn player_respawn_on_zero(&self) -> bool {
        false
    }
    fn generic_death_on_player_zero(&self) -> bool {
        false
    }
    fn on_player_died(&mut self, _id: CombatantId) {}
    fn in_combat(&self, _id: CombatantId) -> bool {
        false
    }
    fn lookup_flag(&self, _key: &str) -> Option<i16> {
        None
    }
    fn on_award_ep(&mut self, _key: &str) {}
    fn on_change_xp(&mut self, _target: &str, _key: &str) {}
    fn on_damaged_cleared(&mut self, _id: CombatantId) {}
}

#[derive(Debug, Clone, PartialEq)]
struct ActionAttackSlot {
    action_id: i32,
    frame_index: u16,
    animation: ActionAnimationSelection,
    windup_ms: f64,
    recovery_ms: f64,
}

#[derive(Debug, Clone)]
struct AttackSlot {
    command: AttackCommand,
    timing: AttackTiming,
    phase: AttackPhase,
    elapsed_ms: f64,
    windup_remaining_ms: f64,
    window_remaining_ms: f64,
    recovery_remaining_ms: f64,
    cooldown_remaining_ms: f64,
    action: Option<ActionAttackSlot>,
}

impl AttackSlot {
    fn new(command: AttackCommand, timing: AttackTiming) -> Self {
        Self {
            command,
            timing,
            phase: AttackPhase::Active,
            elapsed_ms: 0.0,
            windup_remaining_ms: 0.0,
            window_remaining_ms: timing.window_ms,
            recovery_remaining_ms: 0.0,
            cooldown_remaining_ms: 0.0,
            action: None,
        }
    }

    fn new_action(
        command: AttackCommand,
        profile: &AttackActionProfile,
    ) -> Result<Self, CombatError> {
        let finishes_invalid = |message: &str| CombatError::InvalidArgument {
            command: "attack".to_owned(),
            message: message.to_owned(),
        };
        if !profile.windup_ms.is_finite()
            || profile.windup_ms < 0.0
            || !profile.active_ms.is_finite()
            || profile.active_ms <= 0.0
            || !profile.recovery_ms.is_finite()
            || profile.recovery_ms < 0.0
            || !profile.cooldown_ms.is_finite()
            || profile.cooldown_ms < 0.0
        {
            return Err(finishes_invalid(
                "attack action timing must be finite with nonnegative phases and a positive active window",
            ));
        }
        let phase = if profile.windup_ms > 0.0 {
            AttackPhase::Windup
        } else if profile.active_ms > 0.0 {
            AttackPhase::Active
        } else {
            AttackPhase::Recovery
        };
        Ok(Self {
            command,
            timing: AttackTiming {
                window_ms: profile.active_ms,
                cooldown_ms: profile.cooldown_ms,
            },
            phase,
            elapsed_ms: 0.0,
            windup_remaining_ms: profile.windup_ms,
            window_remaining_ms: profile.active_ms,
            recovery_remaining_ms: profile.recovery_ms,
            cooldown_remaining_ms: 0.0,
            action: Some(ActionAttackSlot {
                action_id: profile.action_id,
                frame_index: profile.frame_index,
                animation: profile.animation.clone(),
                windup_ms: profile.windup_ms,
                recovery_ms: profile.recovery_ms,
            }),
        })
    }

    fn snapshot(&self, actor: CombatantId) -> AttackActorSnapshot {
        AttackActorSnapshot {
            actor,
            command: self.command,
            action_id: self.action.as_ref().map(|action| action.action_id),
            frame_index: self.action.as_ref().map(|action| action.frame_index),
            phase: self.phase,
            busy: self.phase != AttackPhase::Idle,
            controller_active: self.phase == AttackPhase::Active,
            elapsed_ms: self.elapsed_ms,
            windup_remaining_ms: self.windup_remaining_ms,
            window_remaining_ms: self.window_remaining_ms,
            recovery_remaining_ms: self.recovery_remaining_ms,
            cooldown_remaining_ms: self.cooldown_remaining_ms,
            cooldown_ms: self.timing.cooldown_ms,
        }
    }
}

/// Persisted attack-slot fields used by session save/load.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatSlotState {
    pub actor: CombatantId,
    pub command: AttackCommand,
    pub window_ms: f64,
    pub cooldown_ms: f64,
    pub phase: AttackPhase,
    pub elapsed_ms: f64,
    pub window_remaining_ms: f64,
    pub cooldown_remaining_ms: f64,
}

/// Mutable combat runtime state.
#[derive(Debug, Clone, Default)]
pub struct CombatState {
    attacks: BTreeMap<CombatantId, AttackSlot>,
    events: Vec<CombatEvent>,
}

impl CombatState {
    /// Create empty combat state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Export active attack slots in ascending actor order.
    pub fn slot_states(&self) -> Vec<CombatSlotState> {
        self.attacks
            .iter()
            .map(|(actor, slot)| CombatSlotState {
                actor: *actor,
                command: slot.command,
                window_ms: slot.timing.window_ms,
                cooldown_ms: slot.timing.cooldown_ms,
                phase: slot.phase,
                elapsed_ms: slot.elapsed_ms,
                window_remaining_ms: slot.window_remaining_ms,
                cooldown_remaining_ms: slot.cooldown_remaining_ms,
            })
            .collect()
    }

    /// Validate and restore active attack slots from saved state.
    pub fn restore_slot_states(&mut self, slots: &[CombatSlotState]) -> Result<(), CombatError> {
        for slot in slots {
            if !slot.window_ms.is_finite()
                || slot.window_ms <= 0.0
                || !slot.cooldown_ms.is_finite()
                || slot.cooldown_ms < 0.0
                || !slot.elapsed_ms.is_finite()
                || slot.elapsed_ms < 0.0
                || !slot.window_remaining_ms.is_finite()
                || slot.window_remaining_ms < 0.0
                || !slot.cooldown_remaining_ms.is_finite()
                || slot.cooldown_remaining_ms < 0.0
            {
                return Err(CombatError::InvalidArgument {
                    command: "attack".to_owned(),
                    message: "saved attack slot timing is invalid".to_owned(),
                });
            }
            if slot.phase == AttackPhase::Idle {
                return Err(CombatError::InvalidArgument {
                    command: "attack".to_owned(),
                    message: "saved attack slot cannot be idle".to_owned(),
                });
            }
            if self.attacks.contains_key(&slot.actor) {
                return Err(CombatError::InvalidArgument {
                    command: "attack".to_owned(),
                    message: format!("duplicate saved attack slot for actor {}", slot.actor),
                });
            }
            self.attacks.insert(
                slot.actor,
                AttackSlot {
                    command: slot.command,
                    timing: AttackTiming {
                        window_ms: slot.window_ms,
                        cooldown_ms: slot.cooldown_ms,
                    },
                    phase: slot.phase,
                    elapsed_ms: slot.elapsed_ms,
                    windup_remaining_ms: 0.0,
                    window_remaining_ms: slot.window_remaining_ms,
                    recovery_remaining_ms: 0.0,
                    cooldown_remaining_ms: slot.cooldown_remaining_ms,
                    action: None,
                },
            );
        }
        Ok(())
    }

    /// Return all pending events in order.
    pub fn events(&self) -> &[CombatEvent] {
        &self.events
    }

    /// Take all pending events, leaving the pending list empty.
    pub fn drain_events(&mut self) -> Vec<CombatEvent> {
        std::mem::take(&mut self.events)
    }

    /// Return pending reward hooks without draining them.
    pub fn pending_rewards(&self) -> Vec<RewardHook> {
        self.events
            .iter()
            .filter_map(|event| match event {
                CombatEvent::Reward { hook } => Some(hook.clone()),
                _ => None,
            })
            .collect()
    }

    /// Return a read-only snapshot of active attack slots and pending events.
    pub fn snapshot(&self) -> CombatSnapshot {
        let actors = self
            .attacks
            .iter()
            .map(|(actor, slot)| slot.snapshot(*actor))
            .collect();
        CombatSnapshot {
            actors,
            pending_events: self.events.clone(),
        }
    }

    /// Return true when the combat-owned busy guard blocks `actor`.
    pub fn is_busy(&self, actor: CombatantId) -> bool {
        self.attacks.contains_key(&actor)
    }

    /// Remove any active attack slot for `actor` (death/respawn cleanup).
    pub fn clear_actor(&mut self, actor: CombatantId) -> bool {
        self.attacks.remove(&actor).is_some()
    }

    /// Return the phase for `actor` (`Idle` when no slot exists).
    pub fn attack_phase(&self, actor: CombatantId) -> AttackPhase {
        self.attacks
            .get(&actor)
            .map(|slot| slot.phase)
            .unwrap_or(AttackPhase::Idle)
    }

    /// Return the snapshot entry for one actor, if a slot exists.
    pub fn attack_snapshot(&self, actor: CombatantId) -> Option<AttackActorSnapshot> {
        self.attacks.get(&actor).map(|slot| slot.snapshot(actor))
    }

    /// Issue an attack command with default timing.
    pub fn issue_attack(
        &mut self,
        world: &mut dyn CombatWorld,
        actor: CombatantId,
        command: AttackCommand,
    ) -> Result<AttackIssueOutcome, CombatError> {
        self.issue_attack_request(
            world,
            AttackRequest {
                actor,
                command,
                timing: AttackTiming::default(),
            },
        )
    }

    /// Issue an attack using the verified wrapper cooldown jitter
    /// (`2500 + roll * 1100` ms) with a deterministic caller roll in
    /// `[0, 1]`.
    pub fn issue_attack_with_wrapper_roll(
        &mut self,
        world: &mut dyn CombatWorld,
        actor: CombatantId,
        command: AttackCommand,
        cooldown_roll: f64,
    ) -> Result<AttackIssueOutcome, CombatError> {
        self.issue_attack_request(
            world,
            AttackRequest {
                actor,
                command,
                timing: wrapper_attack_timing(cooldown_roll),
            },
        )
    }

    /// Validate and install an attack controller request.
    ///
    /// The shared busy guard combines the external AI busy hook (`vtable+0xb4`)
    /// and the combat-owned active/cooldown slot. A rejected request leaves the
    /// existing slot unchanged and records an `AttackRejectedBusy` event.
    pub fn issue_attack_request(
        &mut self,
        world: &mut dyn CombatWorld,
        request: AttackRequest,
    ) -> Result<AttackIssueOutcome, CombatError> {
        if !request.timing.window_ms.is_finite()
            || request.timing.window_ms <= 0.0
            || !request.timing.cooldown_ms.is_finite()
            || request.timing.cooldown_ms < 0.0
        {
            return Err(CombatError::InvalidArgument {
                command: "attack".to_owned(),
                message:
                    "attack timing must be finite with a positive window and nonnegative cooldown"
                        .to_owned(),
            });
        }
        if !world.contains(request.actor) {
            return Err(CombatError::UnknownCombatant { id: request.actor });
        }

        let own_active = self.attacks.get(&request.actor).map(|slot| slot.command);
        let busy = world.ai_busy(request.actor) || own_active.is_some();
        if busy {
            let outcome = AttackIssueOutcome::RejectedBusy {
                actor: request.actor,
                command: request.command,
                active: own_active,
            };
            self.events.push(CombatEvent::AttackRejectedBusy {
                actor: request.actor,
                command: request.command,
                active: own_active,
            });
            return Ok(outcome);
        }

        world.clear_controller(request.actor);
        self.attacks.insert(
            request.actor,
            AttackSlot::new(request.command, request.timing),
        );
        self.events.push(CombatEvent::AttackStarted {
            actor: request.actor,
            command: request.command,
        });
        world.on_attack_started(request.actor, &request);
        Ok(AttackIssueOutcome::Started {
            actor: request.actor,
            command: request.command,
        })
    }

    /// Validate and install an action-driven attack controller request using
    /// the shared decoded action profile.
    ///
    /// The same busy guard, controller replacement order, event stream, and
    /// tick phases are used by player and AI attacks. Legacy wrapper requests
    /// ([`CombatState::issue_attack`]) remain supported and start directly in
    /// `Active` because they carry no decoded action profile.
    pub fn issue_action_attack_request(
        &mut self,
        world: &mut dyn CombatWorld,
        actor: CombatantId,
        command: AttackCommand,
        profile: &AttackActionProfile,
    ) -> Result<AttackIssueOutcome, CombatError> {
        if !world.contains(actor) {
            return Err(CombatError::UnknownCombatant { id: actor });
        }
        let slot = AttackSlot::new_action(command, profile)?;
        let own_active = self.attacks.get(&actor).map(|slot| slot.command);
        let busy = world.ai_busy(actor) || own_active.is_some();
        if busy {
            let outcome = AttackIssueOutcome::RejectedBusy {
                actor,
                command,
                active: own_active,
            };
            self.events.push(CombatEvent::AttackRejectedBusy {
                actor,
                command,
                active: own_active,
            });
            return Ok(outcome);
        }
        let request = AttackRequest {
            actor,
            command,
            timing: slot.timing,
        };
        world.clear_controller(actor);
        let phase = slot.phase;
        let animation = slot.action.as_ref().map(|action| action.animation.clone());
        let frame_index = profile.frame_index;
        self.attacks.insert(actor, slot);
        self.events
            .push(CombatEvent::AttackStarted { actor, command });
        if let Some(animation) = animation {
            self.events.push(CombatEvent::ActionAttackStarted {
                actor,
                action_id: profile.action_id,
                frame_index,
                animation,
            });
        }
        if phase == AttackPhase::Active {
            self.events.push(CombatEvent::ActionAttackActive {
                actor,
                action_id: profile.action_id,
                frame_index,
            });
        }
        world.on_attack_started(actor, &request);
        Ok(AttackIssueOutcome::Started { actor, command })
    }

    /// Advance every attack window and cooldown by `dt_ms` milliseconds.
    ///
    /// Processing is deterministic and ordered by `CombatantId`. Action slots
    /// advance `Windup -> Active -> Recovery -> Cooldown`; legacy slots with no
    /// decoded action profile start `Active` and advance `Active -> Cooldown`
    /// as before. The active window closes with `AttackWindowClosed`, then a
    /// cooldown of `2500 ms` default runs (`AttackCooldownFinished`). A slot is
    /// removed when its cooldown finishes, making the actor idle again.
    pub fn tick(&mut self, dt_ms: f64) -> Result<CombatTickReport, CombatError> {
        if !dt_ms.is_finite() || dt_ms < 0.0 {
            return Err(CombatError::InvalidTickDelta { delta: dt_ms });
        }
        let mut produced = Vec::new();
        if dt_ms > 0.0 {
            let actors: Vec<CombatantId> = self.attacks.keys().copied().collect();
            for actor in actors {
                let mut local_events = Vec::new();
                let mut finished = false;
                if let Some(slot) = self.attacks.get_mut(&actor) {
                    let mut remaining = dt_ms;
                    if slot.phase == AttackPhase::Windup && remaining > 0.0 {
                        if remaining >= slot.windup_remaining_ms {
                            let used = slot.windup_remaining_ms;
                            remaining -= used;
                            slot.elapsed_ms += used;
                            slot.windup_remaining_ms = 0.0;
                            slot.phase = AttackPhase::Active;
                            if let Some(action) = slot.action.as_ref() {
                                local_events.push(CombatEvent::ActionAttackActive {
                                    actor,
                                    action_id: action.action_id,
                                    frame_index: action.frame_index,
                                });
                            }
                        } else {
                            slot.elapsed_ms += remaining;
                            slot.windup_remaining_ms -= remaining;
                            remaining = 0.0;
                        }
                    }
                    if slot.phase == AttackPhase::Active && remaining > 0.0 {
                        if remaining >= slot.window_remaining_ms {
                            let used = slot.window_remaining_ms;
                            remaining -= used;
                            slot.elapsed_ms += used;
                            slot.window_remaining_ms = 0.0;
                            let recovery_ms = slot
                                .action
                                .as_ref()
                                .map(|action| action.recovery_ms)
                                .unwrap_or(0.0);
                            if recovery_ms > 0.0 {
                                slot.phase = AttackPhase::Recovery;
                                slot.recovery_remaining_ms = recovery_ms;
                            } else {
                                slot.phase = AttackPhase::Cooldown;
                                slot.cooldown_remaining_ms = slot.timing.cooldown_ms;
                            }
                            local_events.push(CombatEvent::AttackWindowClosed {
                                actor,
                                command: slot.command,
                            });
                            if slot.phase == AttackPhase::Cooldown && slot.timing.cooldown_ms <= 0.0
                            {
                                local_events.push(CombatEvent::AttackCooldownFinished {
                                    actor,
                                    command: slot.command,
                                });
                                finished = true;
                            }
                        } else {
                            slot.elapsed_ms += remaining;
                            slot.window_remaining_ms -= remaining;
                            remaining = 0.0;
                        }
                    }
                    if !finished && slot.phase == AttackPhase::Recovery && remaining > 0.0 {
                        if remaining >= slot.recovery_remaining_ms {
                            let used = slot.recovery_remaining_ms;
                            remaining -= used;
                            slot.elapsed_ms += used;
                            slot.recovery_remaining_ms = 0.0;
                            slot.phase = AttackPhase::Cooldown;
                            slot.cooldown_remaining_ms = slot.timing.cooldown_ms;
                            if slot.timing.cooldown_ms <= 0.0 {
                                local_events.push(CombatEvent::AttackCooldownFinished {
                                    actor,
                                    command: slot.command,
                                });
                                finished = true;
                            }
                        } else {
                            slot.elapsed_ms += remaining;
                            slot.recovery_remaining_ms -= remaining;
                            remaining = 0.0;
                        }
                    }
                    if !finished && slot.phase == AttackPhase::Cooldown && remaining > 0.0 {
                        if remaining >= slot.cooldown_remaining_ms {
                            slot.cooldown_remaining_ms = 0.0;
                            local_events.push(CombatEvent::AttackCooldownFinished {
                                actor,
                                command: slot.command,
                            });
                            finished = true;
                        } else {
                            slot.cooldown_remaining_ms -= remaining;
                        }
                    }
                }
                if finished {
                    self.attacks.remove(&actor);
                }
                self.events.extend(local_events.iter().cloned());
                produced.extend(local_events);
            }
        }
        Ok(CombatTickReport { events: produced })
    }

    fn skip_outcome(
        world: &dyn CombatWorld,
        target: CombatantId,
        reason: DamageSkipReason,
    ) -> DamageOutcome {
        let hp = world.hp(target);
        DamageOutcome {
            target,
            applied: false,
            skip_reason: Some(reason),
            delta: 0,
            hp_before: hp,
            hp_after: hp,
            died: false,
            respawned: false,
            death_code: None,
        }
    }

    fn require_combatant(world: &dyn CombatWorld, id: CombatantId) -> Result<(), CombatError> {
        if world.contains(id) {
            Ok(())
        } else {
            Err(CombatError::UnknownCombatant { id })
        }
    }

    /// Apply a signed HP delta using the shared `0x0045e1ac` rules.
    ///
    /// Order: player `+0xa8 & 2` guard, relation check (`3` suppresses; `-1`
    /// normalizes to `0`), already-dead check, set damaged bit 0, interrupt the
    /// active combat controller and call `notify_damaged` (AI `+0xa4`), clamp
    /// HP at zero, then death/player rules:
    /// - a player at zero HP with `player_respawn_on_zero` is restored to max
    ///   HP and emits `PlayerRespawned`;
    /// - otherwise a player at zero HP calls `on_player_died` and emits
    ///   `PlayerDied` unless `generic_death_on_player_zero` is enabled;
    /// - generic death selects an animation code `0..=7` (or none for relation
    ///   `3`/`5`) and calls `notify_death_animation` (AI `+0xa8`).
    pub fn subtract_hp(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
        delta: i32,
        source: Option<CombatantId>,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        Self::require_combatant(world, target)?;
        if let Some(source_id) = source {
            Self::require_combatant(world, source_id)?;
        }

        let hp_before = world.hp(target);
        if world.is_player(target) && (world.damage_flags(target) & 2) != 0 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::PlayerFlag2Guard,
            ));
        }

        let raw_relation = world.damage_relation(target);
        if raw_relation == 3 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::RelationBlocked,
            ));
        }
        let relation = if raw_relation == -1 { 0 } else { raw_relation };

        if hp_before == 0 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::AlreadyDead,
            ));
        }

        let sum = i64::from(hp_before) + i64::from(delta);
        if sum > i64::from(i16::MAX) {
            return Err(CombatError::DamageOverflow);
        }
        let new_hp = if sum < 0 { 0 } else { sum as i16 };

        world.set_damaged(target, true);
        if let Some(slot) = self.attacks.remove(&target) {
            self.events.push(CombatEvent::AttackControllerInterrupted {
                actor: target,
                command: slot.command,
            });
        }
        world.notify_damaged(target, delta);
        world.set_hp(target, new_hp);
        let death_emitted = new_hp == 0;
        self.events.push(CombatEvent::DamageApplied {
            target,
            delta,
            source,
            hp_before,
            hp_after: new_hp,
            died: death_emitted,
        });

        if !death_emitted {
            return Ok(DamageOutcome {
                target,
                applied: true,
                skip_reason: None,
                delta,
                hp_before,
                hp_after: new_hp,
                died: false,
                respawned: false,
                death_code: None,
            });
        }

        if world.is_player(target) {
            if world.player_respawn_on_zero() {
                let max_hp = world.max_hp(target);
                world.set_hp(target, max_hp);
                self.events
                    .push(CombatEvent::PlayerRespawned { target, hp: max_hp });
                return Ok(DamageOutcome {
                    target,
                    applied: true,
                    skip_reason: None,
                    delta,
                    hp_before,
                    hp_after: max_hp,
                    died: false,
                    respawned: true,
                    death_code: None,
                });
            }
            if !world.generic_death_on_player_zero() {
                world.on_player_died(target);
                // Notify the AI death hook in the player-death handler path too
                // so other actors clear targets that referenced the dead player.
                world.notify_death_animation(target, 0);
                self.events.push(CombatEvent::PlayerDied { target });
                return Ok(DamageOutcome {
                    target,
                    applied: true,
                    skip_reason: None,
                    delta,
                    hp_before,
                    hp_after: 0,
                    died: true,
                    respawned: false,
                    death_code: None,
                });
            }
        }

        let style = world.death_animation_style(target);
        let special = world.special_death_flag(target);
        let death_code = select_death_animation_code_with_flag(relation, style, special, rng)?;
        if let Some(code) = death_code {
            world.notify_death_animation(target, code);
            self.events
                .push(CombatEvent::DeathAnimation { target, code });
        }
        Ok(DamageOutcome {
            target,
            applied: true,
            skip_reason: None,
            delta,
            hp_before,
            hp_after: 0,
            died: true,
            respawned: false,
            death_code,
        })
    }

    /// Apply one armored hit using an explicit defense mode.
    ///
    /// Mirrors `0x0045ac40`: dead targets return before any RNG call; otherwise
    /// `0x0045ce20` computes the signed delta and `0x0045e1ac` applies it.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_armored_hit_mode(
        &mut self,
        world: &mut dyn CombatWorld,
        attacker: Option<CombatantId>,
        target: CombatantId,
        mode: DamageMode,
        base: i32,
        weights: DamageWeights,
        rng: &mut dyn CombatRng,
        na_bypass: bool,
    ) -> Result<DamageOutcome, CombatError> {
        Self::require_combatant(world, target)?;
        if let Some(source_id) = attacker {
            Self::require_combatant(world, source_id)?;
        }
        if world.hp(target) == 0 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::AlreadyDead,
            ));
        }
        // Relation 3 is total damage immunity (`0x0045e1ac` returns before HP
        // change). Check it before rolling damage so no RNG is consumed for a
        // blocked target; `-1` normalizes to `0` inside `subtract_hp`.
        if world.damage_relation(target) == 3 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::RelationBlocked,
            ));
        }
        let profile = world.defense_profile(target);
        let delta = armored_damage(&profile, mode, base, weights, rng, na_bypass)?;
        self.subtract_hp(world, target, delta, attacker, rng)
    }

    /// Apply one armored hit using mode 1 (`0x0045ac40` always passes mode 1).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_armored_hit(
        &mut self,
        world: &mut dyn CombatWorld,
        attacker: Option<CombatantId>,
        target: CombatantId,
        base: i32,
        weights: DamageWeights,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        self.apply_armored_hit_mode(
            world,
            attacker,
            target,
            DamageMode::Mode1,
            base,
            weights,
            rng,
            false,
        )
    }

    /// Callback `+0x198` (`0x005344b0`): base 30, weights `0.1/0.1/0.8`,
    /// attacker index `-1` (no attacker credit), mode 1.
    pub fn apply_hit_198(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        self.apply_hit_198_with_bonus(world, target, rng, 0)
    }

    /// Callback `+0x198` with an additive equipment damage bonus. With a zero
    /// bonus this is identical to [`CombatState::apply_hit_198`].
    pub fn apply_hit_198_with_bonus(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
        rng: &mut dyn CombatRng,
        damage_bonus: i32,
    ) -> Result<DamageOutcome, CombatError> {
        let base = CONTACT_198_BASE_DAMAGE.saturating_add(damage_bonus);
        self.apply_armored_hit_mode(
            world,
            None,
            target,
            DamageMode::Mode1,
            base,
            CONTACT_198_WEIGHTS,
            rng,
            false,
        )
    }

    /// Callback `+0xc8` (`0x00530dc0`): AI debug/edit overlay contact response
    /// only. If the source actor kind is `4`, apply base 50 with weights
    /// `0/1.0/0` and mode 1. Other actor kinds return a skipped outcome without
    /// consuming RNG. Normal combat must use [`CombatState::apply_hit_198`].
    pub fn apply_hit_c8(
        &mut self,
        world: &mut dyn CombatWorld,
        source: CombatantId,
        target: CombatantId,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        Self::require_combatant(world, source)?;
        Self::require_combatant(world, target)?;
        if world.actor_kind(source) != 4 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::ActorKindNotFour,
            ));
        }
        self.apply_armored_hit_mode(
            world,
            Some(source),
            target,
            DamageMode::Mode1,
            CONTACT_C8_BASE_DAMAGE,
            CONTACT_C8_WEIGHTS,
            rng,
            false,
        )
    }

    /// `NormalDamage` / `NormalDamageNA` (`0x00457ec8`/`0x00457c18` ->
    /// `0x0045b3f8`): flat damage with no resistance or defense calculation.
    /// The amount is negated before reaching `0x0045e1ac`.
    pub fn apply_normal_damage(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
        amount: i32,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        Self::require_combatant(world, target)?;
        if world.hp(target) == 0 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::AlreadyDead,
            ));
        }
        let delta = amount.checked_neg().ok_or(CombatError::DamageOverflow)?;
        self.subtract_hp(world, target, delta, None, rng)
    }

    /// `FireDamage`/`EarthDamage`/`WaterDamage`/`AirDamage`/`SpiritDamage` and
    /// their `NA` variants.
    ///
    /// The non-NA path calls `0x0045df48` with the target resistance float and
    /// consumes one RNG call. The `NA` path negates the amount directly and
    /// consumes no RNG. Both paths then call `0x0045e1ac`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_elemental_damage(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
        element: Element,
        amount: i32,
        na: bool,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        Self::require_combatant(world, target)?;
        if element == Element::Normal {
            return Err(CombatError::InvalidArgument {
                command: "elemental".to_owned(),
                message: "normal damage must use apply_normal_damage".to_owned(),
            });
        }
        if world.hp(target) == 0 {
            return Ok(Self::skip_outcome(
                world,
                target,
                DamageSkipReason::AlreadyDead,
            ));
        }
        let delta = if na {
            amount.checked_neg().ok_or(CombatError::DamageOverflow)?
        } else {
            let resistance = world.elemental_resistance(target, element);
            elemental_resistance_delta(resistance, amount, rng)?
        };
        self.subtract_hp(world, target, delta, None, rng)
    }

    /// `SubtractHP` (`0x00457f28` -> `0x0045e1ac`): pass the parsed amount
    /// directly as the signed HP delta. A negative script amount reduces HP; a
    /// positive amount adds HP.
    pub fn apply_subtract_hp(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
        amount: i32,
        rng: &mut dyn CombatRng,
    ) -> Result<DamageOutcome, CombatError> {
        Self::require_combatant(world, target)?;
        self.subtract_hp(world, target, amount, None, rng)
    }

    /// `ClearDamaged` (`0x00458b94`): clear damaged flag bit 0 when set.
    /// Returns true when the bit was previously set.
    pub fn clear_damaged(
        &mut self,
        world: &mut dyn CombatWorld,
        target: CombatantId,
    ) -> Result<bool, CombatError> {
        Self::require_combatant(world, target)?;
        let was_damaged = world.damage_flags(target) & 1 != 0;
        if was_damaged {
            world.set_damaged(target, false);
            world.on_damaged_cleared(target);
            self.events.push(CombatEvent::DamagedCleared { target });
        }
        Ok(was_damaged)
    }

    /// Handle one combat script command.
    ///
    /// Argument lists exclude the command token itself. Canonical names are
    /// case-insensitive. Unknown commands return [`CombatError::UnknownCommand`].
    pub fn handle_command(
        &mut self,
        command: &str,
        args: &[&str],
        world: &mut dyn CombatWorld,
        rng: &mut dyn CombatRng,
    ) -> Result<CombatCommandResult, CombatError> {
        let lower = command.to_ascii_lowercase();
        if let Some(attack) = AttackCommand::from_script_name(&lower) {
            let max_args = if attack.allows_extra_argument() { 2 } else { 1 };
            if args.is_empty() || args.len() > max_args {
                let message = if max_args == 2 {
                    "expected 1 or 2 arguments: <actor> [ignored]".to_owned()
                } else {
                    "expected 1 argument: <actor>".to_owned()
                };
                return Err(CombatError::InvalidArgument {
                    command: lower,
                    message,
                });
            }
            let actor_name = args[0];
            if actor_name.trim().is_empty() {
                return Err(CombatError::InvalidArgument {
                    command: lower,
                    message: "actor name must not be empty".to_owned(),
                });
            }
            let actor =
                world
                    .resolve_name(actor_name)
                    .ok_or_else(|| CombatError::UnknownCharacter {
                        name: actor_name.to_owned(),
                    })?;
            let outcome = self.issue_attack(world, actor, attack)?;
            return Ok(CombatCommandResult::Attack(outcome));
        }

        if let Some(kind) = parse_damage_command(&lower) {
            if args.len() != 2 {
                return Err(CombatError::InvalidArgument {
                    command: lower,
                    message: "expected 2 arguments: <character> <amount>".to_owned(),
                });
            }
            let target_name = args[0];
            if target_name.trim().is_empty() {
                return Err(CombatError::InvalidArgument {
                    command: lower,
                    message: "character name must not be empty".to_owned(),
                });
            }
            let amount = parse_amount(&lower, args[1])?;
            let target =
                world
                    .resolve_name(target_name)
                    .ok_or_else(|| CombatError::UnknownCharacter {
                        name: target_name.to_owned(),
                    })?;
            let outcome = match kind {
                ScriptDamageKind::Normal { .. } => {
                    self.apply_normal_damage(world, target, amount, rng)?
                }
                ScriptDamageKind::Elemental { element, na } => {
                    self.apply_elemental_damage(world, target, element, amount, na, rng)?
                }
                ScriptDamageKind::SubtractHp => {
                    self.apply_subtract_hp(world, target, amount, rng)?
                }
            };
            return Ok(CombatCommandResult::Damage(outcome));
        }

        match lower.as_str() {
            "cleardamaged" => {
                if args.len() != 1 {
                    return Err(CombatError::InvalidArgument {
                        command: lower,
                        message: "expected 1 argument: <character>".to_owned(),
                    });
                }
                if args[0].trim().is_empty() {
                    return Err(CombatError::InvalidArgument {
                        command: lower,
                        message: "character name must not be empty".to_owned(),
                    });
                }
                let target =
                    world
                        .resolve_name(args[0])
                        .ok_or_else(|| CombatError::UnknownCharacter {
                            name: args[0].to_owned(),
                        })?;
                let was_damaged = self.clear_damaged(world, target)?;
                Ok(CombatCommandResult::DamagedCleared {
                    target,
                    was_damaged,
                })
            }
            "awardep" => {
                if args.len() != 1 {
                    return Err(CombatError::InvalidArgument {
                        command: lower,
                        message: "expected 1 argument: <flag-key>".to_owned(),
                    });
                }
                if args[0].trim().is_empty() {
                    return Err(CombatError::InvalidArgument {
                        command: lower,
                        message: "flag key must not be empty".to_owned(),
                    });
                }
                let key = args[0].to_owned();
                let value = world.lookup_flag(&key);
                world.on_award_ep(&key);
                let hook = RewardHook::AwardEp { key, value };
                self.events.push(CombatEvent::Reward { hook: hook.clone() });
                Ok(CombatCommandResult::RewardRecorded { hook })
            }
            "changexp" => {
                if args.len() != 2 {
                    return Err(CombatError::InvalidArgument {
                        command: lower,
                        message: "expected 2 arguments: <target> <flag-key>".to_owned(),
                    });
                }
                if args[0].trim().is_empty() || args[1].trim().is_empty() {
                    return Err(CombatError::InvalidArgument {
                        command: lower,
                        message: "target and flag key must not be empty".to_owned(),
                    });
                }
                let target = args[0].to_owned();
                let key = args[1].to_owned();
                let value = world.lookup_flag(&key);
                world.on_change_xp(&target, &key);
                let hook = RewardHook::ChangeXp { target, key, value };
                self.events.push(CombatEvent::Reward { hook: hook.clone() });
                Ok(CombatCommandResult::RewardRecorded { hook })
            }
            _ => Err(CombatError::UnknownCommand {
                name: command.to_owned(),
            }),
        }
    }

    /// Evaluate one combat predicate atom.
    ///
    /// Handles `DAMAGED-<char>` (`char+0xa8 & 1`), `ISDEAD-<char>` (`hp < 1`,
    /// or true when the character is absent), and `INCOMBAT-<char>` (combat
    /// busy state or the host `in_combat` hook; false when absent).
    pub fn handle_predicate(
        &self,
        atom: &str,
        world: &dyn CombatWorld,
    ) -> Result<bool, CombatError> {
        if let Some(name) = strip_predicate_prefix(atom, "damaged-") {
            if name.is_empty() {
                return Err(empty_predicate_name("damaged-"));
            }
            return Ok(world
                .resolve_name(name)
                .map(|id| world.damage_flags(id) & 1 != 0)
                .unwrap_or(false));
        }
        if let Some(name) = strip_predicate_prefix(atom, "isdead-") {
            if name.is_empty() {
                return Err(empty_predicate_name("isdead-"));
            }
            return Ok(world
                .resolve_name(name)
                .map(|id| world.hp(id) < 1)
                .unwrap_or(true));
        }
        if let Some(name) = strip_predicate_prefix(atom, "incombat-") {
            if name.is_empty() {
                return Err(empty_predicate_name("incombat-"));
            }
            return Ok(world
                .resolve_name(name)
                .map(|id| self.is_busy(id) || world.in_combat(id))
                .unwrap_or(false));
        }
        Err(CombatError::UnknownPredicate {
            atom: atom.to_owned(),
        })
    }
}

fn empty_predicate_name(prefix: &str) -> CombatError {
    CombatError::InvalidArgument {
        command: "predicate".to_owned(),
        message: format!("missing character name after '{prefix}'"),
    }
}

fn strip_predicate_prefix<'a>(atom: &'a str, prefix: &str) -> Option<&'a str> {
    let head = atom.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        atom.get(prefix.len()..)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScriptDamageKind {
    Normal { na: bool },
    Elemental { element: Element, na: bool },
    SubtractHp,
}

fn parse_damage_command(name: &str) -> Option<ScriptDamageKind> {
    match name {
        "normaldamage" => Some(ScriptDamageKind::Normal { na: false }),
        "normaldamagena" => Some(ScriptDamageKind::Normal { na: true }),
        "firedamage" => Some(ScriptDamageKind::Elemental {
            element: Element::Fire,
            na: false,
        }),
        "firedamagena" => Some(ScriptDamageKind::Elemental {
            element: Element::Fire,
            na: true,
        }),
        "earthdamage" => Some(ScriptDamageKind::Elemental {
            element: Element::Earth,
            na: false,
        }),
        "earthdamagena" => Some(ScriptDamageKind::Elemental {
            element: Element::Earth,
            na: true,
        }),
        "waterdamage" => Some(ScriptDamageKind::Elemental {
            element: Element::Water,
            na: false,
        }),
        "waterdamagena" => Some(ScriptDamageKind::Elemental {
            element: Element::Water,
            na: true,
        }),
        "airdamage" => Some(ScriptDamageKind::Elemental {
            element: Element::Air,
            na: false,
        }),
        "airdamagena" => Some(ScriptDamageKind::Elemental {
            element: Element::Air,
            na: true,
        }),
        "spiritdamage" => Some(ScriptDamageKind::Elemental {
            element: Element::Spirit,
            na: false,
        }),
        "spiritdamagena" => Some(ScriptDamageKind::Elemental {
            element: Element::Spirit,
            na: true,
        }),
        "subtracthp" => Some(ScriptDamageKind::SubtractHp),
        _ => None,
    }
}

fn parse_amount(command: &str, value: &str) -> Result<i32, CombatError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(CombatError::InvalidArgument {
            command: command.to_owned(),
            message: "amount must be an integer".to_owned(),
        });
    }
    match trimmed.parse::<i32>() {
        Ok(amount) => Ok(amount),
        Err(error) => {
            if matches!(
                error.kind(),
                std::num::IntErrorKind::PosOverflow | std::num::IntErrorKind::NegOverflow
            ) {
                Err(CombatError::ArgumentOverflow {
                    command: command.to_owned(),
                    value: value.to_owned(),
                })
            } else {
                Err(CombatError::InvalidArgument {
                    command: command.to_owned(),
                    message: format!("amount '{value}' is not an integer"),
                })
            }
        }
    }
}

/// Select the death/hurt animation code including the cinfo `+0x34` special
/// death flag checked by `FUN_00689b20`.
///
/// When `special_death_flag` is true, `0x0045ff3c` returns code `4` without
/// calling `_rand()`; otherwise this delegates to
/// [`select_death_animation_code`].
pub fn select_death_animation_code_with_flag(
    relation: i32,
    style: i32,
    special_death_flag: bool,
    rng: &mut dyn CombatRng,
) -> Result<Option<u8>, CombatError> {
    if special_death_flag {
        return Ok(Some(4));
    }
    select_death_animation_code(relation, style, rng)
}

/// Issue an attack whose cooldown uses the verified wrapper random-jitter
/// formula with a caller-supplied deterministic roll in `[0, 1]`.
pub fn wrapper_attack_timing(roll: f64) -> AttackTiming {
    AttackTiming::wrapper().with_wrapper_cooldown_roll(roll)
}

/// Select the death/hurt animation code passed to AI `vtable+0xa8`, matching
/// the decompiled branches of `0x0045e1ac`.
///
/// `relation` is the normalized relation (`-1` is normalized to `0` before
/// this call; `3` is blocked earlier). `style` is the simplified
/// `FUN_0045fe8c` outcome. Only style paths that call `_rand()` consume it.
pub fn select_death_animation_code(
    relation: i32,
    style: i32,
    rng: &mut dyn CombatRng,
) -> Result<Option<u8>, CombatError> {
    fn next(rng: &mut dyn CombatRng) -> Result<i32, CombatError> {
        let value = rng.next_rand();
        if !(0..=32767).contains(&value) {
            return Err(CombatError::RngOutOfRange { value });
        }
        Ok(value)
    }

    match relation {
        0 => match style {
            0 => {
                let value = next(rng)?;
                let bucket = trunc_f64_to_i32((value as f64) * 2.0 * RAND_SCALE)?;
                Ok(Some(if bucket == 0 { 7 } else { 5 }))
            }
            -1 | 1 | 3 => {
                let value = next(rng)?;
                let bucket = trunc_f64_to_i32((value as f64) * 4.0 * RAND_SCALE)?;
                let code = match bucket {
                    0 => 0,
                    1 => 3,
                    2 => 4,
                    3 => 6,
                    _ => return Ok(None),
                };
                Ok(Some(code))
            }
            2 => {
                let value = next(rng)?;
                let bucket = trunc_f64_to_i32((value as f64) * 2.0 * RAND_SCALE)?;
                Ok(Some(if bucket == 0 { 3 } else { 2 }))
            }
            4 => {
                let value = next(rng)?;
                let bucket = trunc_f64_to_i32((value as f64) * 8.0 * RAND_SCALE)?;
                Ok(Some(bucket.clamp(0, 7) as u8))
            }
            _ => Ok(Some(0)),
        },
        1 | 2 | 4 => Ok(Some(0)),
        3 | 5 => Ok(None),
        _ => Ok(None),
    }
}
