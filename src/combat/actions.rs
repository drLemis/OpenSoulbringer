//! Decoded `actions.dat` / `cinfo.dat` attack action profiles.
//!
//! Evidence (`ghidra/notes/gameplay-gaps.md` section 2.1 and the decompiled
//! EXE registration/use paths):
//!
//! - `actions.dat` token 5 is the resource/power cost (`desc+0x0e`);
//! - token 15 is the action/animation frame index (`desc+0x04` for weapons,
//!   matched by `FUN_0045ca8c` and copied to the actor frame field);
//! - token 16 is the capture animation name (`desc+0x14`);
//! - token 17 is the capture resource ID (`desc+0x12`, constant per capture);
//! - token 18 is the execution/targeting mode (`desc+0x0c`, values `0..=9`);
//! - token 19 is the required skill value (`desc+0x0a`, `9999` disables);
//! - token 20 is the spell school/label.
//!
//! `cinfo.dat` ability nodes (`profile+0x9c`) encode, per slot:
//! `action_id`, type (`Offensive`/`Defensive`), `min_range`, `max_range`,
//! `cooldown_seconds`, trailing condition. `FUN_1002bfb0` filters by type,
//! accepts `min_range <= distance <= max_range`, and gates retriggering with
//! `cooldown_seconds`.
//!
//! ## Timing model
//!
//! `actions.dat` has no explicit windup/active/recovery duration columns.
//! The original weapon attack timeline is driven by model animation/capture
//! frames and the `0x20`-byte wrapper (`1200 ms` active/approach-exit field,
//! `2500 ms` cooldown base, `1100 ms` random jitter). The model action-set
//! keyframe table (`0x0218375c`) is not decoded yet. Until it is, this module
//! derives a deterministic per-action frame schedule from the verified
//! record fields:
//!
//! - animation frame duration `100 ms` (the existing animation runtime
//!   default frame duration);
//! - weapon actions: `windup = 1 + frame_index / 4` frames,
//!   `active = 1 + weapon_class` frames,
//!   `recovery = 1 + weapon_class + (frame_index % 3)` frames;
//! - ability/spell actions: frame counts from execution mode, capture
//!   resource ID, and frame index.
//!
//! This fallback is documented and isolated here. The verified wrapper
//! constants remain the cooldown fallback when no cinfo ability cooldown is
//! present. Missing action data returns [`AttackActionError`] instead of
//! synthesizing a profile.

use std::fmt;

use crate::inventory::{ActionKind, ActionRecord, ActionsFile, WeaponClass};

use super::spatial::{MELEE_ATTACK_HALF_ARC, MELEE_ATTACK_REACH};
use super::state::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, ATTACK_WRAPPER_COOLDOWN_JITTER_MS, ATTACK_WRAPPER_COOLDOWN_MS,
};

/// Animation frame duration used by the deterministic animation runtime and by
/// the interim action frame schedule.
pub const ACTION_ANIMATION_FRAME_MS: u32 = 100;
/// Action ID sentinel for the session-only unarmed fallback profile. It is not
/// a value from `actions.dat`; [`AttackActionProfile::resolve`] continues to
/// reject missing action IDs.
pub const UNARMED_ACTION_ID: i32 = -1;
/// Action clip name used by the unarmed fallback profile.
pub const UNARMED_ANIMATION_CLIP: &str = "unarmed_attack";
/// Documented fallback maximum range for ranged/spell actions when no cinfo
/// ability range is available. The verified wrapper field is `1200.0`
/// (`FUN_1002b550`), but it is an approach/exit threshold, not a projectile
/// range; this fallback is marked as unverified.
pub const ACTION_FALLBACK_RANGED_REACH: f32 = ATTACK_WRAPPER_ATTACK_DISTANCE;

/// Decoded ability timing values supplied from a cinfo profile ability slot.
#[derive(Debug, Clone, PartialEq)]
pub struct AbilityTimingData {
    pub action_id: i32,
    pub kind: String,
    pub min_range: f32,
    pub max_range: f32,
    pub cooldown_seconds: f32,
    pub trailing: Option<String>,
}

impl AbilityTimingData {
    pub fn is_offensive(&self) -> bool {
        self.kind.eq_ignore_ascii_case("offensive")
    }

    pub fn is_defensive(&self) -> bool {
        self.kind.eq_ignore_ascii_case("defensive")
    }
}

/// Decoded attack delivery family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AttackActionKind {
    WeaponMelee,
    WeaponRanged,
    Ability,
}

impl AttackActionKind {
    pub const fn is_ranged(self) -> bool {
        matches!(self, Self::WeaponRanged | Self::Ability)
    }
}

