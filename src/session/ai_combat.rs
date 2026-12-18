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
    AttackRequest as AiAttackRequest, AttackStyle, CharacterRef, CommandOutcome, ControllerKind,
    ControllerLabel, ScriptWorld, WalkMode as AiWalkMode, WorldPoint,
};
use crate::combat::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, AttackCommand, AttackIssueOutcome, AttackPhase,
    AttackRequest as CombatAttackRequest, AttackTiming, CombatEvent, CombatState, CombatWorld,
    DamageSkipReason, DefenseGroup, DefenseProfile, Element, MsVcRand,
};
use crate::dialogue::{Profile, ProfileRegistry};
use crate::entity::{
    Character, CharacterId, EP_LEVEL_UP_POINTS, WalkMode as EntityWalkMode, WorldPosition,
};
use crate::inventory::{
    AfflictionKind, BombKind, DEFAULT_TIMED_DURATION_SECONDS, EquipmentCombatStats,
    ItemEffectEvent, ItemEffectTickAction,
};
use crate::world::WorldMap;

use super::events::{SessionEvent, TimerAtoms};
use super::host::world_named_position;
use super::{GameSession, SessionError};

const MAX_AI_ATTACK_LOG: usize = 64;
const MAX_COMBAT_EVENT_LOG: usize = 128;

/// Maximum world-unit distance for the windowed player attack action.
pub const PLAYER_ATTACK_RANGE: f32 = ATTACK_WRAPPER_ATTACK_DISTANCE;
/// Maximum world-unit distance for the windowed player talk/interact action.
pub const PLAYER_INTERACT_RANGE: f32 = ATTACK_WRAPPER_ATTACK_DISTANCE;
/// Attack command used by the deterministic player attack action.
pub const PLAYER_ATTACK_COMMAND: AttackCommand = AttackCommand::MeleeAttack;

/// Result of [`GameSession::player_attack_nearest`] /
/// [`GameSession::player_attack`].
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerAttackOutcome {
    /// Attack started and damage was applied to the target.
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
/// uses [`WorldMap::walkable`] (`hcoll == 0`), matching the hard-collision rule
/// documented by the AI module.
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
        WorldMap::walkable(self, x, y)
    }
}

