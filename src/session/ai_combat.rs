//! AI and combat wiring for [`GameSession`].
//!
//! The session owns one [`AiEngine`] and one [`CombatState`] plus a
//! deterministic [`MsVcRand`] combat stream. This module implements the world
//! map adapter, entity/actor bridge, script routing helpers, combat world
//! adapter, tick phases, and event/hook fan-out described in
//! `docs/notes/session-ai-combat.md`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ai::{
    ActorId, ActorKind, ActorSpawn, AiConfig, AiEngine, AiError, AiMapSource, AiSurface,
    AttackRequest as AiAttackRequest, AttackStyle, CharacterRef, CollisionProxy, CommandOutcome,
    Controller, ControllerKind, ControllerLabel, ScriptWorld, WalkMode as AiWalkMode, WorldPoint,
    angle_to, normalize_angle,
};
use crate::animation::ActionAttackAnimation;
use crate::combat::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, AbilityTimingData, ActionAnimationSelection, AttackActionError,
    AttackActionKind, AttackActionProfile, AttackCommand, AttackGeometryMiss, AttackHitShape,
    AttackIssueOutcome, AttackPhase, AttackRequest as CombatAttackRequest, AttackTiming,
    CART_COLLISION_RADIUS, CHARACTER_COLLISION_RADIUS, CombatEvent, CombatState, CombatWorld,
    DOOR_COLLISION_RADIUS, DamageSkipReason, DefenseGroup, DefenseProfile, Element,
    MELEE_ATTACK_HALF_ARC, MsVcRand, OBJECT_COLLISION_RADIUS, UNARMED_ACTION_ID,
    check_attack_range_and_arc, line_of_sight_clear, melee_contact_reach,
};
use crate::dialogue::{Profile, ProfileAbility, ProfileRegistry};
use crate::entity::{
    Character, CharacterId, EP_LEVEL_UP_POINTS, WalkMode as EntityWalkMode, WorldPosition,
};
use crate::inventory::{
    ActionsFile, AfflictionKind, BombKind, DEFAULT_TIMED_DURATION_SECONDS, EquipmentCombatStats,
    ItemEffectEvent, ItemEffectRuntime, ItemEffectTickAction,
};
use crate::world::WorldMap;

use super::events::{SessionEvent, TimerAtoms};
use super::host::world_named_position;
use super::magic::{status_attack_bonus_for_statuses, status_defense_bonus_for_statuses};
use super::{GameSession, SessionError};

const MAX_AI_ATTACK_LOG: usize = 64;
const MAX_COMBAT_EVENT_LOG: usize = 128;

/// Pending action-driven hit resolved when the shared combat state enters the
/// `Active` window.
#[derive(Debug, Clone)]
pub(crate) struct PendingActionHit {
    pub action_id: i32,
    pub frame_index: u16,
    pub profile: AttackActionProfile,
    pub target: Option<CharacterId>,
    pub damage_bonus: i32,
    pub applied: bool,
}

/// Maximum world-unit distance for the windowed player attack action.
///
/// This is the unified melee reach shared with the AI attack bridge. The
/// wrapper's `1200.0` field is an approach/cooldown exit distance, not melee
/// hit reach (see `combat::spatial`).
pub const PLAYER_ATTACK_RANGE: f32 = crate::combat::MELEE_ATTACK_REACH;
/// Maximum world-unit distance for the windowed player talk/interact action.
///
/// Interaction remains a separate conversation-range rule and still uses the
/// verified wrapper distance (`1200.0` world units).
pub const PLAYER_INTERACT_RANGE: f32 = ATTACK_WRAPPER_ATTACK_DISTANCE;
/// Attack command used by the deterministic player attack action.
pub const PLAYER_ATTACK_COMMAND: AttackCommand = AttackCommand::MeleeAttack;

/// Shared action command tag selected for a decoded attack profile. Weapon
/// melee uses `MeleeAttack`; ranged/ability actions use the stationary attack
/// tag while the snapshot's `action_id` and profile carry the authoritative
/// decoded identity.
pub(crate) fn attack_command_for_profile(profile: &AttackActionProfile) -> AttackCommand {
    match profile.kind {
        AttackActionKind::WeaponMelee => AttackCommand::MeleeAttack,
        AttackActionKind::WeaponRanged | AttackActionKind::Ability => AttackCommand::StaticAttack,
    }
}

pub(crate) fn action_attack_animation(
    animation: &ActionAnimationSelection,
) -> ActionAttackAnimation {
    ActionAttackAnimation {
        clip_name: animation.clip.clone(),
        capture_pose: animation.capture_pose.clone(),
        frame_count: animation.total_frames,
        frame_duration_ms: animation.frame_duration_ms,
        windup_frames: animation.windup_frames,
        active_frames: animation.active_frames,
        recovery_frames: animation.recovery_frames,
        active_start_frame: animation.active_start_frame,
        active_end_frame: animation.active_end_frame,
        selection_frame: animation.frame_index,
    }
}

fn ability_timing_data(ability: &ProfileAbility) -> AbilityTimingData {
    AbilityTimingData {
        action_id: ability.action_id,
        kind: ability.kind.clone(),
        min_range: ability.min_range,
        max_range: ability.max_range,
        cooldown_seconds: ability.cooldown_seconds,
        trailing: ability.trailing.clone(),
    }
}

/// Result of a combat target selection command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSelectionOutcome {
    /// The named or cycled target is now selected.
    Selected {
        target: CharacterId,
        target_name: String,
    },
    /// The current target was cleared (or was already clear).
    Cleared,
    /// No living non-player character is available to target.
    NoTargetAvailable,
    /// An explicit target name did not resolve to a character, or named `P`.
    UnknownTarget { name: String },
    /// An explicit target exists but is dead.
    TargetNotAlive {
        target: CharacterId,
        target_name: String,
    },
}

/// Read-only details for the selected combat target.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatTargetInfo {
    pub id: CharacterId,
    pub name: String,
    pub hp: i16,
    pub max_hp: i16,
    pub position: WorldPosition,
    pub distance: f32,
    pub in_range: bool,
    pub line_of_sight: bool,
    pub in_arc: bool,
}

/// Session-owned combat target selection state.
///
/// The state stores the selected character id only. Dead or missing targets
/// are pruned on tick and before selection commands. The app mirrors this
/// state in its status line and target indicator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CombatTargetState {
    selected: Option<CharacterId>,
}

impl CombatTargetState {
    /// Currently selected character id, if any.
    pub fn selected(&self) -> Option<CharacterId> {
        self.selected
    }

    /// Set or clear the selected character id.
    pub fn set(&mut self, target: Option<CharacterId>) {
        self.selected = target;
    }

    /// Clear the current target.
    pub fn clear(&mut self) {
        self.selected = None;
    }
}

/// Result of [`GameSession::player_attack_nearest`] /
/// [`GameSession::player_attack`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerAttackOutcome {
    /// Attack started and damage was applied to the target (legacy
    /// windup-zero wrapper path).
    Hit {
        target: CharacterId,
        target_name: String,
        /// Positive damage applied (HP before minus HP after).
        damage: i32,
        hp_before: i16,
        hp_after: i16,
        died: bool,
        cooldown_ms: f64,
    },
    /// Decoded action attack started in windup/recovery phases. Damage is
    /// applied when the active window opens on a later tick.
    Started {
        target: CharacterId,
        target_name: String,
        action_id: i32,
        frame_index: u16,
        windup_ms: f64,
        active_ms: f64,
        recovery_ms: f64,
        cooldown_ms: f64,
    },
    /// Attack started but the hit callback skipped damage (for example a
    /// relation-blocked target).
    Skipped {
        target: CharacterId,
        target_name: String,
        reason: Option<DamageSkipReason>,
        hp_before: i16,
        hp_after: i16,
        cooldown_ms: f64,
    },
    /// No living non-player character is within range.
    NoTargetInRange { range: f32 },
    /// Explicit target name was not found (or names the player).
    UnknownTarget { name: String },
    /// Explicit target exists but is dead.
    TargetDead {
        target: CharacterId,
        target_name: String,
    },
    /// Explicit target exists and is alive but outside attack range.
    TargetOutOfRange {
        target: CharacterId,
        target_name: String,
        range: f32,
    },
    /// Target is within reach but a blocker breaks line of sight.
    TargetOutOfLineOfSight {
        target: CharacterId,
        target_name: String,
    },
    /// Target is within reach but outside the attacker's swing arc.
    TargetOutOfArc {
        target: CharacterId,
        target_name: String,
    },
    /// Player already has an active attack or cooldown, or the AI busy guard
    /// blocks a new request.
    Busy {
        phase: AttackPhase,
        cooldown_remaining_ms: f64,
        cooldown_ms: f64,
    },
    /// No player character `P` exists.
    NoPlayer,
    /// Player character `P` is dead.
    PlayerDead,
    /// The combat subsystem returned an error.
    Failed { message: String },
}

/// Result of [`GameSession::interact_nearest`] / [`GameSession::interact_with`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerInteractOutcome {
    /// Posted the interaction topic `i<CHARACTER_ID>` to the dialogue queue.
    Interacted {
        target: CharacterId,
        target_name: String,
        topic: String,
    },
    /// No living non-player character is within interaction range.
    NoTargetInRange { range: f32 },
    /// Explicit target name was not found (or names the player).
    UnknownTarget { name: String },
    /// Explicit target exists but is dead.
    TargetDead {
        target: CharacterId,
        target_name: String,
    },
    /// Explicit target exists and is alive but outside interaction range.
    TargetOutOfRange {
        target: CharacterId,
        target_name: String,
        range: f32,
    },
    /// No player character `P` exists.
    NoPlayer,
    /// Player character `P` is dead.
    PlayerDead,
    /// Posting the dialogue message failed.
    Failed { message: String },
}

fn world_position_distance_sq(a: WorldPosition, b: WorldPosition) -> f64 {
    let dx = f64::from(i32::from(a.x) - i32::from(b.x));
    let dy = f64::from(i32::from(a.y) - i32::from(b.y));
    dx * dx + dy * dy
}

/// `WorldMap` implements the AI module's map source boundary.
///
/// Surface categories and parameters come from [`WorldMap::surface_at`], which
/// already folds `invis.dat`, `hcoll.dat`, and `.spt` plane data. Passability
/// uses [`WorldMap::walkable_for_actor`], which keeps hard-collision cells
/// blocked while allowing shape-9 `.spt` floor/pier cells (`eriv` pier ramp).
impl AiMapSource for WorldMap {
    fn width(&self) -> u32 {
        WorldMap::width(self)
    }

    fn height(&self) -> u32 {
        WorldMap::height(self)
    }

    fn surface_at(&self, x: u32, y: u32) -> Option<AiSurface> {
        WorldMap::surface_at(self, x, y)
            .map(|info| AiSurface::new(info.category, info.param_a, info.param_b))
    }

    fn passable_at(&self, x: u32, y: u32) -> bool {
        WorldMap::walkable_for_actor(self, x, y)
    }

    fn height_at(&self, x: u32, y: u32) -> Option<i32> {
        WorldMap::cell_surface_height(self, x, y)
    }
}

/// Named-position resolver for AI script commands (`MoveC`, `MoveCDir`,
/// `EngagePoint`, ...).
struct SessionAiScriptWorld<'a> {
    world: Option<&'a WorldMap>,
}

impl ScriptWorld for SessionAiScriptWorld<'_> {
    fn resolve_position(&self, name: &str) -> Option<WorldPoint> {
        let world = self.world?;
        let position = world_named_position(world, name)?;
        let (x, y) = position.center();
        Some(WorldPoint::new(f32::from(x), f32::from(y)))
    }

    fn resolve_angle(&self, name: &str) -> Option<f32> {
        let world = self.world?;
        let position = world_named_position(world, name)?;
        position.angle.is_finite().then_some(position.angle)
    }
}

/// Combat world adapter over the entity store and AI engine.
///
/// Mapping notes:
/// - `CombatantId` is `CharacterId::0`.
/// - `hp`/`max_hp`/`set_hp` use the character fields (`+0x2c`/`+0x2e`).
/// - `damage_flags`/`set_damaged` use `Character::unknown_a8` (`+0xa8`) bit 0
///   and preserve all other bits.
/// - `defense_profile` maps level `+0x24` to `stats[6]`, mode 0 stat `+0x3c`
///   to `unknown_3c`, and modes 1..3 packed `i16` stats at `+0x4e`/`+0x5e`/
///   `+0x6e` to the high half of `profile_floats[3]`/`[7]`/`[11]`; factors are
///   `profile_floats[0..3]`, `[4..7]`, `[8..11]`, and `[12..15]`.
/// - `elemental_resistance` maps fire/spirit/air/earth/water at `+0x90..+0xa0`
///   to `profile_floats[20..25]`.
/// - `damage_relation` maps the character's matched cinfo profile `+0x20`
///   token 8; a missing profile returns `-1` (normalized to `0`).
/// - `on_award_ep` applies `AwardEP` to player `char+0x34` / level byte
///   `+0x38` with the `0x6b8410` threshold table and credits
///   `EP_LEVEL_UP_POINTS` per level to the session `skill_points` counter.
/// - `on_change_xp` writes the flag value to the matched cinfo profile `+0x4c`.
/// - `actor_kind`, `ai_busy`, `clear_controller`, and AI notifications bridge
///   to the linked AI actor through `ai_actor_for_character`.
pub(crate) struct SessionCombatWorld<'a> {
    pub entities: &'a mut crate::entity::EntityStore,
    pub ai: &'a mut AiEngine,
    pub actor_map: &'a BTreeMap<CharacterId, ActorId>,
    pub variables: &'a HashMap<String, i64>,
    pub profiles: &'a mut ProfileRegistry,
    pub skill_points: &'a mut u32,
    pub equipment: &'a BTreeMap<CharacterId, EquipmentCombatStats>,
    pub player_respawn_on_zero: bool,
    pub generic_death_on_player_zero: bool,
    pub item_effects: &'a ItemEffectRuntime,
}

impl SessionCombatWorld<'_> {
    fn actor_id(&self, id: u32) -> Option<ActorId> {
        self.actor_map.get(&CharacterId(id)).copied()
    }

    fn profile_for_character(&self, character: &Character) -> Option<&Profile> {
        let profiles = &*self.profiles;
        profiles
            .profile_for_character(&character.script_id)
            .or_else(|| profiles.profile_for_character(&character.profile))
            .or_else(|| profiles.profile(&character.profile))
    }
}