/// Shareable hit shape for spatial validation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AttackHitShape {
    /// Reach plus facing cone (shared melee geometry).
    MeleeArc { reach: f32, half_arc: f32 },
    /// Range plus line-of-sight; no facing cone restriction (ranged/projectile).
    RangedLine { range: f32 },
}

impl AttackHitShape {
    pub const fn max_range(self) -> f32 {
        match self {
            Self::MeleeArc { reach, .. } => reach,
            Self::RangedLine { range } => range,
        }
    }

    pub const fn half_arc(self) -> Option<f32> {
        match self {
            Self::MeleeArc { half_arc, .. } => Some(half_arc),
            Self::RangedLine { .. } => None,
        }
    }
}

/// Selected animation/capture frames for one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionAnimationSelection {
    /// Clip name. Weapon actions without a capture use `weapon_action_<N>`;
    /// captured ability/item actions use the capture string verbatim.
    pub clip: String,
    /// Optional capture pose string (`token 16`) for the animation runtime.
    pub capture_pose: Option<String>,
    /// Decoded action/frame index (`token 15`).
    pub frame_index: u16,
    /// Capture resource ID (`token 17`).
    pub capture_resource_id: u16,
    /// Milliseconds per animation frame.
    pub frame_duration_ms: u32,
    pub windup_frames: u32,
    pub active_frames: u32,
    pub recovery_frames: u32,
    pub total_frames: u32,
    /// First active frame index (inclusive).
    pub active_start_frame: u32,
    /// End active frame index (exclusive).
    pub active_end_frame: u32,
}

impl ActionAnimationSelection {
    /// Frame index for the given elapsed time within the action timeline.
    pub fn frame_at(&self, elapsed_ms: f64) -> u32 {
        if !elapsed_ms.is_finite() || elapsed_ms <= 0.0 {
            return 0;
        }
        let frame = (elapsed_ms / f64::from(self.frame_duration_ms.max(1))).floor() as u32;
        frame.min(self.total_frames.saturating_sub(1))
    }

    /// True when the frame is inside the active window.
    pub fn is_active_frame(&self, frame: u32) -> bool {
        frame >= self.active_start_frame && frame < self.active_end_frame
    }
}

/// Complete per-action attack profile shared by player and AI attacks.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackActionProfile {
    pub action_id: i32,
    pub label: String,
    pub object_id: Option<String>,
    pub kind: AttackActionKind,
    pub weapon_class: WeaponClass,
    pub frame_index: u16,
    pub capture: Option<String>,
    pub capture_resource_id: u16,
    pub execution_mode: u8,
    pub skill_requirement: Option<u16>,
    pub resource_cost: u16,
    pub animation: ActionAnimationSelection,
    pub windup_ms: f64,
    pub active_ms: f64,
    pub recovery_ms: f64,
    pub cooldown_ms: f64,
    pub cooldown_base_ms: f64,
    pub cooldown_jitter_ms: f64,
    pub min_range: f32,
    pub max_range: f32,
    pub hit_shape: AttackHitShape,
    pub ability: Option<AbilityTimingData>,
}

impl AttackActionProfile {
    /// Total action timeline excluding the post-attack cooldown.
    pub fn total_action_ms(&self) -> f64 {
        self.windup_ms + self.active_ms + self.recovery_ms
    }

