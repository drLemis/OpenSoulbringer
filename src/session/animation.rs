//! Session integration for the deterministic actor animation runtime.

use crate::ai::{ControllerLabel, WalkMode as AiWalkMode};
use crate::animation::{
    ActorAnimationInput, ActorAnimationSnapshot, ActorAnimationState, AnimationRuntime,
    AnimationSnapshot,
};
use crate::combat::CombatEvent;
use crate::entity::{CharacterId, WalkMode as EntityWalkMode};

use super::GameSession;
use super::ai_combat::action_attack_animation;

impl GameSession {
    /// Deterministic per-actor animation runtime.
    pub fn animations(&self) -> &AnimationRuntime {
        &self.animations
    }

    /// Read-only animation snapshot for renderers and tests.
    pub fn animation_snapshot(&self) -> AnimationSnapshot {
        self.animations.snapshot()
    }

    /// Animation snapshot for one character by script name.
    pub fn character_animation(&self, name: &str) -> Option<ActorAnimationSnapshot> {
        self.animations.actor_snapshot_by_name(name)
    }

    /// Read-only animation state for one character ID.
    pub fn animation_state(&self, character_id: CharacterId) -> Option<&ActorAnimationState> {
        self.animations.state(character_id)
    }

    /// Advance animation clocks by one simulation tick.
    pub(crate) fn advance_animations(&mut self, dt_ms: u32) {
        self.animations.advance(dt_ms);
    }

    /// Sample entity/AI/combat state into the animation runtime.
    pub(crate) fn sync_animations_from_world(&mut self) {
        let player_model = self.player_model.clone();
        let inputs: Vec<ActorAnimationInput> = self
            .entities
            .characters()
            .map(|character| {
                let actor_id = self.ai_actor_for_character.get(&character.id).copied();
                let actor = actor_id.and_then(|id| self.ai.actor(id));
                let attacking = actor
                    .is_some_and(|actor| matches!(actor.active_label(), ControllerLabel::Attack))
                    || self
                        .combat
                        .attack_snapshot(character.id.0)
                        .is_some_and(|slot| slot.controller_active);
                let moving =
                    actor.is_some_and(|actor| actor.velocity.x != 0.0 || actor.velocity.y != 0.0);
                let running = matches!(character.ai.walk_mode, EntityWalkMode::Run)
                    || actor.is_some_and(|actor| matches!(actor.walk_mode, AiWalkMode::Run));
                let hurt_requested = actor.is_some_and(|actor| actor.animation.hurt_requested);
                let hurt_code = actor
                    .filter(|actor| actor.animation.hurt_requested)
                    .map(|actor| actor.animation.hurt_code);
                let alive = character.is_alive() && actor.is_none_or(|actor| actor.alive);
                ActorAnimationInput {
                    character_id: character.id,
                    actor_id,
                    name: character.script_id.clone(),
                    model: (!character.profile.trim().is_empty())
                        .then(|| character.profile.clone()),
                    position: (
                        i32::from(character.position.x),
                        i32::from(character.position.y),
                    ),
                    facing: character.facing,
                    moving,
                    running,
                    alive,
                    attacking,
                    hurt_requested,
                    hurt_code,
                }
            })
            .collect();
        self.animations.sync(&inputs, player_model.as_deref());
    }

    /// Feed a drained combat event into the animation runtime.
    pub(crate) fn record_combat_event_animation(&mut self, event: &CombatEvent) {
        match event {
            CombatEvent::AttackStarted { actor, .. } => {
                self.animations.trigger_attack(CharacterId(*actor));
            }
            CombatEvent::ActionAttackStarted {
                actor, animation, ..
            } => {
                self.animations.trigger_action_attack(
                    CharacterId(*actor),
                    &action_attack_animation(animation),
                );
            }
            CombatEvent::DamageApplied { target, died, .. } if !*died => {
                self.animations.trigger_hurt(CharacterId(*target), None);
            }
            CombatEvent::DeathAnimation { target, code } => {
                self.animations
                    .trigger_death(CharacterId(*target), Some(*code));
            }
            CombatEvent::PlayerDied { target } => {
                self.animations.trigger_death(CharacterId(*target), None);
            }
            CombatEvent::PlayerRespawned { target, .. } => {
                self.animations.clear_death(CharacterId(*target));
            }
            _ => {}
        }
    }
}