fn packed_stat_from_float(value: f32) -> i16 {
    // Defense group stats for modes 1..3 sit at +0x4e/+0x5e/+0x6e, i.e. the
    // upper 16 bits of the float words at +0x4c/+0x5c/+0x6c.
    ((value.to_bits() >> 16) as u16) as i16
}

impl CombatWorld for SessionCombatWorld<'_> {
    fn resolve_name(&self, name: &str) -> Option<u32> {
        self.entities
            .find_character_by_name(name)
            .map(|character| character.id.0)
    }

    fn contains(&self, id: u32) -> bool {
        self.entities.find_character(CharacterId(id)).is_some()
    }

    fn defense_profile(&self, id: u32) -> DefenseProfile {
        let Some(character) = self.entities.find_character(CharacterId(id)) else {
            return DefenseProfile::default();
        };
        let floats = &character.profile_floats;
        let stat = |index: usize| packed_stat_from_float(floats[index]);
        let mut groups = [
            DefenseGroup::new(character.unknown_3c as i16, floats[0], floats[1], floats[2]),
            DefenseGroup::new(stat(3), floats[4], floats[5], floats[6]),
            DefenseGroup::new(stat(7), floats[8], floats[9], floats[10]),
            DefenseGroup::new(stat(11), floats[12], floats[13], floats[14]),
        ];
        if let Some(equipment) = self.equipment.get(&CharacterId(id)) {
            if equipment.armor_pieces > 0
                || equipment.defense != 0
                || equipment.coefficients.iter().any(|value| *value != 0.0)
            {
                let defense = equipment
                    .defense
                    .clamp(i32::from(i16::MIN), i32::from(i16::MAX))
                    as i16;
                for group in &mut groups {
                    group.stat = group.stat.saturating_add(defense);
                    group.f0 += equipment.coefficients[0];
                    group.f1 += equipment.coefficients[1];
                    group.f2 += equipment.coefficients[2];
                }
            }
        }
        let status_defense =
            status_defense_bonus_for_statuses(self.item_effects.statuses(), &character.script_id);
        if status_defense != 0 {
            let defense = status_defense.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            for group in &mut groups {
                group.stat = group.stat.saturating_add(defense);
            }
        }
        DefenseProfile {
            level: character.stats[6] as i16,
            groups,
        }
    }

    fn elemental_resistance(&self, id: u32, element: Element) -> f32 {
        let Some(character) = self.entities.find_character(CharacterId(id)) else {
            return 0.0;
        };
        let index = match element {
            Element::Normal => return 0.0,
            Element::Fire => 20,
            Element::Spirit => 21,
            Element::Air => 22,
            Element::Earth => 23,
            Element::Water => 24,
        };
        character.profile_floats.get(index).copied().unwrap_or(0.0)
    }

    fn hp(&self, id: u32) -> i16 {
        self.entities
            .find_character(CharacterId(id))
            .map(|character| character.hp)
            .unwrap_or(0)
    }

    fn max_hp(&self, id: u32) -> i16 {
        self.entities
            .find_character(CharacterId(id))
            .map(|character| character.max_hp)
            .unwrap_or(0)
    }

    fn set_hp(&mut self, id: u32, hp: i16) {
        if let Ok(character) = self.entities.character_mut(CharacterId(id)) {
            character.set_hp(hp);
        }
        if let Some(actor_id) = self.actor_id(id) {
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.alive = hp > 0;
            }
        }
    }

    fn damage_flags(&self, id: u32) -> u8 {
        self.entities
            .find_character(CharacterId(id))
            .map(|character| (character.unknown_a8 & 0xFF) as u8)
            .unwrap_or(0)
    }

    fn set_damaged(&mut self, id: u32, damaged: bool) {
        if let Ok(character) = self.entities.character_mut(CharacterId(id)) {
            if damaged {
                character.unknown_a8 |= 1;
            } else {
                character.unknown_a8 &= !1;
            }
        }
        if let Some(actor_id) = self.actor_id(id) {
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.damaged = damaged;
            }
        }
    }

    fn is_player(&self, id: u32) -> bool {
        self.entities
            .find_character(CharacterId(id))
            .is_some_and(|character| character.script_id.eq_ignore_ascii_case("P"))
    }

    fn player_respawn_on_zero(&self) -> bool {
        self.player_respawn_on_zero
    }

    fn generic_death_on_player_zero(&self) -> bool {
        self.generic_death_on_player_zero
    }

    fn actor_kind(&self, id: u32) -> i32 {
        self.actor_id(id)
            .and_then(|actor_id| self.ai.actor(actor_id))
            .map(|actor| actor.kind.0 as i32)
            .unwrap_or(0)
    }

    fn ai_busy(&self, id: u32) -> bool {
        self.actor_id(id)
            .and_then(|actor_id| self.ai.actor(actor_id))
            .is_some_and(|actor| actor.busy_guard)
    }

    fn clear_controller(&mut self, id: u32) {
        let Some(actor_id) = self.actor_id(id) else {
            return;
        };
        let active_attack = self
            .ai
            .actor(actor_id)
            .and_then(|actor| actor.active_controller())
            .is_some_and(|controller| matches!(controller.kind, ControllerKind::Attack(_)));
        if !active_attack {
            let _ = self.ai.clear_controllers(actor_id);
        }
    }

    fn notify_damaged(&mut self, id: u32, delta: i32) {
        if let Some(actor_id) = self.actor_id(id) {
            let _ = self.ai.notify_damaged(actor_id, delta);
        }
    }

    fn notify_death_animation(&mut self, id: u32, code: u8) {
        if let Some(actor_id) = self.actor_id(id) {
            let _ = self.ai.notify_death(actor_id, code);
        }
    }

    fn damage_relation(&self, id: u32) -> i32 {
        let Some(character) = self.entities.find_character(CharacterId(id)) else {
            return -1;
        };
        self.profile_for_character(character)
            .map_or(-1, |profile| profile.relation)
    }

    fn special_death_flag(&self, id: u32) -> bool {
        let Some(character) = self.entities.find_character(CharacterId(id)) else {
            return false;
        };
        self.profile_for_character(character)
            .is_some_and(|profile| profile.special_death_flag != 0)
    }

    fn in_combat(&self, id: u32) -> bool {
        self.actor_id(id)
            .and_then(|actor_id| self.ai.actor(actor_id))
            .is_some_and(|actor| actor.in_combat())
    }

    fn lookup_flag(&self, key: &str) -> Option<i16> {
        self.variables
            .get(&key.to_ascii_lowercase())
            .copied()
            .map(|value| value as i16)
    }

    fn on_award_ep(&mut self, key: &str) {
        // `FUN_0060bc14` requires the flag to exist before reading its i16.
        let Some(value) = self.variables.get(&key.to_ascii_lowercase()).copied() else {
            return;
        };
        let Some(player_id) = self
            .entities
            .find_character_by_name("P")
            .map(|character| character.id)
        else {
            return;
        };
        if let Ok(character) = self.entities.character_mut(player_id) {
            let gained = character.award_ep(value as i16);
            let points = gained.saturating_mul(EP_LEVEL_UP_POINTS);
            *self.skill_points = self.skill_points.saturating_add(points);
        }
    }

    fn on_change_xp(&mut self, target: &str, key: &str) {
        // `0x5f8d58`: flag must exist; writes the i16 value to the cinfo
        // profile with ID equal to the target name at profile `+0x4c`.
        let Some(value) = self.variables.get(&key.to_ascii_lowercase()).copied() else {
            return;
        };
        let _ = self
            .profiles
            .write_change_xp(target, i32::from(value as i16));
    }

    fn on_damaged_cleared(&mut self, id: u32) {
        if let Some(actor_id) = self.actor_id(id) {
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.damaged = false;
            }
        }
    }
}

fn position_to_point(position: WorldPosition) -> WorldPoint {
    WorldPoint::new(f32::from(position.x), f32::from(position.y))
}

fn point_to_position(point: WorldPoint, z: i32) -> WorldPosition {
    let x = if point.x.is_finite() {
        point.x.round().clamp(0.0, f32::from(u16::MAX)) as u16
    } else {
        0
    };
    let y = if point.y.is_finite() {
        point.y.round().clamp(0.0, f32::from(u16::MAX)) as u16
    } else {
        0
    };
    WorldPosition::new(x, y, z)
}

fn entity_walk_to_ai(mode: EntityWalkMode) -> AiWalkMode {
    match mode {
        EntityWalkMode::Walk | EntityWalkMode::Default => AiWalkMode::Walk,
        EntityWalkMode::Run => AiWalkMode::Run,
        EntityWalkMode::Other(value) => AiWalkMode::Other(value.max(0) as u32),
    }
}

fn ai_walk_to_entity(mode: AiWalkMode, previous: EntityWalkMode) -> EntityWalkMode {
    match mode {
        AiWalkMode::Walk => {
            if matches!(previous, EntityWalkMode::Default) {
                EntityWalkMode::Default
            } else {
                EntityWalkMode::Walk
            }
        }
        AiWalkMode::Run => EntityWalkMode::Run,
        AiWalkMode::Other(value) => {
            let value = i32::try_from(value).unwrap_or(i32::MAX);
            EntityWalkMode::Other(value)
        }
    }
}

fn attack_style_to_command(style: AttackStyle) -> Option<AttackCommand> {
    match style {
        AttackStyle::AttackDemo => Some(AttackCommand::AttackDemo),
        AttackStyle::AttackDemo2 => Some(AttackCommand::AttackDemo2),
        AttackStyle::StaticAttack => Some(AttackCommand::StaticAttack),
        AttackStyle::MeleeAttack => Some(AttackCommand::MeleeAttack),
        AttackStyle::StaticMeleeAttack => Some(AttackCommand::StaticMeleeAttack),
        AttackStyle::MeleeAttackBlands => Some(AttackCommand::MeleeAttackBlands),
        AttackStyle::StaticMeleeAttackBlands => Some(AttackCommand::StaticMeleeAttackBlands),
    }
}

fn behavior_for_label(label: ControllerLabel) -> crate::entity::AiBehaviorMode {
    match label {
        ControllerLabel::Idle => crate::entity::AiBehaviorMode::Idle,
        ControllerLabel::Engage => crate::entity::AiBehaviorMode::Engage,
        ControllerLabel::Wander => crate::entity::AiBehaviorMode::Wander,
        ControllerLabel::Follow => crate::entity::AiBehaviorMode::Follow,
        ControllerLabel::Attack | ControllerLabel::MoveTo | ControllerLabel::LookAt => {
            crate::entity::AiBehaviorMode::Scripted
        }
    }
}

impl GameSession {
    /// Precompute live equipment combat stats keyed by entity ID.
    fn equipment_combat_map(&self) -> BTreeMap<CharacterId, EquipmentCombatStats> {
        let mut map = BTreeMap::new();
        for character in self.entities.characters() {
            let Some(entry) = self.inventory.find(&character.script_id) else {
                continue;
            };
            let Ok(bonuses) = entry.equipment.bonuses(&self.items, &self.item_db) else {
                continue;
            };
            map.insert(character.id, bonuses.combat_stats());
        }
        map
    }

    /// Decoded `actions.dat` table loaded for this session (empty when the
    /// data root has no `data/actions.dat`).
    pub fn actions(&self) -> &ActionsFile {
        &self.actions
    }

    /// Currently selected player action ID, if any.
    pub fn player_selected_action(&self) -> Option<i32> {
        self.player_selected_action
    }

    /// Select (or clear) the action used by subsequent player attacks. The
    /// action sidebar and combo executor can set this without touching combat
    /// internals.
    pub fn set_player_selected_action(&mut self, action_id: Option<i32>) {
        self.player_selected_action = action_id;
    }

    /// Weapon action IDs bound to an object definition ID in sidebar order.
    pub fn weapon_action_ids_for_object(&self, object_id: &str) -> Vec<i32> {
        self.actions
            .weapon_actions_for_object(object_id)
            .into_iter()
            .map(|record| record.id)
            .collect()
    }

    /// Resolve a decoded attack action profile for the player.
    pub fn resolve_action_attack_profile(
        &self,
        action_id: i32,
    ) -> Result<AttackActionProfile, AttackActionError> {
        let ability = self
            .entities
            .find_character_by_name("P")
            .and_then(|player| self.character_ability_for_action(player, Some(action_id)));
        AttackActionProfile::resolve(&self.actions, action_id, ability, 0.0)
    }

    /// Resolve the attack profile for a character, optionally selecting an
    /// explicit action. Missing action data returns a clear error.
    pub fn resolve_action_attack_profile_for_character(
        &self,
        character_id: CharacterId,
        action_id: Option<i32>,
    ) -> Result<AttackActionProfile, AttackActionError> {
        if let Some(action_id) = action_id {
            let ability = self
                .entities
                .find_character(character_id)
                .and_then(|character| {
                    self.character_ability_for_action(character, Some(action_id))
                });
            return AttackActionProfile::resolve(&self.actions, action_id, ability, 0.0);
        }
        self.resolve_default_attack_profile_for_character(character_id)
    }

    fn cinfo_profile_for_character(&self, character: &Character) -> Option<&Profile> {
        let profiles = self.dialogue.profiles();
        profiles
            .profile_for_character(&character.script_id)
            .or_else(|| profiles.profile_for_character(&character.profile))
            .or_else(|| profiles.profile(&character.profile))
    }

    fn character_ability_for_action(
        &self,
        character: &Character,
        action_id: Option<i32>,
    ) -> Option<AbilityTimingData> {
        let profile = self.cinfo_profile_for_character(character)?;
        let ability = match action_id {
            Some(action_id) => profile.ability_for_action(action_id),
            None => profile.offensive_ability(),
        }?;
        Some(ability_timing_data(ability))
    }

    fn equipped_weapon_object_id(&self, character: &Character) -> Option<String> {
        let entry = self.inventory.find(&character.script_id)?;
        let item_id = entry
            .equipment
            .held
            .or(entry.equipment.equipped_mirror)
            .or(entry.equipment.left_hand)?;
        let instance = self.items.get(item_id)?;
        let def = self.item_db.get(instance.def_ref)?;
        (def.category == crate::inventory::ItemCategory::Weapon).then(|| def.id.clone())
    }

