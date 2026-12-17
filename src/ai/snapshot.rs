//! Read-only AI snapshots for tests, renderer overlays, and save layers.

use super::actor::{ActorId, ActorKind, AiActor, CharacterRef, WalkMode};
use super::controller::{Controller, ControllerLabel};
use super::engine::{AiClock, AttackRequest};

/// Snapshot of one actor, including controller stack and paths.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorSnapshot {
    pub id: ActorId,
    pub character: CharacterRef,
    pub script_name: String,
    pub kind: ActorKind,
    pub position: super::geometry::WorldPoint,
    pub facing: f32,
    pub velocity: super::geometry::WorldPoint,
    pub alive: bool,
    pub frozen: bool,
    pub can_be_hit: bool,
    pub locked: bool,
    pub busy_guard: bool,
    pub busy_guard_root: u32,
    pub busy_guard_114: u32,
    pub busy_guard_98: u32,
    pub provoked: bool,
    pub damaged: bool,
    pub walk_mode: WalkMode,
    pub flags: u32,
    pub tags: Vec<String>,
    pub target: Option<ActorId>,
    pub animation: super::actor::ActorAnimation,
    /// Controller stack in execution order: index `0` is active.
    pub controllers: Vec<Controller>,
    /// Active controller label, or [`ControllerLabel::Idle`].
    pub active_controller: ControllerLabel,
    /// `actor+0x130 == 0` style idle state.
    pub idle: bool,
    /// Approximation for `INCOMBAT-<char>`.
    pub in_combat: bool,
}

impl From<&AiActor> for ActorSnapshot {
    fn from(actor: &AiActor) -> Self {
        Self {
            id: actor.id,
            character: actor.character,
            script_name: actor.script_name.clone(),
            kind: actor.kind,
            position: actor.position,
            facing: actor.facing,
            velocity: actor.velocity,
            alive: actor.alive,
            frozen: actor.frozen,
            can_be_hit: actor.can_be_hit,
            locked: actor.locked,
            busy_guard: actor.busy_guard,
            busy_guard_root: actor.busy_guard_root,
            busy_guard_114: actor.busy_guard_114,
            busy_guard_98: actor.busy_guard_98,
            provoked: actor.provoked,
            damaged: actor.damaged,
            walk_mode: actor.walk_mode,
            flags: actor.flags,
            tags: actor.tags.iter().cloned().collect(),
            target: actor.target,
            animation: actor.animation.clone(),
            controllers: actor.controllers.clone(),
            active_controller: actor.active_label(),
            idle: actor.is_idle(),
            in_combat: actor.in_combat(),
        }
    }
}

/// Snapshot of an actor's controller stack only.
#[derive(Debug, Clone, PartialEq)]
pub struct ControllerStackSnapshot {
    pub actor: ActorId,
    pub controllers: Vec<Controller>,
    pub active: ControllerLabel,
    pub idle: bool,
}

/// Stable read-only snapshot of the whole AI engine.
#[derive(Debug, Clone, PartialEq)]
pub struct AiSnapshot {
    pub clock: AiClock,
    pub rng_state: u64,
    pub next_actor_id: u32,
    /// Actors in ascending [`ActorId`] order.
    pub actors: Vec<ActorSnapshot>,
    pub queued_attack_requests: Vec<AttackRequest>,
    /// Opaque `s_ai.sav` bytes carried through the engine untouched.
    pub save_passthrough: Vec<u8>,
}

impl AiSnapshot {
    /// Find an actor snapshot by ID.
    pub fn actor(&self, id: ActorId) -> Option<&ActorSnapshot> {
        self.actors.iter().find(|actor| actor.id == id)
    }

    /// Controller stack snapshot for one actor.
    pub fn controller_stack(&self, id: ActorId) -> Option<ControllerStackSnapshot> {
        let actor = self.actor(id)?;
        Some(ControllerStackSnapshot {
            actor: actor.id,
            controllers: actor.controllers.clone(),
            active: actor.active_controller,
            idle: actor.idle,
        })
    }

    /// Count of idle actors.
    pub fn idle_actor_count(&self) -> usize {
        self.actors.iter().filter(|actor| actor.idle).count()
    }
}