/// Named-position resolver for AI script commands (`MoveC`, `EngagePoint`, ...).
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

    /// Attack the nearest living non-player character within
    /// [`PLAYER_ATTACK_RANGE`] using the deterministic combat attack timing,
    /// busy guard, hit callback `+0x198`, and combat RNG stream.
    ///
    /// On success a melee attack controller is installed on the player via
    /// [`CombatState::issue_attack_request`] (same `1200 ms` window and
    /// `2500 ms` cooldown wrapper defaults as the AI attack bridge) and the
    /// target is hit immediately with `apply_hit_198`. Combat events are
    /// drained into the session event/log and AI entities are mirrored.
    pub fn player_attack_nearest(&mut self) -> PlayerAttackOutcome {
        self.perform_player_attack(None)
    }

    /// Attack a named living non-player character within
    /// [`PLAYER_ATTACK_RANGE`]. See [`GameSession::player_attack_nearest`].
    pub fn player_attack(&mut self, target_name: &str) -> PlayerAttackOutcome {
        self.perform_player_attack(Some(target_name))
    }

    /// Alias for [`GameSession::player_attack`].
    pub fn player_attack_target(&mut self, target_name: &str) -> PlayerAttackOutcome {
        self.player_attack(target_name)
    }

    fn perform_player_attack(&mut self, target_name: Option<&str>) -> PlayerAttackOutcome {
        self.sync_ai_from_entities();
        let Some(player) = self.entities.find_character_by_name("P") else {
            return PlayerAttackOutcome::NoPlayer;
        };
        if !player.is_alive() {
            return PlayerAttackOutcome::PlayerDead;
        }
        let player_id = player.id;
        let player_position = player.position;
        let default_cooldown_ms = AttackTiming::wrapper().cooldown_ms;
        if let Some(slot) = self.combat.attack_snapshot(player_id.0) {
            if slot.busy {
                return PlayerAttackOutcome::Busy {
                    phase: slot.phase,
                    cooldown_remaining_ms: slot.cooldown_remaining_ms,
                    cooldown_ms: slot.cooldown_ms,
                };
            }
        }
        let range_sq = f64::from(PLAYER_ATTACK_RANGE) * f64::from(PLAYER_ATTACK_RANGE);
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
                if world_position_distance_sq(target.position, player_position) > range_sq {
                    return PlayerAttackOutcome::TargetOutOfRange {
                        target: target.id,
                        target_name: target.script_id.clone(),
                        range: PLAYER_ATTACK_RANGE,
                    };
                }
                (target.id, target.script_id.clone(), target.position)
            }
            None => {
                let mut best: Option<(f64, CharacterId, String, WorldPosition)> = None;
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
                    Some((_, id, name, position)) => (id, name, position),
                    None => {
                        return PlayerAttackOutcome::NoTargetInRange {
                            range: PLAYER_ATTACK_RANGE,
                        };
                    }
                }
            }
        };

        // Face the target before installing the attack controller.
        let dx = f32::from(target_position.x) - f32::from(player_position.x);
        let dy = f32::from(target_position.y) - f32::from(player_position.y);
        if dx != 0.0 || dy != 0.0 {
            if let Ok(player) = self.entities.character_mut(player_id) {
                player.facing = dy.atan2(dx);
            }
            self.sync_ai_from_entities();
        }

        let variables = self.vm.variables().clone();
        let equipment_map = self.equipment_combat_map();
        let damage_bonus = equipment_map
            .get(&player_id)
            .map(EquipmentCombatStats::damage_bonus)
            .unwrap_or(0);
        let outcome = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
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
            };
            let request = CombatAttackRequest {
                actor: player_id.0,
                command: PLAYER_ATTACK_COMMAND,
                timing: AttackTiming::wrapper(),
            };
            let issued = combat.issue_attack_request(&mut world, request);
            let mut hit = None;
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
                            }
                        }
                        hit = Some(Ok(damage));
                    }
                    Err(error) => hit = Some(Err(error.to_string())),
                }
            }
            (issued, hit)
        };
        self.drain_combat_events_into_session();
        self.mirror_ai_to_entities();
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
        self.pending_rewards.clear();
        self.combat_event_log.clear();
        self.item_effects.clear();
        Ok(())
    }

    /// Apply one tick of timed item effects, statuses, afflictions, and bombs.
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
                    if let Ok(character) = self.entities.character_by_name_mut(&owner) {
                        if character.is_alive() && amount > 0 {
                            let next = (i32::from(character.hp) - amount).max(0) as i16;
                            character.set_hp(next);
                        }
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
                    let candidates: Vec<(String, i16, u16, u16, bool)> = self
                        .entities
                        .characters()
                        .map(|character| {
                            (
                                character.script_id.clone(),
                                character.hp,
                                character.position.x,
                                character.position.y,
                                character.is_alive(),
                            )
                        })
                        .collect();
                    for (target_name, hp, x, y, alive) in candidates {
                        if !alive || target_name.eq_ignore_ascii_case(&owner) {
                            continue;
                        }
                        let dx = f32::from(x) - ox;
                        let dy = f32::from(y) - oy;
                        if dx * dx + dy * dy > radius * radius {
                            continue;
                        }
                        let applied = i32::from(hp).min(damage.max(0));
                        let next_hp = (i32::from(hp) - damage.max(0)).max(0) as i16;
                        if let Ok(character) = self.entities.character_by_name_mut(&target_name) {
                            character.set_hp(next_hp);
                        }
                        if kind == BombKind::Poison {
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
                            hp_after: i32::from(next_hp),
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
            let target = character
                .ai
                .target
                .and_then(|target_id| self.ai_actor_for_character.get(&target_id).copied());
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.character = CharacterRef(character.id.0);
                actor.script_name = character.script_id.clone();
                actor.position = position_to_point(character.position);
                actor.facing = character.facing;
                actor.alive = character.is_alive();
                actor.frozen = character.ai.frozen;
                actor.can_be_hit = character.ai.can_be_hit;
                actor.locked = character.ai.locked;
                actor.walk_mode = entity_walk_to_ai(character.ai.walk_mode);
                actor.flags = character.flags;
                actor.damaged = (character.unknown_a8 & 1) != 0;
                actor.target = target;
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
                self.mirror_ai_to_entities();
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
                self.mirror_ai_to_entities();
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
        let variables = self.vm.variables().clone();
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
        let events = self.combat.drain_events();
        if events.is_empty() {
            return;
        }
        for event in events {
            self.record_combat_event_animation(&event);
            if let CombatEvent::Reward { hook } = &event {
                self.pending_rewards.push(hook.clone());
            }
            self.pending_events
                .push(SessionEvent::Combat(event.clone()));
            self.combat_event_log.push(event);
        }
        if self.combat_event_log.len() > MAX_COMBAT_EVENT_LOG {
            let drain = self.combat_event_log.len() - MAX_COMBAT_EVENT_LOG;
            self.combat_event_log.drain(0..drain);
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
        let Some(command) = attack_style_to_command(request.style) else {
            return;
        };
        let hit_target = request.target.and_then(|target_actor| {
            if target_actor == request.attacker {
                return None;
            }
            let actor = self.ai.actor(target_actor)?;
            if !actor.alive || !actor.can_be_hit {
                return None;
            }
            if request.origin.distance(actor.position) > request.range + 1.0e-3 {
                return None;
            }
            Some(CharacterId(actor.character.0))
        });
        let variables = self.vm.variables().clone();
        let equipment_map = self.equipment_combat_map();
        let damage_bonus = equipment_map
            .get(&attacker)
            .map(EquipmentCombatStats::damage_bonus)
            .unwrap_or(0);
        let mut hit_warning = None;
        let outcome = {
            let GameSession {
                entities,
                ai,
                ai_actor_for_character,
                combat,
                combat_rng,
                skill_points,
                dialogue,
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
            };
            let combat_request = CombatAttackRequest {
                actor: attacker.0,
                command,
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
        match outcome {
            Ok(_) => {}
            Err(error) => {
                self.pending_events.push(SessionEvent::Warning(format!(
                    "AI attack request failed: {error}"
                )));
            }
        }
    }

    /// AI update phase of `GameSession::tick()`.
    pub(crate) fn tick_ai_phase(&mut self) {
        self.sync_ai_from_entities();
        let dt = f32::from(TimerAtoms::TICK_MILLIS as u16) / 1000.0;
        self.ai.tick(dt);
        self.process_ai_attack_requests();
        self.mirror_ai_to_entities();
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