    /// Resolve a data-backed attack profile for a character: first an
    /// offensive cinfo ability, then the equipped weapon's action record.
    /// Returns `Err` when no action data applies so callers can fail clearly
    /// instead of inventing a profile.
    pub fn resolve_default_attack_profile_for_character(
        &self,
        character_id: CharacterId,
    ) -> Result<AttackActionProfile, AttackActionError> {
        let character = self
            .entities
            .find_character(character_id)
            .ok_or(AttackActionError::MissingActionData { action_id: -1 })?;
        if let Some(profile) = self.cinfo_profile_for_character(character) {
            if let Some(ability) = profile.offensive_ability() {
                if self.actions.contains_id(ability.action_id) {
                    return AttackActionProfile::resolve(
                        &self.actions,
                        ability.action_id,
                        Some(ability_timing_data(ability)),
                        0.0,
                    );
                }
            }
        }
        if let Some(object_id) = self.equipped_weapon_object_id(character) {
            return AttackActionProfile::resolve_weapon_object(
                &self.actions,
                &object_id,
                None,
                None,
                0.0,
            );
        }
        Err(AttackActionError::MissingActionData { action_id: -1 })
    }

    fn resolve_ai_attack_profile(&self, character_id: CharacterId) -> Option<AttackActionProfile> {
        self.resolve_combat_attack_profile(character_id, None).ok()
    }

    /// Resolve an attack profile for combat execution.
    ///
    /// Explicit action IDs resolve strictly. `None` resolves a decoded cinfo
    /// offensive ability or equipped weapon action first; when an
    /// `actions.dat` table is loaded but the character has no usable weapon
    /// action (for example the unarmed player at the Eriv start), the session
    /// supplies the documented deterministic unarmed fallback. Synthetic
    /// sessions without `actions.dat` keep the legacy wrapper-only path.
    fn resolve_combat_attack_profile(
        &self,
        character_id: CharacterId,
        action_id: Option<i32>,
    ) -> Result<AttackActionProfile, AttackActionError> {
        match action_id {
            Some(id) if id != UNARMED_ACTION_ID => {
                self.resolve_action_attack_profile_for_character(character_id, Some(id))
            }
            Some(_) => Ok(AttackActionProfile::unarmed_fallback()),
            None => match self.resolve_default_attack_profile_for_character(character_id) {
                Ok(profile) => Ok(profile),
                Err(_) if !self.actions.records().is_empty() => {
                    Ok(AttackActionProfile::unarmed_fallback())
                }
                Err(error) => Err(error),
            },
        }
    }

    fn profile_effective_range(profile: &AttackActionProfile) -> f32 {
        match profile.hit_shape {
            AttackHitShape::MeleeArc { reach, .. } => melee_contact_reach(reach),
            AttackHitShape::RangedLine { range } => range,
        }
    }

    fn ai_attack_timing(profile: &AttackActionProfile) -> crate::ai::AiAttackTiming {
        crate::ai::AiAttackTiming {
            action_id: Some(profile.action_id),
            frame_index: profile.frame_index,
            windup_seconds: (profile.windup_ms / 1000.0) as f32,
            active_seconds: (profile.active_ms / 1000.0) as f32,
            recovery_seconds: (profile.recovery_ms / 1000.0) as f32,
            cooldown_seconds: (profile.cooldown_ms / 1000.0) as f32,
            range: profile.max_range,
        }
    }

    /// Validate a target against a decoded action profile's hit shape and
    /// shared line-of-sight blockers.
    fn validate_action_profile_target(
        &self,
        profile: &AttackActionProfile,
        from: WorldPoint,
        facing: f32,
        to: WorldPoint,
        exclude: &[CharacterId],
        self_id: CharacterId,
    ) -> Result<(), AttackGeometryMiss> {
        let distance = from.distance(to);
        if !distance.is_finite()
            || distance < profile.min_range - crate::combat::ATTACK_RANGE_EPSILON
        {
            return Err(AttackGeometryMiss::OutOfRange);
        }
        match profile.hit_shape {
            AttackHitShape::MeleeArc { reach, half_arc } => {
                check_attack_range_and_arc(from, facing, to, melee_contact_reach(reach), half_arc)?;
            }
            AttackHitShape::RangedLine { range } => {
                if distance > range + crate::combat::ATTACK_RANGE_EPSILON {
                    return Err(AttackGeometryMiss::OutOfRange);
                }
            }
        }
        let blockers = self.combat_blockers(from, to, exclude, 0.0);
        let self_proxy = CollisionProxy::circle(0, 0, 0, from, CHARACTER_COLLISION_RADIUS, 0);
        if !line_of_sight_clear(from, to, &self_proxy, &blockers) {
            return Err(AttackGeometryMiss::LineOfSightBlocked);
        }
        let _ = self_id;
        Ok(())
    }

    /// Attack the current combat target, or auto-select the nearest living
    /// non-player character within reach when no target is selected.
    ///
    /// When [`GameSession::player_selected_action`] is set, the attack uses
    /// the decoded action profile and starts the shared windup -> active ->
    /// recovery pipeline (damage applies when the active window opens). With
    /// no selected action, the legacy wrapper-only path keeps the historical
    /// immediate-hit behavior for synthetic sessions without `actions.dat`.
    pub fn player_attack_current(&mut self) -> PlayerAttackOutcome {
        self.cancel_combo_if_active(super::ComboStopReason::NewAction);
        self.perform_player_attack(None, self.player_selected_action)
    }

    /// Alias for [`GameSession::player_attack_current`] kept for callers that
    /// use the old nearest-target name.
    pub fn player_attack_nearest(&mut self) -> PlayerAttackOutcome {
        self.player_attack_current()
    }

    /// Attack a named living non-player character within reach. See
    /// [`GameSession::player_attack_current`].
    pub fn player_attack(&mut self, target_name: &str) -> PlayerAttackOutcome {
        self.cancel_combo_if_active(super::ComboStopReason::NewAction);
        self.perform_player_attack(Some(target_name), self.player_selected_action)
    }

    /// Alias for [`GameSession::player_attack`].
    pub fn player_attack_target(&mut self, target_name: &str) -> PlayerAttackOutcome {
        self.player_attack(target_name)
    }

    /// Start a player attack using an explicit decoded action ID and optional
    /// target name. Returns a clear failure when the action data is missing.
    pub fn player_action_attack(
        &mut self,
        action_id: i32,
        target_name: Option<&str>,
    ) -> PlayerAttackOutcome {
        self.cancel_combo_if_active(super::ComboStopReason::NewAction);
        self.perform_player_attack(target_name, Some(action_id))
    }

    /// Start a player action attack against the selected/nearest target.
    pub fn player_action_attack_current(&mut self, action_id: i32) -> PlayerAttackOutcome {
        self.cancel_combo_if_active(super::ComboStopReason::NewAction);
        self.perform_player_attack(None, Some(action_id))
    }