    /// Build a profile from one parsed `actions.dat` record.
    ///
    /// `ability` supplies decoded cinfo ability timing (range/cooldown) when
    /// the action is an ability or has a matching cinfo ability entry.
    /// `cooldown_roll` is a deterministic roll in `[0, 1]` applied to the
    /// wrapper cooldown jitter only when the verified wrapper fallback is used.
    pub fn from_record(
        record: &ActionRecord,
        ability: Option<AbilityTimingData>,
        cooldown_roll: f64,
    ) -> Result<Self, AttackActionError> {
        let (kind, hit_shape, min_range, max_range) = match record.kind() {
            ActionKind::Weapon => match record.weapon_class_enum() {
                WeaponClass::OneHand | WeaponClass::TwoHand => (
                    AttackActionKind::WeaponMelee,
                    AttackHitShape::MeleeArc {
                        reach: MELEE_ATTACK_REACH,
                        half_arc: MELEE_ATTACK_HALF_ARC,
                    },
                    0.0,
                    MELEE_ATTACK_REACH,
                ),
                WeaponClass::Missile => {
                    let range = ability
                        .as_ref()
                        .map(|ability| ability.max_range.max(0.0))
                        .filter(|range| range.is_finite() && *range > 0.0)
                        .unwrap_or(ACTION_FALLBACK_RANGED_REACH);
                    (
                        AttackActionKind::WeaponRanged,
                        AttackHitShape::RangedLine { range },
                        0.0,
                        range,
                    )
                }
                WeaponClass::None => {
                    return Err(AttackActionError::InvalidActionData {
                        action_id: record.id,
                        message: "weapon action has no weapon class".to_owned(),
                    });
                }
            },
            ActionKind::AbilitySpell | ActionKind::Utility => {
                let (min_range, max_range) = match ability.as_ref() {
                    Some(ability) => (
                        ability.min_range.max(0.0),
                        ability.max_range.max(ability.min_range.max(0.0)),
                    ),
                    None => (0.0, ACTION_FALLBACK_RANGED_REACH),
                };
                (
                    AttackActionKind::Ability,
                    AttackHitShape::RangedLine { range: max_range },
                    min_range,
                    max_range,
                )
            }
            ActionKind::ItemUse => {
                return Err(AttackActionError::NotAttackAction {
                    action_id: record.id,
                    kind: "item_use",
                });
            }
        };

        let (windup_frames, active_frames, recovery_frames) = match kind {
            AttackActionKind::WeaponMelee | AttackActionKind::WeaponRanged => {
                let class = record.weapon_class.min(3) as u32;
                let frame = u32::from(record.frame_index());
                (1 + (frame / 4).min(7), 1 + class, 1 + class + (frame % 3))
            }
            AttackActionKind::Ability => {
                let mode = u32::from(record.execution_mode());
                let resource = u32::from(record.capture_resource_id());
                let frame = u32::from(record.frame_index());
                (1 + (mode % 3), 1 + (resource / 256).min(3), 1 + (frame % 3))
            }
        };
        let active_start_frame = windup_frames;
        let active_end_frame = active_start_frame + active_frames;
        let total_frames = windup_frames + active_frames + recovery_frames;
        let clip = match record.capture.clone() {
            Some(capture) => capture,
            None => format!("weapon_action_{}", record.frame_index()),
        };
        let animation = ActionAnimationSelection {
            clip,
            capture_pose: record.capture.clone(),
            frame_index: record.frame_index(),
            capture_resource_id: record.capture_resource_id(),
            frame_duration_ms: ACTION_ANIMATION_FRAME_MS,
            windup_frames,
            active_frames,
            recovery_frames,
            total_frames,
            active_start_frame,
            active_end_frame,
        };

        let windup_ms = f64::from(windup_frames) * f64::from(ACTION_ANIMATION_FRAME_MS);
        let active_ms = f64::from(active_frames) * f64::from(ACTION_ANIMATION_FRAME_MS);
        let recovery_ms = f64::from(recovery_frames) * f64::from(ACTION_ANIMATION_FRAME_MS);

        let (cooldown_base_ms, cooldown_jitter_ms) = match ability.as_ref() {
            Some(ability) if ability.cooldown_seconds.is_finite() => {
                (f64::from(ability.cooldown_seconds.max(0.0)) * 1000.0, 0.0)
            }
            _ => (
                ATTACK_WRAPPER_COOLDOWN_MS,
                ATTACK_WRAPPER_COOLDOWN_JITTER_MS,
            ),
        };
        let roll = if cooldown_roll.is_finite() {
            cooldown_roll.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cooldown_ms = cooldown_base_ms + roll * cooldown_jitter_ms;

        Ok(Self {
            action_id: record.id,
            label: record.label.clone(),
            object_id: record.object_id.clone(),
            kind,
            weapon_class: record.weapon_class_enum(),
            frame_index: record.frame_index(),
            capture: record.capture.clone(),
            capture_resource_id: record.capture_resource_id(),
            execution_mode: record.execution_mode(),
            skill_requirement: record.skill_requirement(),
            resource_cost: record.resource_cost(),
            animation,
            windup_ms,
            active_ms,
            recovery_ms,
            cooldown_ms,
            cooldown_base_ms,
            cooldown_jitter_ms,
            min_range,
            max_range,
            hit_shape,
            ability,
        })
    }

    /// Resolve a profile by action ID, returning a clear error when the action
    /// record is missing.
    pub fn resolve(
        actions: &ActionsFile,
        action_id: i32,
        ability: Option<AbilityTimingData>,
        cooldown_roll: f64,
    ) -> Result<Self, AttackActionError> {
        let record = actions
            .get(action_id)
            .ok_or(AttackActionError::MissingActionData { action_id })?;
        Self::from_record(record, ability, cooldown_roll)
    }

    /// Deterministic unarmed melee profile used by the session only when an
    /// `actions.dat` table exists but the character has neither a decoded
    /// offensive cinfo ability nor an equipped weapon action (for example the
    /// unarmed player at the Eriv start). Low-level [`Self::resolve`] calls
    /// still return [`AttackActionError`] for missing action data.
    ///
    /// The schedule is the documented interim fallback (`100 ms` frames):
    /// two windup frames, one active frame, and one recovery frame. It uses
    /// the shared `70`-unit melee `hit_shape` and the verified wrapper
    /// cooldown (`2500 ms`, no jitter).
    pub fn unarmed_fallback() -> Self {
        let windup_frames = 2;
        let active_frames = 1;
        let recovery_frames = 1;
        let total_frames = windup_frames + active_frames + recovery_frames;
        let animation = ActionAnimationSelection {
            clip: UNARMED_ANIMATION_CLIP.to_owned(),
            capture_pose: None,
            frame_index: 0,
            capture_resource_id: 0,
            frame_duration_ms: ACTION_ANIMATION_FRAME_MS,
            windup_frames,
            active_frames,
            recovery_frames,
            total_frames,
            active_start_frame: windup_frames,
            active_end_frame: windup_frames + active_frames,
        };
        Self {
            action_id: UNARMED_ACTION_ID,
            label: "unarmed".to_owned(),
            object_id: None,
            kind: AttackActionKind::WeaponMelee,
            weapon_class: WeaponClass::OneHand,
            frame_index: 0,
            capture: None,
            capture_resource_id: 0,
            execution_mode: 0,
            skill_requirement: None,
            resource_cost: 0,
            animation,
            windup_ms: f64::from(windup_frames) * f64::from(ACTION_ANIMATION_FRAME_MS),
            active_ms: f64::from(active_frames) * f64::from(ACTION_ANIMATION_FRAME_MS),
            recovery_ms: f64::from(recovery_frames) * f64::from(ACTION_ANIMATION_FRAME_MS),
            cooldown_ms: ATTACK_WRAPPER_COOLDOWN_MS,
            cooldown_base_ms: ATTACK_WRAPPER_COOLDOWN_MS,
            cooldown_jitter_ms: 0.0,
            min_range: 0.0,
            max_range: MELEE_ATTACK_REACH,
            hit_shape: AttackHitShape::MeleeArc {
                reach: MELEE_ATTACK_REACH,
                half_arc: MELEE_ATTACK_HALF_ARC,
            },
            ability: None,
        }
    }

    /// Resolve the first weapon action for an object definition ID (for
    /// example an equipped knife/sword/bow), preferring the requested frame
    /// index when given.
    pub fn resolve_weapon_object(
        actions: &ActionsFile,
        object_id: &str,
        frame_index: Option<u16>,
        ability: Option<AbilityTimingData>,
        cooldown_roll: f64,
    ) -> Result<Self, AttackActionError> {
        let actions_for_object = actions.weapon_actions_for_object(object_id);
        let record = match frame_index {
            Some(frame) => actions_for_object
                .iter()
                .copied()
                .find(|record| {
                    record.frame_index() == frame && record.skill_requirement().is_some()
                })
                .or_else(|| {
                    actions_for_object
                        .iter()
                        .copied()
                        .find(|record| record.frame_index() == frame)
                }),
            None => actions_for_object
                .iter()
                .copied()
                .find(|record| record.skill_requirement().is_some())
                .or_else(|| actions_for_object.first().copied()),
        };
        let record = record.ok_or_else(|| AttackActionError::MissingWeaponAction {
            object_id: object_id.to_owned(),
            frame_index,
        })?;
        Self::from_record(record, ability, cooldown_roll)
    }
}

/// Error resolving decoded action data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttackActionError {
    MissingActionData {
        action_id: i32,
    },
    MissingWeaponAction {
        object_id: String,
        frame_index: Option<u16>,
    },
    NotAttackAction {
        action_id: i32,
        kind: &'static str,
    },
    InvalidActionData {
        action_id: i32,
        message: String,
    },
}

impl fmt::Display for AttackActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingActionData { action_id } => {
                write!(f, "missing actions.dat record for action {action_id}")
            }
            Self::MissingWeaponAction {
                object_id,
                frame_index,
            } => match frame_index {
                Some(frame) => write!(
                    f,
                    "missing weapon action record for object '{object_id}' frame {frame}"
                ),
                None => write!(f, "missing weapon action record for object '{object_id}'"),
            },
            Self::NotAttackAction { action_id, kind } => {
                write!(f, "action {action_id} is not an attack action ({kind})")
            }
            Self::InvalidActionData { action_id, message } => {
                write!(f, "invalid attack action {action_id}: {message}")
            }
        }
    }
}

impl std::error::Error for AttackActionError {}