    /// True when a living non-player character should use the fight cursor
    /// and context attack: evil alignment, the selected combat target, or an
    /// AI actor that is provoked, damaged, or fighting.
    pub fn character_is_attackable(&self, id: CharacterId) -> bool {
        let Some(character) = self.entities.find_character(id) else {
            return false;
        };
        if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
            return false;
        }
        if character.ai.alignment == Some(crate::entity::Alignment::Bad)
            || self.combat_target() == Some(id)
        {
            return true;
        }
        self.ai_actor_for_character
            .get(&id)
            .and_then(|actor_id| self.ai.actor(*actor_id))
            .is_some_and(|actor| {
                actor.provoked
                    || actor.damaged
                    || actor.in_combat()
                    || matches!(actor.active_label(), ControllerLabel::Attack)
                    || actor
                        .controllers
                        .iter()
                        .any(|controller| match &controller.kind {
                            ControllerKind::Attack(_) | ControllerKind::Engage(_) => true,
                            ControllerKind::Wander(wander) => wander.attack_on_sight,
                            _ => false,
                        })
            })
    }

    /// Currently selected combat target id, if the target is still alive.
    pub fn combat_target(&self) -> Option<CharacterId> {
        let id = self.combat_target_state.selected()?;
        let target = self.entities.find_character(id)?;
        (target.is_alive() && !target.script_id.eq_ignore_ascii_case("P")).then_some(id)
    }

    /// Selected target details for HUD and tests.
    pub fn combat_target_info(&self) -> Option<CombatTargetInfo> {
        let id = self.combat_target()?;
        let target = self.entities.find_character(id)?;
        self.combat_target_info_for(target)
    }

    /// Select a target by script name.
    pub fn target_select(&mut self, target_name: &str) -> TargetSelectionOutcome {
        let Some(target) = self.entities.find_character_by_name(target_name) else {
            return TargetSelectionOutcome::UnknownTarget {
                name: target_name.to_owned(),
            };
        };
        if target.script_id.eq_ignore_ascii_case("P") {
            return TargetSelectionOutcome::UnknownTarget {
                name: target_name.to_owned(),
            };
        }
        if !target.is_alive() {
            return TargetSelectionOutcome::TargetNotAlive {
                target: target.id,
                target_name: target.script_id.clone(),
            };
        }
        let outcome = TargetSelectionOutcome::Selected {
            target: target.id,
            target_name: target.script_id.clone(),
        };
        self.combat_target_state.set(Some(target.id));
        outcome
    }

    /// Select a target by character id.
    pub fn target_select_id(&mut self, target: CharacterId) -> TargetSelectionOutcome {
        let Some(character) = self.entities.find_character(target) else {
            return TargetSelectionOutcome::UnknownTarget {
                name: target.0.to_string(),
            };
        };
        if character.script_id.eq_ignore_ascii_case("P") {
            return TargetSelectionOutcome::UnknownTarget {
                name: character.script_id.clone(),
            };
        }
        if !character.is_alive() {
            return TargetSelectionOutcome::TargetNotAlive {
                target: character.id,
                target_name: character.script_id.clone(),
            };
        }
        let outcome = TargetSelectionOutcome::Selected {
            target: character.id,
            target_name: character.script_id.clone(),
        };
        self.combat_target_state.set(Some(character.id));
        outcome
    }

    /// Select the nearest living non-player character to the player.
    pub fn target_nearest(&mut self) -> TargetSelectionOutcome {
        self.prune_combat_target();
        let Some(player) = self.entities.find_character_by_name("P") else {
            self.combat_target_state.clear();
            return TargetSelectionOutcome::NoTargetAvailable;
        };
        let player_position = player.position;
        let mut best: Option<(f64, CharacterId, String)> = None;
        for character in self.entities.characters() {
            if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
                continue;
            }
            let distance = world_position_distance_sq(character.position, player_position);
            let better = match &best {
                None => true,
                Some((best_distance, best_id, _)) => {
                    distance < *best_distance
                        || (distance == *best_distance && character.id < *best_id)
                }
            };
            if better {
                best = Some((distance, character.id, character.script_id.clone()));
            }
        }
        let Some((_, id, name)) = best else {
            self.combat_target_state.clear();
            return TargetSelectionOutcome::NoTargetAvailable;
        };
        self.combat_target_state.set(Some(id));
        TargetSelectionOutcome::Selected {
            target: id,
            target_name: name,
        }
    }

    /// Cycle the target to the next living enemy in angular order around the
    /// player (`right` on the y-down game plane).
    pub fn target_next(&mut self) -> TargetSelectionOutcome {
        self.target_cycle(1)
    }

    /// Cycle the target to the previous living enemy (manual left arrow).
    pub fn target_left(&mut self) -> TargetSelectionOutcome {
        self.target_cycle(-1)
    }

    /// Cycle the target to the next living enemy (manual right arrow).
    pub fn target_right(&mut self) -> TargetSelectionOutcome {
        self.target_cycle(1)
    }

    /// Cycle the target by `delta` entries in angular order around the
    /// player. With no current target, left/right selects the nearest living
    /// enemy. Left/right ordering follows `angle_to` on the y-down game plane.
    pub fn target_cycle(&mut self, delta: isize) -> TargetSelectionOutcome {
        self.prune_combat_target();
        let Some(player) = self.entities.find_character_by_name("P") else {
            self.combat_target_state.clear();
            return TargetSelectionOutcome::NoTargetAvailable;
        };
        let player_position = player.position;
        let from = position_to_point(player_position);
        let mut candidates: Vec<(CharacterId, String, f32, f64)> = self
            .entities
            .characters()
            .filter(|character| {
                character.is_alive() && !character.script_id.eq_ignore_ascii_case("P")
            })
            .map(|character| {
                let to = position_to_point(character.position);
                let angle = angle_to(from, to);
                let distance = world_position_distance_sq(character.position, player_position);
                (character.id, character.script_id.clone(), angle, distance)
            })
            .collect();
        if candidates.is_empty() {
            self.combat_target_state.clear();
            return TargetSelectionOutcome::NoTargetAvailable;
        }
        candidates.sort_by(|a, b| {
            a.2.total_cmp(&b.2)
                .then_with(|| a.3.total_cmp(&b.3))
                .then_with(|| a.0.cmp(&b.0))
        });
        let current = self.combat_target();
        let Some(index) = current.and_then(|selected| {
            candidates
                .iter()
                .position(|candidate| candidate.0 == selected)
        }) else {
            return self.select_nearest_candidate(&candidates);
        };
        let len = candidates.len() as isize;
        let next = (index as isize + delta).rem_euclid(len) as usize;
        let (id, name, _, _) = &candidates[next];
        self.combat_target_state.set(Some(*id));
        TargetSelectionOutcome::Selected {
            target: *id,
            target_name: name.clone(),
        }
    }

    fn select_nearest_candidate(
        &mut self,
        candidates: &[(CharacterId, String, f32, f64)],
    ) -> TargetSelectionOutcome {
        let Some((id, name, _, _)) = candidates
            .iter()
            .min_by(|a, b| a.3.total_cmp(&b.3).then_with(|| a.0.cmp(&b.0)))
        else {
            self.combat_target_state.clear();
            return TargetSelectionOutcome::NoTargetAvailable;
        };
        self.combat_target_state.set(Some(*id));
        TargetSelectionOutcome::Selected {
            target: *id,
            target_name: name.clone(),
        }
    }

    /// Cancel the current combat target.
    pub fn target_cancel(&mut self) -> TargetSelectionOutcome {
        self.combat_target_state.clear();
        self.cancel_combo_if_active(super::ComboStopReason::TargetLost);
        TargetSelectionOutcome::Cleared
    }

    /// Nearest living non-player character to a world-space point within
    /// `max_distance`. Tie-break is distance then character id.
    pub fn character_at_world_point(
        &self,
        point: WorldPoint,
        max_distance: f32,
    ) -> Option<CharacterId> {
        if !point.is_finite() || !max_distance.is_finite() || max_distance < 0.0 {
            return None;
        }
        let max_sq = max_distance * max_distance;
        let mut best: Option<(f32, CharacterId)> = None;
        for character in self.entities.characters() {
            if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
                continue;
            }
            let distance = point.distance_sq(position_to_point(character.position));
            if distance > max_sq {
                continue;
            }
            let better = match best {
                None => true,
                Some((best_distance, best_id)) => {
                    distance < best_distance
                        || (distance == best_distance && character.id < best_id)
                }
            };
            if better {
                best = Some((distance, character.id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn combat_target_info_for(&self, target: &Character) -> Option<CombatTargetInfo> {
        let player = self.entities.find_character_by_name("P")?;
        let from = position_to_point(player.position);
        let to = position_to_point(target.position);
        let distance = from.distance(to);
        let in_range = distance
            <= melee_contact_reach(PLAYER_ATTACK_RANGE) + crate::combat::ATTACK_RANGE_EPSILON;
        let in_arc = distance <= f32::EPSILON
            || normalize_angle(angle_to(from, to) - player.facing).abs()
                <= MELEE_ATTACK_HALF_ARC + 1.0e-4;
        let blockers = self.combat_blockers(from, to, &[player.id, target.id], 0.0);
        let self_proxy = CollisionProxy::circle(0, 0, 0, from, CHARACTER_COLLISION_RADIUS, 0);
        let line_of_sight = line_of_sight_clear(from, to, &self_proxy, &blockers);
        Some(CombatTargetInfo {
            id: target.id,
            name: target.script_id.clone(),
            hp: target.hp,
            max_hp: target.max_hp,
            position: target.position,
            distance,
            in_range,
            line_of_sight,
            in_arc,
        })
    }

    pub(crate) fn prune_combat_target(&mut self) {
        let Some(id) = self.combat_target_state.selected() else {
            return;
        };
        let valid = self.entities.find_character(id).is_some_and(|character| {
            character.is_alive() && !character.script_id.eq_ignore_ascii_case("P")
        });
        if !valid {
            self.combat_target_state.clear();
        }
    }

    /// Deterministic collision proxies for map walls, characters, map objects,
    /// closed doors, and carts near the segment `from -> to`. Character and
    /// map ids are assigned in stable iteration order starting at 1; proxy id
    /// 0 is reserved for the acting character.
    pub(crate) fn combat_blockers(
        &self,
        from: WorldPoint,
        to: WorldPoint,
        exclude_characters: &[CharacterId],
        circle_padding: f32,
    ) -> Vec<CollisionProxy> {
        let mut blockers = Vec::new();
        let mut next_id = 1u32;
        let cell_size = crate::ai::WORLD_UNITS_PER_CELL;
        if let Some(world) = self.world.as_ref() {
            let width = world.width() as i32;
            let height = world.height() as i32;
            if width > 0 && height > 0 {
                let min_cell_x = ((from.x.min(to.x) / cell_size).floor() as i32).max(0);
                let max_cell_x = ((from.x.max(to.x) / cell_size).floor() as i32).min(width - 1);
                let min_cell_y = ((from.y.min(to.y) / cell_size).floor() as i32).max(0);
                let max_cell_y = ((from.y.max(to.y) / cell_size).floor() as i32).min(height - 1);
                for y in min_cell_y..=max_cell_y {
                    for x in min_cell_x..=max_cell_x {
                        if !world.walkable_for_actor(x as u32, y as u32) {
                            let center = WorldPoint::new(
                                (x as f32 + 0.5) * cell_size,
                                (y as f32 + 0.5) * cell_size,
                            );
                            blockers.push(CollisionProxy::aabb(
                                next_id,
                                0,
                                0,
                                center,
                                cell_size * 0.5 - 0.5,
                                cell_size * 0.5 - 0.5,
                                0,
                            ));
                            next_id = next_id.wrapping_add(1).max(1);
                        }
                    }
                }
            }
        }
        // Static `<code>.dat` object collision from `.col` files. Doors are
        // skipped here because their collision follows the live door state
        // in the door loop below.
        if let Some(world) = self.world.as_ref() {
            let (seg_min_x, seg_max_x) = (from.x.min(to.x), from.x.max(to.x));
            let (seg_min_y, seg_max_y) = (from.y.min(to.y), from.y.max(to.y));
            for collider in world.colliders() {
                if collider.is_door {
                    continue;
                }
                for (position, radius) in collider.proxy_circles(circle_padding) {
                    if position.x + radius < seg_min_x
                        || position.x - radius > seg_max_x
                        || position.y + radius < seg_min_y
                        || position.y - radius > seg_max_y
                    {
                        continue;
                    }
                    blockers.push(CollisionProxy::circle(next_id, 0, 0, position, radius, 0));
                    next_id = next_id.wrapping_add(1).max(1);
                }
            }
        }
        for character in self.entities.characters() {
            if !character.is_alive() || exclude_characters.contains(&character.id) {
                continue;
            }
            blockers.push(CollisionProxy::circle(
                next_id,
                0,
                0,
                position_to_point(character.position),
                CHARACTER_COLLISION_RADIUS + circle_padding.max(0.0),
                0,
            ));
            next_id = next_id.wrapping_add(1).max(1);
        }
        let active_level = self.active_level();
        for object in self.entities.objects() {
            if let Some(level) = active_level.as_deref() {
                if !object.map.eq_ignore_ascii_case(level) {
                    continue;
                }
            }
            blockers.push(CollisionProxy::circle(
                next_id,
                0,
                0,
                WorldPoint::new(f32::from(object.x), f32::from(object.y)),
                OBJECT_COLLISION_RADIUS + circle_padding.max(0.0),
                0,
            ));
            next_id = next_id.wrapping_add(1).max(1);
        }
        for door in self.entities.doors() {
            if let Some(level) = active_level.as_deref() {
                if !door.map.eq_ignore_ascii_case(level) {
                    continue;
                }
            }
            if door.is_not_a_door() || door.closed_ratio <= 0.05 {
                continue;
            }
            let ratio = door.closed_ratio.clamp(0.0, 1.0);
            for component in &door.components {
                if !component.is_present() {
                    continue;
                }
                // `doors.dat` component tokens are `x, height, y` in raw
                // world units. `interpolated_position` returns ground order
                // `(x, y, height)`.
                let position = component.interpolated_position(ratio);
                let angle = component.interpolated_angle(ratio);
                let collider = self
                    .world
                    .as_ref()
                    .and_then(|world| world.collider_for_object(component.object_index as usize));
                if let Some(collider) = collider {
                    for (point, radius) in collider.proxy_circles_with_pose(
                        circle_padding,
                        position[0],
                        position[1],
                        angle,
                    ) {
                        if point.x + radius < from.x.min(to.x)
                            || point.x - radius > from.x.max(to.x)
                            || point.y + radius < from.y.min(to.y)
                            || point.y - radius > from.y.max(to.y)
                        {
                            continue;
                        }
                        blockers.push(CollisionProxy::circle(next_id, 0, 0, point, radius, 0));
                        next_id = next_id.wrapping_add(1).max(1);
                    }
                } else if position[0].is_finite() && position[1].is_finite() {
                    blockers.push(CollisionProxy::circle(
                        next_id,
                        0,
                        0,
                        WorldPoint::new(position[0], position[1]),
                        DOOR_COLLISION_RADIUS + circle_padding.max(0.0),
                        0,
                    ));
                    next_id = next_id.wrapping_add(1).max(1);
                }
            }
        }
        for cart in self.presentation.carts.values() {
            if let Some((x, y)) = cart.position {
                blockers.push(CollisionProxy::circle(
                    next_id,
                    0,
                    0,
                    WorldPoint::new(x as f32, y as f32),
                    CART_COLLISION_RADIUS + circle_padding.max(0.0),
                    0,
                ));
                next_id = next_id.wrapping_add(1).max(1);
            }
        }
        blockers
    }

    pub(crate) fn perform_player_attack(
        &mut self,
        target_name: Option<&str>,
        action_id: Option<i32>,
    ) -> PlayerAttackOutcome {
        self.sync_ai_from_entities();
        let Some(player) = self.entities.find_character_by_name("P") else {
            return PlayerAttackOutcome::NoPlayer;
        };
        if !player.is_alive() {
            return PlayerAttackOutcome::PlayerDead;
        }
        let player_id = player.id;
        let player_position = player.position;
        let player_facing = player.facing;
        let profile = match self.resolve_combat_attack_profile(player_id, action_id) {
            Ok(profile) => Some(profile),
            Err(error) => {
                if action_id.is_some() {
                    return PlayerAttackOutcome::Failed {
                        message: error.to_string(),
                    };
                }
                // No decoded action table: keep the legacy wrapper-only path
                // used by synthetic fixtures.
                None
            }
        };
        let attack_range = profile
            .as_ref()
            .map(|profile| profile.max_range)
            .unwrap_or(PLAYER_ATTACK_RANGE);
        let selection_range = profile
            .as_ref()
            .map(Self::profile_effective_range)
            .unwrap_or_else(|| melee_contact_reach(PLAYER_ATTACK_RANGE));
        let min_range = profile
            .as_ref()
            .map(|profile| profile.min_range)
            .unwrap_or(0.0);
        let default_cooldown_ms = profile
            .as_ref()
            .map(|profile| profile.cooldown_ms)
            .unwrap_or_else(|| AttackTiming::wrapper().cooldown_ms);
        if let Some(slot) = self.combat.attack_snapshot(player_id.0) {
            if slot.busy {
                return PlayerAttackOutcome::Busy {
                    phase: slot.phase,
                    cooldown_remaining_ms: slot.cooldown_remaining_ms,
                    cooldown_ms: slot.cooldown_ms,
                };
            }
        }
        let range_sq = f64::from(selection_range) * f64::from(selection_range);
        let min_range_sq = f64::from(min_range) * f64::from(min_range);
        let (target_id, target_name, target_position) = match target_name {
            Some(name) => {
                let Some(target) = self.entities.find_character_by_name(name) else {
                    return PlayerAttackOutcome::UnknownTarget {
                        name: name.to_owned(),
                    };
                };
                if target.script_id.eq_ignore_ascii_case("P") {
                    return PlayerAttackOutcome::UnknownTarget {
                        name: name.to_owned(),
                    };
                }
                if !target.is_alive() {
                    return PlayerAttackOutcome::TargetDead {
                        target: target.id,
                        target_name: target.script_id.clone(),
                    };
                }
                (target.id, target.script_id.clone(), target.position)
            }
            None => {
                self.prune_combat_target();
                if let Some(selected) = self.combat_target() {
                    if let Some(target) = self.entities.find_character(selected) {
                        (target.id, target.script_id.clone(), target.position)
                    } else {
                        return PlayerAttackOutcome::NoTargetInRange {
                            range: attack_range,
                        };
                    }
                } else {
                    let mut best: Option<(f64, CharacterId, String, WorldPosition)> = None;
                    for character in self.entities.characters() {
                        if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
                            continue;
                        }
                        let distance =
                            world_position_distance_sq(character.position, player_position);
                        if distance > range_sq || distance < min_range_sq {
                            continue;
                        }
                        let better = match &best {
                            None => true,
                            Some((best_distance, best_id, _, _)) => {
                                distance < *best_distance
                                    || (distance == *best_distance && character.id < *best_id)
                            }
                        };
                        if better {
                            best = Some((
                                distance,
                                character.id,
                                character.script_id.clone(),
                                character.position,
                            ));
                        }
                    }
                    match best {
                        Some((_, id, name, position)) => {
                            self.combat_target_state.set(Some(id));
                            (id, name, position)
                        }
                        None => {
                            return PlayerAttackOutcome::NoTargetInRange {
                                range: attack_range,
                            };
                        }
                    }
                }
            }
        };

        let from = position_to_point(player_position);
        let to = position_to_point(target_position);
        let dx = to.x - from.x;
        let dy = to.y - from.y;
        let target_facing = if dx != 0.0 || dy != 0.0 {
            dy.atan2(dx)
        } else {
            player_facing
        };
        let geometry_result = match profile.as_ref() {
            Some(profile) => self.validate_action_profile_target(
                profile,
                from,
                player_facing,
                to,
                &[player_id, target_id],
                player_id,
            ),
            None => {
                let result = check_attack_range_and_arc(
                    from,
                    player_facing,
                    to,
                    melee_contact_reach(PLAYER_ATTACK_RANGE),
                    MELEE_ATTACK_HALF_ARC,
                );
                if result.is_ok() {
                    let blockers = self.combat_blockers(from, to, &[player_id, target_id], 0.0);
                    let self_proxy =
                        CollisionProxy::circle(0, 0, 0, from, CHARACTER_COLLISION_RADIUS, 0);
                    if line_of_sight_clear(from, to, &self_proxy, &blockers) {
                        Ok(())
                    } else {
                        Err(AttackGeometryMiss::LineOfSightBlocked)
                    }
                } else {
                    result.map(|_| ())
                }
            }
        };
        if let Err(miss) = geometry_result {
            return match miss {
                AttackGeometryMiss::OutOfRange => PlayerAttackOutcome::TargetOutOfRange {
                    target: target_id,
                    target_name,
                    range: attack_range,
                },
                AttackGeometryMiss::OutOfArc => PlayerAttackOutcome::TargetOutOfArc {
                    target: target_id,
                    target_name,
                },
                AttackGeometryMiss::LineOfSightBlocked => {
                    PlayerAttackOutcome::TargetOutOfLineOfSight {
                        target: target_id,
                        target_name,
                    }
                }
            };
        }

        // Face the target before installing the attack controller.
        if dx != 0.0 || dy != 0.0 {
            if let Ok(player) = self.entities.character_mut(player_id) {
                player.facing = target_facing;
            }
            self.sync_ai_from_entities();
        }

        let variables = self.active_script_variables_snapshot();
        let equipment_map = self.equipment_combat_map();
        let strength_bonus = self
            .entities
            .find_character(player_id)
            .map(Character::strength_stat)
            .unwrap_or(0);
        let status_bonus = self
            .entities
            .find_character(player_id)
            .map(|character| {
                status_attack_bonus_for_statuses(self.item_effects.statuses(), &character.script_id)
            })
            .unwrap_or(0);
        let damage_bonus = equipment_map
            .get(&player_id)
            .map(EquipmentCombatStats::damage_bonus)
            .unwrap_or(0)
            .saturating_add(strength_bonus)
            .saturating_add(status_bonus);
        if let Some(profile) = profile {
            let command = attack_command_for_profile(&profile);
            let issued = {
                let GameSession {
                    entities,
                    ai,
                    ai_actor_for_character,
                    combat,
                    skill_points,
                    dialogue,
                    player_respawn_on_zero,
                    generic_death_on_player_zero,
                    item_effects,
                    ..
                } = self;
                let mut world = SessionCombatWorld {
                    entities,
                    ai,
                    actor_map: ai_actor_for_character,
                    variables: &variables,
                    profiles: dialogue.profiles_mut(),
                    skill_points,
                    equipment: &equipment_map,
                    player_respawn_on_zero: *player_respawn_on_zero,
                    generic_death_on_player_zero: *generic_death_on_player_zero,
                    item_effects: &*item_effects,
                };
                combat.issue_action_attack_request(&mut world, player_id.0, command, &profile)
            };
            if matches!(issued, Ok(AttackIssueOutcome::Started { .. })) {
                self.pending_action_hits.insert(
                    player_id,
                    PendingActionHit {
                        action_id: profile.action_id,
                        frame_index: profile.frame_index,
                        profile: profile.clone(),
                        target: Some(target_id),
                        damage_bonus,
                        applied: false,
                    },
                );
                self.drain_combat_events_into_session();
                self.mirror_ai_to_entities();
                self.prune_combat_target();
                return PlayerAttackOutcome::Started {
                    target: target_id,
                    target_name,
                    action_id: profile.action_id,
                    frame_index: profile.frame_index,
                    windup_ms: profile.windup_ms,
                    active_ms: profile.active_ms,
                    recovery_ms: profile.recovery_ms,
                    cooldown_ms: profile.cooldown_ms,
                };
            }
            self.drain_combat_events_into_session();
            self.mirror_ai_to_entities();
            return match issued {
                Ok(AttackIssueOutcome::RejectedBusy { .. }) => {
                    let snapshot = self.combat.attack_snapshot(player_id.0);
                    PlayerAttackOutcome::Busy {
                        phase: snapshot
                            .as_ref()
                            .map(|slot| slot.phase)
                            .unwrap_or(AttackPhase::Idle),
                        cooldown_remaining_ms: snapshot
                            .as_ref()
                            .map(|slot| slot.cooldown_remaining_ms)
                            .unwrap_or(0.0),
                        cooldown_ms: snapshot
                            .as_ref()
                            .map(|slot| slot.cooldown_ms)
                            .unwrap_or(default_cooldown_ms),
                    }
                }
                Ok(AttackIssueOutcome::Started { .. }) => PlayerAttackOutcome::Failed {
                    message: "attack started without a hit result".to_owned(),
                },
                Err(error) => PlayerAttackOutcome::Failed {
                    message: error.to_string(),
                },
            };
        }

        self.mark_retaliation_candidate_for_character(target_id);
        let outcome = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
                player_respawn_on_zero,
                generic_death_on_player_zero,
                item_effects,
                ..
            } = self;
            let mut world = SessionCombatWorld {
                entities,
                ai,
                actor_map: ai_actor_for_character,
                variables: &variables,
                profiles: dialogue.profiles_mut(),
                skill_points,
                equipment: &equipment_map,
                player_respawn_on_zero: *player_respawn_on_zero,
                generic_death_on_player_zero: *generic_death_on_player_zero,
                item_effects: &*item_effects,
            };
            let request = CombatAttackRequest {
                actor: player_id.0,
                command: PLAYER_ATTACK_COMMAND,
                timing: AttackTiming::wrapper(),
            };
            let issued = combat.issue_attack_request(&mut world, request);
            let mut hit = None;
            let mut retaliation = false;
            if matches!(issued, Ok(AttackIssueOutcome::Started { .. })) {
                match combat.apply_hit_198_with_bonus(
                    &mut world,
                    target_id.0,
                    combat_rng,
                    damage_bonus,
                ) {
                    Ok(damage) => {
                        if damage.applied && !damage.died && !damage.respawned {
                            if let (Some(&target_actor), Some(&player_actor)) = (
                                world.actor_map.get(&target_id),
                                world.actor_map.get(&player_id),
                            ) {
                                let _ = world.ai.notify_provoked(target_actor, player_actor);
                                retaliation = true;
                            }
                        }
                        hit = Some(Ok(damage));
                    }
                    Err(error) => hit = Some(Err(error.to_string())),
                }
            }
            (issued, hit, retaliation)
        };
        let (issued, hit, retaliation) = outcome;
        self.drain_combat_events_into_session();
        self.mirror_ai_to_entities();
        if retaliation {
            self.ensure_retaliation_for_characters(target_id, player_id);
        }
        self.prune_combat_target();
        let outcome = (issued, hit);
        match outcome {
            (Ok(AttackIssueOutcome::Started { command, .. }), Some(Ok(damage))) => {
                let cooldown_ms = self
                    .combat
                    .attack_snapshot(player_id.0)
                    .map(|slot| slot.cooldown_ms)
                    .unwrap_or_else(|| AttackTiming::wrapper().cooldown_ms);
                let _ = command;
                if damage.applied {
                    PlayerAttackOutcome::Hit {
                        target: target_id,
                        target_name,
                        damage: -damage.delta,
                        hp_before: damage.hp_before,
                        hp_after: damage.hp_after,
                        died: damage.died,
                        cooldown_ms,
                    }
                } else {
                    PlayerAttackOutcome::Skipped {
                        target: target_id,
                        target_name,
                        reason: damage.skip_reason,
                        hp_before: damage.hp_before,
                        hp_after: damage.hp_after,
                        cooldown_ms,
                    }
                }
            }
            (Ok(AttackIssueOutcome::Started { .. }), Some(Err(message))) => {
                PlayerAttackOutcome::Failed { message }
            }
            (Ok(AttackIssueOutcome::Started { .. }), None) => PlayerAttackOutcome::Failed {
                message: "attack started without a hit result".to_owned(),
            },
            (Ok(AttackIssueOutcome::RejectedBusy { .. }), _) => {
                let snapshot = self.combat.attack_snapshot(player_id.0);
                PlayerAttackOutcome::Busy {
                    phase: snapshot
                        .as_ref()
                        .map(|slot| slot.phase)
                        .unwrap_or(AttackPhase::Idle),
                    cooldown_remaining_ms: snapshot
                        .as_ref()
                        .map(|slot| slot.cooldown_remaining_ms)
                        .unwrap_or(0.0),
                    cooldown_ms: snapshot
                        .as_ref()
                        .map(|slot| slot.cooldown_ms)
                        .unwrap_or(default_cooldown_ms),
                }
            }
            (Err(error), _) => PlayerAttackOutcome::Failed {
                message: error.to_string(),
            },
        }
    }

    /// Post the interaction topic `i<CHARACTER_ID>` for the nearest living
    /// non-player character within [`PLAYER_INTERACT_RANGE`]. Scripts watching
    /// `MSG-i<CHARACTER_ID>` (for example `iALLIS`) start their dialogue on the
    /// next tick's VIG poll.
    pub fn interact_nearest(&mut self) -> PlayerInteractOutcome {
        self.perform_player_interact(None)
    }

    /// Interact with a named living non-player character within
    /// [`PLAYER_INTERACT_RANGE`]. See [`GameSession::interact_nearest`].
    pub fn interact_with(&mut self, target_name: &str) -> PlayerInteractOutcome {
        self.perform_player_interact(Some(target_name))
    }

    fn perform_player_interact(&mut self, target_name: Option<&str>) -> PlayerInteractOutcome {
        let Some(player) = self.entities.find_character_by_name("P") else {
            return PlayerInteractOutcome::NoPlayer;
        };
        if !player.is_alive() {
            return PlayerInteractOutcome::PlayerDead;
        }
        let player_position = player.position;
        let range_sq = f64::from(PLAYER_INTERACT_RANGE) * f64::from(PLAYER_INTERACT_RANGE);
        let (target_id, target_name) = match target_name {
            Some(name) => {
                let Some(target) = self.entities.find_character_by_name(name) else {
                    return PlayerInteractOutcome::UnknownTarget {
                        name: name.to_owned(),
                    };
                };
                if target.script_id.eq_ignore_ascii_case("P") {
                    return PlayerInteractOutcome::UnknownTarget {
                        name: name.to_owned(),
                    };
                }
                if !target.is_alive() {
                    return PlayerInteractOutcome::TargetDead {
                        target: target.id,
                        target_name: target.script_id.clone(),
                    };
                }
                if world_position_distance_sq(target.position, player_position) > range_sq {
                    return PlayerInteractOutcome::TargetOutOfRange {
                        target: target.id,
                        target_name: target.script_id.clone(),
                        range: PLAYER_INTERACT_RANGE,
                    };
                }
                (target.id, target.script_id.clone())
            }
            None => {
                let mut best: Option<(f64, CharacterId, String)> = None;
                for character in self.entities.characters() {
                    if !character.is_alive() || character.script_id.eq_ignore_ascii_case("P") {
                        continue;
                    }
                    let distance = world_position_distance_sq(character.position, player_position);
                    if distance > range_sq {
                        continue;
                    }
                    let better = match &best {
                        None => true,
                        Some((best_distance, best_id, _)) => {
                            distance < *best_distance
                                || (distance == *best_distance && character.id < *best_id)
                        }
                    };
                    if better {
                        best = Some((distance, character.id, character.script_id.clone()));
                    }
                }
                match best {
                    Some((_, id, name)) => (id, name),
                    None => {
                        return PlayerInteractOutcome::NoTargetInRange {
                            range: PLAYER_INTERACT_RANGE,
                        };
                    }
                }
            }
        };
        let topic = format!("i{target_name}");
        match self.post_message(&topic) {
            Ok(()) => PlayerInteractOutcome::Interacted {
                target: target_id,
                target_name,
                topic,
            },
            Err(error) => PlayerInteractOutcome::Failed {
                message: error.to_string(),
            },
        }
    }

    /// Reset the AI and combat subsystems for the current world.
    pub(crate) fn reset_ai_combat_state(&mut self) -> Result<(), SessionError> {
        let seed = self.config.seed;
        let config = AiConfig {
            seed,
            ..AiConfig::default()
        };
        let ai = match self.world.as_ref() {
            Some(world) => AiEngine::from_map_source(config, world)
                .map_err(|error| SessionError::Ai(error.to_string()))?,
            None => AiEngine::new(config),
        };
        self.ai = ai;
        self.animations.clear();
        self.combat = CombatState::new();
        self.combat_rng = MsVcRand::new(seed as u32);
        self.ai_actor_for_character.clear();
        self.ai_attack_log.clear();
        self.player_selected_action = None;
        self.reset_combo_runtime();
        self.pending_action_hits.clear();
        self.pending_rewards.clear();
        self.combat_event_log.clear();
        self.item_effects.clear();
        self.combat_target_state.clear();
        self.player_death_pending = false;
        self.player_death_acknowledged = false;
        Ok(())
    }

    /// Apply flat normal damage through the shared [`CombatState`] damage
    /// pipeline, then drain combat events, death handling, and AI mirroring.
    pub(crate) fn apply_session_normal_damage(
        &mut self,
        target: CharacterId,
        amount: i32,
    ) -> Result<crate::combat::DamageOutcome, String> {
        self.sync_ai_from_entities();
        let variables = self.active_script_variables_snapshot();
        let equipment_map = self.equipment_combat_map();
        let result = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
                player_respawn_on_zero,
                generic_death_on_player_zero,
                item_effects,
                ..
            } = self;
            let mut world = SessionCombatWorld {
                entities,
                ai,
                actor_map: ai_actor_for_character,
                variables: &variables,
                profiles: dialogue.profiles_mut(),
                skill_points,
                equipment: &equipment_map,
                player_respawn_on_zero: *player_respawn_on_zero,
                generic_death_on_player_zero: *generic_death_on_player_zero,
                item_effects: &*item_effects,
            };
            combat.apply_normal_damage(&mut world, target.0, amount, &mut *combat_rng)
        };
        self.drain_combat_events_into_session();
        self.mirror_ai_to_entities();
        self.prune_combat_target();
        result.map_err(|error| error.to_string())
    }

    /// Apply elemental damage through the shared [`CombatState`] damage
    /// pipeline, then drain combat events, death handling, and AI mirroring.
    pub(crate) fn apply_session_elemental_damage(
        &mut self,
        target: CharacterId,
        element: crate::combat::Element,
        amount: i32,
        na: bool,
    ) -> Result<crate::combat::DamageOutcome, String> {
        self.sync_ai_from_entities();
        let variables = self.active_script_variables_snapshot();
        let equipment_map = self.equipment_combat_map();
        let result = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
                player_respawn_on_zero,
                generic_death_on_player_zero,
                item_effects,
                ..
            } = self;
            let mut world = SessionCombatWorld {
                entities,
                ai,
                actor_map: ai_actor_for_character,
                variables: &variables,
                profiles: dialogue.profiles_mut(),
                skill_points,
                equipment: &equipment_map,
                player_respawn_on_zero: *player_respawn_on_zero,
                generic_death_on_player_zero: *generic_death_on_player_zero,
                item_effects: &*item_effects,
            };
            combat.apply_elemental_damage(
                &mut world,
                target.0,
                element,
                amount,
                na,
                &mut *combat_rng,
            )
        };
        self.drain_combat_events_into_session();
        self.mirror_ai_to_entities();
        self.prune_combat_target();
        result.map_err(|error| error.to_string())
    }

    /// Apply one tick of timed item effects, statuses, afflictions, and bombs.
    ///
    /// Timed damage (poison/sickness/damage slots) and bomb detonations route
    /// through [`CombatState::apply_normal_damage`] so they emit
    /// `CombatEvent::DamageApplied`, run death handling (death animation,
    /// player zero-HP/death pending/HUD log), and mirror AI alive state. Flat
    /// normal damage consumes no extra RNG beyond the existing death-animation
    /// selection when a target dies.
    pub(crate) fn tick_item_effects(&mut self) {
        let tick = self.item_effects.tick(TimerAtoms::TICK_MILLIS);
        for event in &tick.events {
            self.pending_events
                .push(SessionEvent::ItemEffect(event.clone()));
        }
        let mut extra_events: Vec<ItemEffectEvent> = Vec::new();
        for action in tick.actions {
            match action {
                ItemEffectTickAction::Heal { owner, amount } => {
                    if let Ok(character) = self.entities.character_by_name_mut(&owner) {
                        if character.is_alive() && amount > 0 {
                            let max_hp = i32::from(character.max_hp).max(0);
                            let next = (i32::from(character.hp) + amount).clamp(0, max_hp) as i16;
                            character.set_hp(next);
                        }
                    }
                }
                ItemEffectTickAction::Mana { owner, amount } => {
                    if let Ok(character) = self.entities.character_by_name_mut(&owner) {
                        if character.is_alive() {
                            let next = i32::from(character.secondary[0]) + amount;
                            character.secondary[0] =
                                next.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                        }
                    }
                }
                ItemEffectTickAction::Damage { owner, amount } => {
                    if amount <= 0 {
                        continue;
                    }
                    let Some(target_id) = self
                        .entities
                        .find_character_by_name(&owner)
                        .filter(|character| character.is_alive())
                        .map(|character| character.id)
                    else {
                        continue;
                    };
                    if let Err(error) = self.apply_session_normal_damage(target_id, amount) {
                        self.pending_events.push(SessionEvent::Warning(format!(
                            "timed damage failed for {owner}: {error}"
                        )));
                    }
                }
                ItemEffectTickAction::BombDetonated {
                    owner,
                    kind,
                    radius,
                    damage,
                } => {
                    let owner_position = self
                        .entities
                        .find_character_by_name(&owner)
                        .map(|character| character.position);
                    let Some(origin) = owner_position else {
                        continue;
                    };
                    let ox = f32::from(origin.x);
                    let oy = f32::from(origin.y);
                    let candidates: Vec<(String, u16, u16, bool)> = self
                        .entities
                        .characters()
                        .map(|character| {
                            (
                                character.script_id.clone(),
                                character.position.x,
                                character.position.y,
                                character.is_alive(),
                            )
                        })
                        .collect();
                    for (target_name, x, y, alive) in candidates {
                        if !alive || target_name.eq_ignore_ascii_case(&owner) {
                            continue;
                        }
                        let dx = f32::from(x) - ox;
                        let dy = f32::from(y) - oy;
                        if dx * dx + dy * dy > radius * radius {
                            continue;
                        }
                        let Some(target_id) = self
                            .entities
                            .find_character_by_name(&target_name)
                            .map(|character| character.id)
                        else {
                            continue;
                        };
                        let hp_before = self
                            .entities
                            .find_character(target_id)
                            .map(|character| character.hp)
                            .unwrap_or(0);
                        let amount = damage.max(0);
                        let (applied, hp_after) =
                            match self.apply_session_normal_damage(target_id, amount) {
                                Ok(outcome) => {
                                    let applied = if outcome.applied {
                                        i32::from(outcome.hp_before)
                                            .saturating_sub(i32::from(outcome.hp_after))
                                    } else {
                                        0
                                    };
                                    (applied, outcome.hp_after)
                                }
                                Err(error) => {
                                    self.pending_events.push(SessionEvent::Warning(format!(
                                        "bomb damage failed for {target_name}: {error}"
                                    )));
                                    (0, hp_before)
                                }
                            };
                        let still_alive = self
                            .entities
                            .find_character(target_id)
                            .is_some_and(|character| character.is_alive());
                        if kind == BombKind::Poison && still_alive {
                            let poison_duration =
                                (DEFAULT_TIMED_DURATION_SECONDS as f64 * 1000.0) as u64;
                            if let Some(event) = self.item_effects.apply_affliction(
                                &target_name,
                                AfflictionKind::Poison,
                                10.0,
                                poison_duration,
                            ) {
                                extra_events.push(event);
                            }
                        }
                        let event = ItemEffectEvent::BombDamage {
                            owner: owner.clone(),
                            target: target_name,
                            amount: applied,
                            hp_after: i32::from(hp_after),
                        };
                        extra_events.push(event);
                    }
                }
            }
        }
        for event in extra_events {
            self.item_effects.record(&event);
            self.pending_events.push(SessionEvent::ItemEffect(event));
        }
    }

    /// Synchronize AI actors with the entity store lifecycle and entity state.
    ///
    /// Actors are spawned/removed as characters appear/disappear and receive
    /// the character position, facing, AI flags, walk mode, alive/damaged
    /// state, and target mapping.
    pub(crate) fn sync_ai_from_entities(&mut self) {
        let characters: Vec<Character> = self.entities.characters().cloned().collect();
        let present: BTreeSet<CharacterId> =
            characters.iter().map(|character| character.id).collect();
        let stale: Vec<CharacterId> = self
            .ai_actor_for_character
            .keys()
            .copied()
            .filter(|id| !present.contains(id))
            .collect();
        for character_id in stale {
            if let Some(actor_id) = self.ai_actor_for_character.remove(&character_id) {
                self.ai.remove_actor(actor_id);
            }
        }
        for character in &characters {
            let mut actor_id = self
                .ai_actor_for_character
                .get(&character.id)
                .copied()
                .filter(|actor_id| self.ai.actor(*actor_id).is_some());
            if actor_id.is_none() {
                let mut spawn = ActorSpawn::new(
                    CharacterRef(character.id.0),
                    character.script_id.clone(),
                    position_to_point(character.position),
                );
                spawn.facing = character.facing;
                spawn.kind = ActorKind::NORMAL;
                spawn.walk_mode = entity_walk_to_ai(character.ai.walk_mode);
                spawn.alive = character.is_alive();
                spawn.frozen = character.ai.frozen;
                spawn.can_be_hit = character.ai.can_be_hit;
                spawn.locked = character.ai.locked;
                spawn.flags = character.flags;
                let spawned = self.ai.spawn_actor(spawn).or_else(|error| match error {
                    AiError::DuplicateActorName { .. } => self
                        .ai
                        .find_actor_by_name(&character.script_id)
                        .ok_or(error),
                    other => Err(other),
                });
                if let Ok(id) = spawned {
                    self.ai_actor_for_character.insert(character.id, id);
                    actor_id = Some(id);
                }
            }
            let Some(actor_id) = actor_id else {
                continue;
            };
            let alive = character.is_alive();
            let target = if alive {
                character
                    .ai
                    .target
                    .and_then(|target_id| self.ai_actor_for_character.get(&target_id).copied())
            } else {
                None
            };
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.character = CharacterRef(character.id.0);
                actor.script_name = character.script_id.clone();
                actor.position = position_to_point(character.position);
                actor.facing = character.facing;
                actor.alive = alive;
                actor.frozen = character.ai.frozen;
                actor.can_be_hit = character.ai.can_be_hit;
                actor.locked = character.ai.locked;
                actor.walk_mode = entity_walk_to_ai(character.ai.walk_mode);
                actor.flags = character.flags;
                actor.damaged = (character.unknown_a8 & 1) != 0;
                actor.target = target;
                if !alive {
                    actor.velocity = WorldPoint::ZERO;
                    actor.controllers.clear();
                }
            }
        }
        self.sync_animations_from_world();
    }

    /// Copy AI actor movement and state into the linked entity characters.
    pub(crate) fn mirror_ai_to_entities(&mut self) {
        let links: Vec<(CharacterId, ActorId)> = self
            .ai_actor_for_character
            .iter()
            .map(|(character_id, actor_id)| (*character_id, *actor_id))
            .collect();
        for (character_id, actor_id) in links {
            let Some(actor) = self.ai.actor(actor_id) else {
                continue;
            };
            let point = actor.position;
            let facing = actor.facing;
            let frozen = actor.frozen;
            let can_be_hit = actor.can_be_hit;
            let locked = actor.locked;
            let walk_mode = actor.walk_mode;
            let damaged = actor.damaged;
            let target_actor = actor.target;
            let label = actor.active_label();
            let movement_target =
                actor
                    .active_controller()
                    .and_then(|controller| match &controller.kind {
                        ControllerKind::MoveTo(move_to) => Some(move_to.destination),
                        ControllerKind::Engage(engage) => match engage.target {
                            crate::ai::EngageTarget::Point(point) => Some(point),
                            crate::ai::EngageTarget::Actor { .. } => None,
                        },
                        _ => None,
                    });
            let target_character = target_actor
                .and_then(|id| self.ai.actor(id))
                .map(|actor| CharacterId(actor.character.0));
            let Ok(character) = self.entities.character_mut(character_id) else {
                continue;
            };
            character.position = point_to_position(point, character.position.z);
            character.facing = facing;
            character.ai.frozen = frozen;
            character.ai.can_be_hit = can_be_hit;
            character.ai.locked = locked;
            character.ai.walk_mode = ai_walk_to_entity(walk_mode, character.ai.walk_mode);
            character.ai.behavior = behavior_for_label(label);
            character.ai.target = target_character;
            character.ai.movement_target =
                movement_target.map(|point| point_to_position(point, character.position.z));
            if damaged != ((character.unknown_a8 & 1) != 0) {
                // The entity damaged bit is owned by combat; keep it aligned
                // when the AI actor was updated directly.
                if damaged {
                    character.unknown_a8 |= 1;
                } else {
                    character.unknown_a8 &= !1;
                }
            }
        }
    }

    /// Sync a single character to its AI actor after an entity mutation.
    pub(crate) fn sync_ai_after_entity_result(&mut self, result: &crate::entity::CommandResult) {
        match result {
            crate::entity::CommandResult::CharacterPlaced { .. }
            | crate::entity::CommandResult::Healed { .. }
            | crate::entity::CommandResult::CharacterFlagChanged { .. }
            | crate::entity::CommandResult::CharacterWalkModeChanged { .. } => {
                self.sync_ai_from_entities();
            }
            crate::entity::CommandResult::HpSet { character_id, .. } => {
                let dead = self
                    .entities
                    .find_character(*character_id)
                    .is_some_and(|character| character.is_dead());
                self.sync_ai_from_entities();
                if dead {
                    if let Some(actor_id) = self.ai_actor_for_character.get(character_id).copied() {
                        let _ = self.ai.notify_death(actor_id, 0);
                    }
                }
            }
            crate::entity::CommandResult::CharacterRemoved { character_id, .. } => {
                if let Some(actor_id) = self.ai_actor_for_character.remove(character_id) {
                    self.ai.remove_actor(actor_id);
                }
            }
            crate::entity::CommandResult::CharacterStopped { character_id } => {
                let actor_id = self.ai_actor_for_character.get(character_id).copied();
                self.sync_ai_from_entities();
                if let Some(actor_id) = actor_id.or_else(|| {
                    self.entities
                        .find_character(*character_id)
                        .and_then(|character| self.ai.find_actor_by_name(&character.script_id))
                }) {
                    let _ = self.ai.clear_controllers(actor_id);
                    let _ = self.ai.set_target(actor_id, None);
                    if let Some(actor) = self.ai.actor_mut(actor_id) {
                        actor.velocity = WorldPoint::ZERO;
                    }
                }
            }
            _ => {}
        }
    }

    /// Sync a character's script-visible AI flags after a dialogue command.
    pub(crate) fn sync_character_ai_flags(&mut self, _name: &str) {
        self.sync_ai_from_entities();
    }

    fn dispatch_ai_command(&mut self, command: &str, args: &[String]) -> Result<(), SessionError> {
        self.sync_ai_from_entities();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let outcome = {
            let script_world = SessionAiScriptWorld {
                world: self.world.as_ref(),
            };
            self.ai.handle_script_command(command, &refs, &script_world)
        };
        match outcome {
            Ok(CommandOutcome::Applied) => {
                if matches!(
                    command,
                    "attackdemo"
                        | "attackdemo2"
                        | "attackdemoifprovoked"
                        | "staticattack"
                        | "meleeattack"
                        | "staticmeleeattack"
                        | "meleeattackblands"
                        | "staticmeleeattackblands"
                ) {
                    if let Some(name) = args.first() {
                        let timing = self
                            .entities
                            .find_character_by_name(name)
                            .and_then(|character| self.resolve_ai_attack_profile(character.id))
                            .map(|profile| Self::ai_attack_timing(&profile));
                        if let Some(actor_id) = self.ai.find_actor_by_name(name) {
                            let _ = self.ai.set_active_attack_timing(actor_id, timing);
                        }
                    }
                }
                if let Some(character) = args.first() {
                    self.note_script_touched_character(character);
                }
                if self.cutscene_fast_forward {
                    let _ = self.snap_fast_forward_controllers();
                    if command == "face" {
                        if let Some(name) = args.first() {
                            if let Some(actor_id) = self.ai.find_actor_by_name(name) {
                                if let Some(actor) = self.ai.actor(actor_id) {
                                    if let Some(character) = self.entities.find_character(
                                        crate::entity::CharacterId(actor.character.0),
                                    ) {
                                        let character_id = character.id;
                                        self.mark_character_discontinuity(character_id);
                                    }
                                }
                            }
                        }
                    }
                }
                self.mirror_ai_to_entities();
                if !self.cutscene_fast_forward && is_finite_tracked_control_command(command) {
                    if let Some(character) = args.first() {
                        let _ = self.dialogue.begin_control_action(character);
                    }
                }
                Ok(())
            }
            Ok(CommandOutcome::Rejected(reason)) => Err(SessionError::Ai(format!(
                "AI command '{command}' rejected: {}",
                reason.as_str()
            ))),
            Err(AiError::UnknownActorName { name })
                if matches!(
                    command,
                    "attackdemo"
                        | "attackdemo2"
                        | "attackdemoifprovoked"
                        | "staticattack"
                        | "meleeattack"
                        | "staticmeleeattack"
                        | "meleeattackblands"
                        | "staticmeleeattackblands"
                ) =>
            {
                // Several shipped scripts issue an attack order for a
                // character that is not placed on this map (for example
                // `AttackDemo2 FAY_GUARD_4` in tortoise SETUP). The original
                // handler resolves the actor and performs no action; keep the
                // script running and record the unresolved order.
                self.pending_events.push(SessionEvent::ScriptCommand {
                    command: command.to_owned(),
                    args: vec![name],
                });
                Ok(())
            }
            Err(error) => Err(SessionError::Ai(error.to_string())),
        }
    }

    /// Try to execute `AddControl` through the AI engine. Unsupported wrapper
    /// subcommands (`Filter`, `Capture`, `DelayControl`, ...) return `false` so
    /// the session host can keep its recorded control-hook fallback.
    pub(crate) fn try_dispatch_ai_addcontrol(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<bool, SessionError> {
        if args.len() < 2 {
            return Ok(false);
        }
        self.sync_ai_from_entities();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let outcome = {
            let script_world = SessionAiScriptWorld {
                world: self.world.as_ref(),
            };
            self.ai.handle_script_command(command, &refs, &script_world)
        };
        match outcome {
            Ok(CommandOutcome::Applied) => {
                if let Some(character) = args.first() {
                    self.note_script_touched_character(character);
                }
                if self.cutscene_fast_forward {
                    let _ = self.snap_fast_forward_controllers();
                }
                self.mirror_ai_to_entities();
                if !self.cutscene_fast_forward
                    && args
                        .get(1)
                        .is_some_and(|subcommand| is_finite_tracked_control_command(subcommand))
                {
                    if let Some(character) = args.first() {
                        let _ = self.dialogue.begin_control_action(character);
                    }
                }
                Ok(true)
            }
            Ok(CommandOutcome::Rejected(reason)) => Err(SessionError::Ai(format!(
                "AI command '{command}' rejected: {}",
                reason.as_str()
            ))),
            Err(
                AiError::UnsupportedCommand { .. }
                | AiError::UnknownCommand { .. }
                | AiError::UnknownPosition { .. }
                | AiError::UnknownTargetName { .. },
            ) => Ok(false),
            Err(error) => Err(SessionError::Ai(error.to_string())),
        }
    }

    fn dispatch_combat_command(
        &mut self,
        command: &str,
        args: &[String],
    ) -> Result<(), SessionError> {
        self.sync_ai_from_entities();
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let variables = self.active_script_variables_snapshot();
        let equipment_map = self.equipment_combat_map();
        let result = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
                player_respawn_on_zero,
                generic_death_on_player_zero,
                item_effects,
                ..
            } = self;
            let mut world = SessionCombatWorld {
                entities,
                ai,
                actor_map: ai_actor_for_character,
                variables: &variables,
                profiles: dialogue.profiles_mut(),
                skill_points,
                equipment: &equipment_map,
                player_respawn_on_zero: *player_respawn_on_zero,
                generic_death_on_player_zero: *generic_death_on_player_zero,
                item_effects: &*item_effects,
            };
            combat.handle_command(command, &refs, &mut world, combat_rng)
        };
        self.drain_combat_events_into_session();
        self.mirror_ai_to_entities();
        match result {
            Ok(_) => Ok(()),
            Err(error) => Err(SessionError::Combat(error.to_string())),
        }
    }

    fn drain_combat_events_into_session(&mut self) {
        // Drain in bounded passes so events produced synchronously by a
        // pending action hit (DamageApplied, DeathAnimation, HUD feedback)
        // reach the session and animation runtime in the same tick.
        for _ in 0..8 {
            let events = self.combat.drain_events();
            if events.is_empty() {
                break;
            }
            let mut active_events = Vec::new();
            let mut interrupted = Vec::new();
            for event in events {
                match &event {
                    CombatEvent::DamageApplied {
                        target,
                        delta,
                        hp_after,
                        died,
                        ..
                    } => {
                        let name = self
                            .entities
                            .find_character(CharacterId(*target))
                            .map(|character| character.script_id.clone());
                        let is_player = name
                            .as_deref()
                            .is_some_and(|name| name.eq_ignore_ascii_case("P"));
                        if *died {
                            if is_player {
                                self.player_death_pending = true;
                                if self.generic_death_on_player_zero {
                                    self.push_hud_message("You have been defeated", 40);
                                }
                            } else if let Some(name) = name {
                                self.push_hud_message(format!("{name} defeated"), 30);
                            }
                        } else if is_player && *delta < 0 {
                            self.push_hud_message(
                                format!("Took {} damage ({hp_after} HP)", -delta),
                                30,
                            );
                        }
                    }
                    CombatEvent::PlayerDied { .. } => {
                        self.player_death_pending = true;
                        self.push_hud_message("You have been defeated", 40);
                    }
                    CombatEvent::PlayerRespawned { .. } => {
                        self.player_death_pending = false;
                        self.player_death_acknowledged = false;
                        self.push_hud_message("You have been restored", 30);
                    }
                    CombatEvent::DeathAnimation { target, .. } => {
                        let is_player = self
                            .entities
                            .find_character(CharacterId(*target))
                            .is_some_and(|character| character.script_id.eq_ignore_ascii_case("P"));
                        if is_player {
                            self.player_death_pending = true;
                        }
                    }
                    _ => {}
                }
                self.record_combat_event_animation(&event);
                match &event {
                    CombatEvent::Reward { hook } => self.pending_rewards.push(hook.clone()),
                    CombatEvent::ActionAttackActive {
                        actor,
                        action_id,
                        frame_index,
                    } => active_events.push((*actor, *action_id, *frame_index)),
                    CombatEvent::AttackControllerInterrupted { actor, .. } => {
                        interrupted.push(*actor)
                    }
                    CombatEvent::AttackCooldownFinished { actor, .. } => {
                        self.pending_action_hits.remove(&CharacterId(*actor));
                    }
                    _ => {}
                }
                self.pending_events
                    .push(SessionEvent::Combat(event.clone()));
                self.combat_event_log.push(event);
            }
            for actor in interrupted {
                self.pending_action_hits.remove(&CharacterId(actor));
            }
            for (actor, action_id, frame_index) in active_events {
                self.resolve_pending_action_hit(actor, action_id, frame_index);
            }
        }
        self.prune_combat_target();
        if self.combat_event_log.len() > MAX_COMBAT_EVENT_LOG {
            let drain = self.combat_event_log.len() - MAX_COMBAT_EVENT_LOG;
            self.combat_event_log.drain(0..drain);
        }
    }

    fn resolve_pending_action_hit(&mut self, actor: u32, action_id: i32, frame_index: u16) {
        let Some(hit) = self.pending_action_hits.get(&CharacterId(actor)) else {
            return;
        };
        if hit.applied || hit.action_id != action_id || hit.frame_index != frame_index {
            return;
        }
        let target_id = hit.target;
        let profile = hit.profile.clone();
        let damage_bonus = hit.damage_bonus;
        if let Some(pending) = self.pending_action_hits.get_mut(&CharacterId(actor)) {
            pending.applied = true;
        }
        let Some(target_id) = target_id else {
            return;
        };
        let Some(attacker_character) = self.entities.find_character(CharacterId(actor)) else {
            self.pending_action_hits.remove(&CharacterId(actor));
            return;
        };
        let Some(target_character) = self.entities.find_character(target_id) else {
            self.pending_action_hits.remove(&CharacterId(actor));
            return;
        };
        if !attacker_character.is_alive() || !target_character.is_alive() {
            self.pending_action_hits.remove(&CharacterId(actor));
            return;
        }
        let from = position_to_point(attacker_character.position);
        let to = position_to_point(target_character.position);
        let facing = attacker_character.facing;
        if let Err(_miss) = self.validate_action_profile_target(
            &profile,
            from,
            facing,
            to,
            &[CharacterId(actor), target_id],
            CharacterId(actor),
        ) {
            self.pending_action_hits.remove(&CharacterId(actor));
            return;
        }
        self.mark_retaliation_candidate_for_character(target_id);
        let variables = self.active_script_variables_snapshot();
        let equipment_map = self.equipment_combat_map();
        let (warning, retaliation) = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
                player_respawn_on_zero,
                generic_death_on_player_zero,
                item_effects,
                ..
            } = self;
            let mut world = SessionCombatWorld {
                entities,
                ai,
                actor_map: ai_actor_for_character,
                variables: &variables,
                profiles: dialogue.profiles_mut(),
                skill_points,
                equipment: &equipment_map,
                player_respawn_on_zero: *player_respawn_on_zero,
                generic_death_on_player_zero: *generic_death_on_player_zero,
                item_effects: &*item_effects,
            };
            match combat.apply_hit_198_with_bonus(
                &mut world,
                target_id.0,
                &mut *combat_rng,
                damage_bonus,
            ) {
                Ok(damage) => {
                    let mut retaliation = false;
                    if damage.applied && !damage.died && !damage.respawned {
                        if let (Some(&target_actor), Some(&attacker_actor)) = (
                            world.actor_map.get(&target_id),
                            world.actor_map.get(&CharacterId(actor)),
                        ) {
                            let _ = world.ai.notify_provoked(target_actor, attacker_actor);
                            retaliation = true;
                        }
                    }
                    (None, retaliation)
                }
                Err(error) => (
                    Some(format!("action hit application failed: {error}")),
                    false,
                ),
            }
        };
        self.pending_action_hits.remove(&CharacterId(actor));
        if retaliation {
            self.ensure_retaliation_for_characters(target_id, CharacterId(actor));
        }
        if let Some(message) = warning {
            self.pending_events.push(SessionEvent::Warning(message));
        }
    }

    /// Evaluate one combat predicate through the session combat adapter.
    pub(crate) fn combat_predicate(
        &mut self,
        atom: &str,
        variables: &HashMap<String, i64>,
    ) -> Result<bool, SessionError> {
        self.sync_ai_from_entities();
        let equipment_map = self.equipment_combat_map();
        let GameSession {
            entities,
            ai,
            ai_actor_for_character,
            combat,
            skill_points,
            dialogue,
            player_respawn_on_zero,
            generic_death_on_player_zero,
            item_effects,
            ..
        } = self;
        let world = SessionCombatWorld {
            entities,
            ai,
            actor_map: ai_actor_for_character,
            variables,
            profiles: dialogue.profiles_mut(),
            skill_points,
            equipment: &equipment_map,
            player_respawn_on_zero: *player_respawn_on_zero,
            generic_death_on_player_zero: *generic_death_on_player_zero,
            item_effects: &*item_effects,
        };
        combat
            .handle_predicate(atom, &world)
            .map_err(|error| SessionError::Combat(error.to_string()))
    }

    /// Evaluate one AI predicate through the session AI engine.
    pub(crate) fn ai_predicate(&mut self, atom: &str) -> Result<bool, SessionError> {
        self.sync_ai_from_entities();
        self.ai
            .handle_script_predicate(atom)
            .map_err(|error| SessionError::Ai(error.to_string()))
    }

    fn process_ai_attack_requests(&mut self) {
        let requests = self.ai.take_attack_requests();
        for request in requests {
            self.ai_attack_log.push(request.clone());
            if self.ai_attack_log.len() > MAX_AI_ATTACK_LOG {
                let drain = self.ai_attack_log.len() - MAX_AI_ATTACK_LOG;
                self.ai_attack_log.drain(0..drain);
            }
            self.forward_ai_attack_request(&request);
        }
    }

    fn forward_ai_attack_request(&mut self, request: &AiAttackRequest) {
        let attacker = CharacterId(request.character.0);
        if self.entities.find_character(attacker).is_none() {
            return;
        }
        let Some(style_command) = attack_style_to_command(request.style) else {
            return;
        };
        let profile = if request.timing.is_some() {
            let action_id = request
                .timing
                .and_then(|timing| timing.action_id)
                .filter(|id| *id != UNARMED_ACTION_ID);
            match self.resolve_combat_attack_profile(attacker, action_id) {
                Ok(profile) => Some(profile),
                Err(error) => {
                    self.pending_events.push(SessionEvent::Warning(format!(
                        "AI attack action data unavailable: {error}"
                    )));
                    None
                }
            }
        } else {
            None
        };
        let mut hit_target = None;
        if let Some(target_actor) = request.target {
            if target_actor != request.attacker {
                if let Some(actor) = self.ai.actor(target_actor) {
                    if actor.alive && actor.can_be_hit {
                        let target_character = CharacterId(actor.character.0);
                        let target_position = actor.position;
                        let geometry_ok = match profile.as_ref() {
                            Some(profile) => self
                                .validate_action_profile_target(
                                    profile,
                                    request.origin,
                                    request.facing,
                                    target_position,
                                    &[attacker, target_character],
                                    attacker,
                                )
                                .is_ok(),
                            None => {
                                check_attack_range_and_arc(
                                    request.origin,
                                    request.facing,
                                    target_position,
                                    melee_contact_reach(request.range),
                                    MELEE_ATTACK_HALF_ARC,
                                )
                                .is_ok()
                                    && {
                                        let blockers = self.combat_blockers(
                                            request.origin,
                                            target_position,
                                            &[attacker, target_character],
                                            0.0,
                                        );
                                        let self_proxy = CollisionProxy::circle(
                                            0,
                                            0,
                                            0,
                                            request.origin,
                                            CHARACTER_COLLISION_RADIUS,
                                            0,
                                        );
                                        line_of_sight_clear(
                                            request.origin,
                                            target_position,
                                            &self_proxy,
                                            &blockers,
                                        )
                                    }
                            }
                        };
                        if geometry_ok {
                            hit_target = Some(target_character);
                        }
                    }
                }
            }
        }
        let variables = self.active_script_variables_snapshot();
        let equipment_map = self.equipment_combat_map();
        let strength_bonus = self
            .entities
            .find_character(attacker)
            .map(Character::strength_stat)
            .unwrap_or(0);
        let status_bonus = self
            .entities
            .find_character(attacker)
            .map(|character| {
                status_attack_bonus_for_statuses(self.item_effects.statuses(), &character.script_id)
            })
            .unwrap_or(0);
        let damage_bonus = equipment_map
            .get(&attacker)
            .map(EquipmentCombatStats::damage_bonus)
            .unwrap_or(0)
            .saturating_add(strength_bonus)
            .saturating_add(status_bonus);
        if let Some(target_character) = hit_target {
            self.mark_retaliation_candidate_for_character(target_character);
        }
        let mut hit_warning = None;
        let mut retaliation_target = None;
        if let Some(profile) = profile {
            let command = attack_command_for_profile(&profile);
            let issued = {
                let GameSession {
                    entities,
                    ai,
                    ai_actor_for_character,
                    combat,
                    skill_points,
                    dialogue,
                    player_respawn_on_zero,
                    generic_death_on_player_zero,
                    item_effects,
                    ..
                } = self;
                let mut world = SessionCombatWorld {
                    entities,
                    ai,
                    actor_map: ai_actor_for_character,
                    variables: &variables,
                    profiles: dialogue.profiles_mut(),
                    skill_points,
                    equipment: &equipment_map,
                    player_respawn_on_zero: *player_respawn_on_zero,
                    generic_death_on_player_zero: *generic_death_on_player_zero,
                    item_effects: &*item_effects,
                };
                combat.issue_action_attack_request(&mut world, attacker.0, command, &profile)
            };
            match issued {
                Ok(AttackIssueOutcome::Started { .. }) => {
                    self.pending_action_hits.insert(
                        attacker,
                        PendingActionHit {
                            action_id: profile.action_id,
                            frame_index: profile.frame_index,
                            profile,
                            target: hit_target,
                            damage_bonus,
                            applied: false,
                        },
                    );
                }
                Ok(AttackIssueOutcome::RejectedBusy { .. }) => {}
                Err(error) => {
                    self.pending_events.push(SessionEvent::Warning(format!(
                        "AI attack request failed: {error}"
                    )));
                }
            }
            return;
        }
        let outcome = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
                player_respawn_on_zero,
                generic_death_on_player_zero,
                item_effects,
                ..
            } = self;
            let mut world = SessionCombatWorld {
                entities,
                ai,
                actor_map: ai_actor_for_character,
                variables: &variables,
                profiles: dialogue.profiles_mut(),
                skill_points,
                equipment: &equipment_map,
                player_respawn_on_zero: *player_respawn_on_zero,
                generic_death_on_player_zero: *generic_death_on_player_zero,
                item_effects: &*item_effects,
            };
            let combat_request = CombatAttackRequest {
                actor: attacker.0,
                command: style_command,
                timing: AttackTiming::default(),
            };
            let issued = combat.issue_attack_request(&mut world, combat_request);
            let started = matches!(issued, Ok(AttackIssueOutcome::Started { .. }));
            if started {
                if let Some(target) = hit_target {
                    // Normal collision only routes through engine callback
                    // `+0x198` (base 30, weights 0.1/0.1/0.8). Actor kind 4 no
                    // longer diverts to the AI debug overlay callback `+0xc8`.
                    let result = combat
                        .apply_hit_198_with_bonus(
                            &mut world,
                            target.0,
                            &mut *combat_rng,
                            damage_bonus,
                        )
                        .map(Some);
                    match result {
                        Ok(Some(damage)) => {
                            if damage.applied && !damage.died && !damage.respawned {
                                if let Some(target_actor) = request.target {
                                    let _ =
                                        world.ai.notify_provoked(target_actor, request.attacker);
                                    retaliation_target = Some(target);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            hit_warning = Some(format!("AI hit application failed: {error}"));
                        }
                    }
                }
            }
            issued
        };
        if let Some(message) = hit_warning {
            self.pending_events.push(SessionEvent::Warning(message));
        }
        if let Some(target_character) = retaliation_target {
            self.ensure_retaliation_for_characters(target_character, attacker);
        }
        match outcome {
            Ok(_) => {}
            Err(error) => {
                self.pending_events.push(SessionEvent::Warning(format!(
                    "AI attack request failed: {error}"
                )));
            }
        }
    }

    /// Actor tag set when an enemy was observed as hostile before damage so
    /// it still retaliates after `AI+0xa4` clears its controllers.
    const RETALIATION_TAG: &'static str = "combat_retaliate";

    fn actor_is_retaliation_candidate(&self, actor_id: ActorId) -> bool {
        let Some(actor) = self.ai.actor(actor_id) else {
            return false;
        };
        if !actor.alive
            || actor.frozen
            || actor.locked
            || actor.script_name.eq_ignore_ascii_case("P")
        {
            return false;
        }
        if actor.has_tag(Self::RETALIATION_TAG) {
            return true;
        }
        if self
            .entities
            .find_character(CharacterId(actor.character.0))
            .is_some_and(|character| character.ai.alignment == Some(crate::entity::Alignment::Bad))
        {
            return true;
        }
        actor
            .controllers
            .iter()
            .any(|controller| match &controller.kind {
                ControllerKind::Attack(_) | ControllerKind::Engage(_) => true,
                ControllerKind::Wander(wander) => wander.attack_on_sight,
                _ => false,
            })
    }

    fn mark_retaliation_candidate_for_character(&mut self, character_id: CharacterId) {
        let Some(actor_id) = self.ai_actor_for_character.get(&character_id).copied() else {
            return;
        };
        if !self.actor_is_retaliation_candidate(actor_id) {
            return;
        }
        if let Some(actor) = self.ai.actor_mut(actor_id) {
            actor.set_tag(Self::RETALIATION_TAG);
        }
    }

    /// Apply a `SwitchOnSightOfPlayer <char> <AttackStyle>` trigger when the
    /// sight flag fires. Unsupported subcommands return `false` so the caller
    /// keeps the existing trigger state.
    pub(crate) fn trigger_ai_attack_on_sight(&mut self, character: &str, command: &str) -> bool {
        let style = match command.to_ascii_lowercase().as_str() {
            "attackdemo" => AttackStyle::AttackDemo,
            "attackdemo2" => AttackStyle::AttackDemo2,
            "staticattack" => AttackStyle::StaticAttack,
            "meleeattack" => AttackStyle::MeleeAttack,
            "staticmeleeattack" => AttackStyle::StaticMeleeAttack,
            "meleeattackblands" => AttackStyle::MeleeAttackBlands,
            "staticmeleeattackblands" => AttackStyle::StaticMeleeAttackBlands,
            _ => return false,
        };
        self.sync_ai_from_entities();
        let Some(actor_id) = self.ai.find_actor_by_name(character) else {
            return false;
        };
        let Some(actor) = self.ai.actor(actor_id) else {
            return false;
        };
        if !actor.alive || actor.frozen || actor.locked {
            return false;
        }
        let victim_character = CharacterId(actor.character.0);
        let actor_target = actor.target;
        if let Some(actor) = self.ai.actor_mut(actor_id) {
            actor.set_tag(Self::RETALIATION_TAG);
        }
        let player_actor = self
            .entities
            .find_character_by_name("P")
            .filter(|player| player.is_alive())
            .and_then(|player| self.ai_actor_for_character.get(&player.id).copied());
        let target = player_actor.or(actor_target);
        if let Some(target) = player_actor {
            let _ = self.ai.notify_provoked(actor_id, target);
        }
        let timing = self
            .resolve_combat_attack_profile(victim_character, None)
            .ok()
            .map(|profile| Self::ai_attack_timing(&profile));
        let controller = Controller::attack(style, target);
        if self.ai.replace_controller(actor_id, controller).is_err() {
            return false;
        }
        let _ = self.ai.set_active_attack_timing(actor_id, timing);
        self.mirror_ai_to_entities();
        true
    }

    /// Install a retaliation attack controller on a damaged non-player actor
    /// that was left idle by the verified `AI+0xa4` controller interruption.
    fn install_retaliation_for_actor(&mut self, victim_actor: ActorId, attacker_actor: ActorId) {
        if victim_actor == attacker_actor {
            return;
        }
        let Some(actor) = self.ai.actor(victim_actor) else {
            return;
        };
        if !actor.alive
            || actor.frozen
            || actor.locked
            || actor.script_name.eq_ignore_ascii_case("P")
            || !actor.controllers.is_empty()
            || !self.actor_is_retaliation_candidate(victim_actor)
        {
            return;
        }
        let victim_character = CharacterId(actor.character.0);
        let _ = self.ai.notify_provoked(victim_actor, attacker_actor);
        let timing = self
            .resolve_combat_attack_profile(victim_character, None)
            .ok()
            .map(|profile| Self::ai_attack_timing(&profile));
        let controller = Controller::attack(AttackStyle::AttackDemo2, Some(attacker_actor));
        if self.ai.replace_controller(victim_actor, controller).is_ok() {
            let _ = self.ai.set_active_attack_timing(victim_actor, timing);
        }
    }

    fn ensure_retaliation_for_characters(&mut self, victim: CharacterId, attacker: CharacterId) {
        let Some(victim_actor) = self.ai_actor_for_character.get(&victim).copied() else {
            return;
        };
        let Some(attacker_actor) = self.ai_actor_for_character.get(&attacker).copied() else {
            return;
        };
        self.install_retaliation_for_actor(victim_actor, attacker_actor);
    }

    /// Give `WanderButAttackOnSight` actors a player target when the player is
    /// within sight range and recover provoked actors that were left idle
    /// after a damage interrupt.
    fn sync_ai_combat_awareness(&mut self) {
        let Some(player) = self.entities.find_character_by_name("P").cloned() else {
            return;
        };
        if !player.is_alive() {
            return;
        }
        let Some(player_actor) = self.ai_actor_for_character.get(&player.id).copied() else {
            return;
        };
        let sight_range = self.ai.config().sight_range;
        let player_position = position_to_point(player.position);
        let actor_ids: Vec<ActorId> = self.ai.actors().map(|actor| actor.id).collect();
        let mut sight_targets = Vec::new();
        let mut idle_provoked = Vec::new();
        for actor_id in actor_ids {
            if actor_id == player_actor {
                continue;
            }
            let Some(actor) = self.ai.actor(actor_id) else {
                continue;
            };
            if !actor.alive || actor.frozen || actor.locked || !actor.can_be_hit {
                continue;
            }
            if actor.target == Some(player_actor)
                && actor.provoked
                && actor.controllers.is_empty()
                && self.actor_is_retaliation_candidate(actor_id)
            {
                idle_provoked.push(actor_id);
            }
            let on_sight =
                actor
                    .controllers
                    .first()
                    .is_some_and(|controller| match &controller.kind {
                        ControllerKind::Wander(wander) => {
                            wander.attack_on_sight
                                && (!wander.attack_if_provoked_only || actor.provoked)
                        }
                        _ => false,
                    });
            if on_sight
                && actor.target.is_none()
                && actor.position.distance(player_position) <= sight_range
            {
                sight_targets.push(actor_id);
            }
        }
        for actor_id in sight_targets {
            let should_target = self
                .ai
                .actor(actor_id)
                .is_some_and(|actor| actor.alive && actor.can_be_hit && actor.target.is_none());
            if should_target {
                let _ = self.ai.set_target(actor_id, Some(player_actor));
            }
        }
        for actor_id in idle_provoked {
            self.install_retaliation_for_actor(actor_id, player_actor);
        }
    }

    /// AI update phase of `GameSession::tick()`.
    pub(crate) fn tick_ai_phase(&mut self) {
        self.sync_ai_from_entities();
        self.sync_ai_combat_awareness();
        let dt = f32::from(TimerAtoms::TICK_MILLIS as u16) / 1000.0;
        self.ai.tick(dt);
        self.process_ai_attack_requests();
        self.mirror_ai_to_entities();
        self.prune_combat_target();
    }

    /// Combat update phase of `GameSession::tick()`.
    pub(crate) fn tick_combat_phase(&mut self) {
        let dt_ms = TimerAtoms::TICK_MILLIS as f64;
        let result = self.combat.tick(dt_ms);
        self.drain_combat_events_into_session();
        self.mirror_ai_to_entities();
        if let Err(error) = result {
            self.pending_events.push(SessionEvent::Warning(format!(
                "combat tick failed: {error}"
            )));
        }
    }

    /// Handle a script action command through AI/combat routing. Returns `true`
    /// when the command was owned and consumed by the AI/combat dispatcher.
    pub(crate) fn dispatch_ai_combat_action(
        &mut self,
        lower: &str,
        args: &[String],
    ) -> Result<bool, SessionError> {
        if should_route_ai_script_command(lower) {
            self.dispatch_ai_command(lower, args)?;
            return Ok(true);
        }
        if lower == "addcontrol" {
            let handled = self.try_dispatch_ai_addcontrol(lower, args)?;
            if handled {
                return Ok(true);
            }
            return Ok(false);
        }
        if crate::combat::handles_command(lower) {
            self.dispatch_combat_command(lower, args)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Public snapshot helpers used by `session::snapshot`.
    pub(crate) fn combat_rng_snapshot_state(&self) -> u32 {
        self.combat_rng.state()
    }

    pub(crate) fn ai_actor_links_snapshot(&self) -> Vec<super::snapshot::AiActorLinkSnapshot> {
        self.ai_actor_for_character
            .iter()
            .map(
                |(character_id, actor_id)| super::snapshot::AiActorLinkSnapshot {
                    character_id: character_id.0,
                    actor_id: actor_id.0,
                },
            )
            .collect()
    }
}

/// Commands whose controller finishes on its own and must hold `UUComplete`
/// until then. Persistent follow/wander/engage/attack controllers and instant
/// commands (`face`, `stopc`) are intentionally excluded so `UUComplete`
/// cannot hang forever on them.
fn is_finite_tracked_control_command(command: &str) -> bool {
    matches!(
        command.to_ascii_lowercase().as_str(),
        "movec" | "movecdir" | "lookat" | "lookatturn"
    )
}

fn should_route_ai_script_command(lower: &str) -> bool {
    if !crate::ai::is_ai_command(lower) {
        return false;
    }
    !matches!(lower, |"addcontrol"| "capture"
        | "tcapture"
        | "tdcapture"
        | "sequenceloops"
        | "sequencerandomlyselects"
        | "movec_1tel"
        | "freezec"
        | "unfreezec"
        | "canbehit"
        | "cannotbehit"
        | "lock"
        | "unlock"
        | "stopc"
        | "setwalktype"
        | "killc"
        | "removec"
        | "placec"
        | "addfilter"
        | "addfiltercompleteonsightofplayer"
        | "filter"
        | "delaycontrol"
        | "pushcontrol"
        | "popcontrol"
        | "notificationcontrol"
        | "setscriptflagcontrol"
        | "switchonscriptflag"
        | "switchonsightofplayer"
        | "givesightofplayerto"
        | "toscriptstancecontrol"
        | "tostancecontrol"
        | "synchronizewith"
        | "aggressivespider"
        | "runawayfrom"
        | "spiderattack"
        | "spideron"
        | "spiderbite"
        | "waituntildamaged")
}
