//! AI actor records, kinds, animation state, and controller stack helpers.

use std::collections::BTreeSet;
use std::fmt;

use super::controller::{Controller, ControllerLabel};
use super::geometry::{WorldPoint, angle_to};

/// Stable actor handle. The engine allocates monotonically increasing IDs
/// starting at `1` (the original uses heap pointers, which cannot be reused in
/// a deterministic replay-friendly model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActorId(pub u32);

impl fmt::Display for ActorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Actor({})", self.0)
    }
}

/// Reference to the entity/character store record driving this actor.
///
/// The AI module never dereferences this value. The session maps it to its
/// character handle and to the original EXE character array index; the
/// original actor keeps a pointer to the `0x44`-byte physics/movement object at
/// `actor+0x11c` and the character stores the AI actor handle at `char+0xb0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct CharacterRef(pub u32);

/// Original `actor+0x13c` kind/state integer, returned by `AI+0x25c`.
///
/// The engine contact response (`0x00530dc0`, engine vtable `+0xc8`) branches
/// on `4` (calls damage core with base damage `50`) and `2` (script/FX branch
/// keyed by name prefix `HR`/`EF`). Other values are preserved verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ActorKind(pub u32);

impl ActorKind {
    /// Generic actor kind (model default; original values are open).
    pub const NORMAL: Self = Self(0);
    /// Kind `2` branched by the engine contact response.
    pub const SCRIPT_FX: Self = Self(2);
    /// Kind `4` branched by the engine contact response (damage base 50).
    pub const COMBAT_CALLBACK: Self = Self(4);

    /// True for actor kind `4`.
    #[inline]
    pub const fn is_combat_callback(self) -> bool {
        self.0 == 4
    }

    /// True for actor kind `2`.
    #[inline]
    pub const fn is_script_fx(self) -> bool {
        self.0 == 2
    }
}

/// Walk mode stored by `SetWalkType` (`0x5F76B8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WalkMode {
    #[default]
    Walk,
    Run,
    /// Any future/unknown walk-mode integer preserved verbatim.
    Other(u32),
}

impl WalkMode {
    /// Parse the script tokens seen in the corpus: `walk` or `run`
    /// (case-insensitive).
    pub fn parse(token: &str) -> Option<Self> {
        if token.eq_ignore_ascii_case("walk") {
            Some(Self::Walk)
        } else if token.eq_ignore_ascii_case("run") {
            Some(Self::Run)
        } else {
            None
        }
    }
}

/// Animation/pose references attached to the actor.
///
/// The original actor clears/updates animation pointers during capture and
/// attack setup; the internal pose data is open. `hurt_requested` and
/// `hurt_code` correspond to `actor+0x120` and `actor+0x124`, written by
/// `AI+0xa8` (`0x1000a780`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActorAnimation {
    /// Current capture/pose/action name supplied by scripts or the session.
    pub pose: Option<String>,
    /// Set when a hurt/death animation code is requested (`actor+0x120 = 1`).
    pub hurt_requested: bool,
    /// Last hurt/death animation code (`actor+0x124`, observed `0..7`).
    pub hurt_code: u8,
}

/// Plain actor state owned by the AI engine.
#[derive(Debug, Clone, PartialEq)]
pub struct AiActor {
    /// Stable AI actor handle.
    pub id: ActorId,
    /// Entity/character record reference.
    pub character: CharacterRef,
    /// Character script name (case-insensitive lookup as in the EXE).
    pub script_name: String,
    /// Actor kind (`actor+0x13c`, `AI+0x25c`).
    pub kind: ActorKind,
    /// World position in raw units (`1/256` tile = 1).
    pub position: WorldPoint,
    /// Facing angle in radians, normalized to `[-PI, PI)`.
    pub facing: f32,
    /// Current velocity in world units per second.
    pub velocity: WorldPoint,
    /// Whether the actor is alive; set by death notification.
    pub alive: bool,
    /// Frozen by `FreezeC` / `UnFreezeC`; pauses controller updates.
    pub frozen: bool,
    /// Whether the actor can be hit (`CanBeHit` / `CannotBeHit`).
    pub can_be_hit: bool,
    /// Locked flag (`Lock` / `UnLock`, `AI+0xf0` query).
    pub locked: bool,
    /// Busy guard (`AI+0xb4`, `0x100046e0`). Nonzero rejects new controller
    /// commands; exact original criteria are open.
    pub busy_guard: bool,
    /// Preserved `actor[0]` root field read when `busy_guard_114 == 0`
    /// (`FUN_100046e0` returns this dword directly).
    pub busy_guard_root: u32,
    /// Preserved first busy-guard field (`actor[0x114]` in `0x100046e0`):
    /// when zero the guard returns `actor[0]` (non-busy when root is zero).
    pub busy_guard_114: u32,
    /// Preserved second busy-guard field (`actor[0x98]`): when
    /// `busy_guard_114 != 0`, busy is `busy_guard_98 == 0`.
    pub busy_guard_98: u32,
    /// Provoked flag used by `...IfProvoked` wrappers and combat integration.
    pub provoked: bool,
    /// Damaged flag for the `DAMAGED-` predicate; set by `notify_damaged`.
    pub damaged: bool,
    /// Walk speed selection.
    pub walk_mode: WalkMode,
    /// Free-form flag bits preserved for script/session tags.
    pub flags: u32,
    /// Free-form tags for filters or renderer/debug consumers.
    pub tags: BTreeSet<String>,
    /// Current target actor, if any.
    pub target: Option<ActorId>,
    /// Animation/pose references.
    pub animation: ActorAnimation,
    /// Controller stack in execution order: index `0` is the active
    /// controller (`actor+0x130`), later entries are queued/suspended behind
    /// it. Empty means idle.
    pub controllers: Vec<Controller>,
}

impl AiActor {
    pub(crate) fn from_spawn(id: ActorId, spawn: ActorSpawn) -> Self {
        Self {
            id,
            character: spawn.character,
            script_name: spawn.script_name,
            kind: spawn.kind,
            position: spawn.position,
            facing: super::geometry::normalize_angle(spawn.facing),
            velocity: WorldPoint::ZERO,
            alive: spawn.alive,
            frozen: spawn.frozen,
            can_be_hit: spawn.can_be_hit,
            locked: spawn.locked,
            busy_guard: false,
            busy_guard_root: 0,
            busy_guard_114: 0,
            busy_guard_98: 0,
            provoked: false,
            damaged: false,
            walk_mode: spawn.walk_mode,
            flags: spawn.flags,
            tags: spawn.tags,
            target: None,
            animation: ActorAnimation::default(),
            controllers: Vec::new(),
        }
    }

    /// True when the active controller pointer is empty (`AI+0x1c8` / `0x100083d0`).
    #[inline]
    pub fn is_idle(&self) -> bool {
        self.controllers.is_empty()
    }

    /// Active controller (`actor+0x130`), if not idle.
    #[inline]
    pub fn active_controller(&self) -> Option<&Controller> {
        self.controllers.first()
    }

    /// Mutable access to the active controller.
    pub fn active_controller_mut(&mut self) -> Option<&mut Controller> {
        self.controllers.first_mut()
    }

    /// Active controller label, or [`ControllerLabel::Idle`].
    pub fn active_label(&self) -> ControllerLabel {
        self.controllers
            .first()
            .map_or(ControllerLabel::Idle, |controller| controller.kind.label())
    }

    /// Push a controller on top of the stack (new active controller; previous
    /// active remains suspended behind it).
    pub fn push_controller(&mut self, controller: Controller) {
        self.controllers.insert(0, controller);
    }

    /// Append a controller behind all existing controllers so it runs after
    /// the current active controller finishes. Used by contract-level
    /// `AddControl` emulation; original wrapper internals are open.
    pub fn schedule_controller(&mut self, controller: Controller) {
        self.controllers.push(controller);
    }

    /// Replace the entire stack with one active controller.
    pub fn replace_controller(&mut self, controller: Controller) {
        self.controllers.clear();
        self.controllers.push(controller);
    }

    /// Pop the active controller (`AI+0x1cc`), revealing the next stacked
    /// controller or becoming idle.
    pub fn pop_controller(&mut self) -> Option<Controller> {
        if self.controllers.is_empty() {
            None
        } else {
            Some(self.controllers.remove(0))
        }
    }

    /// Clear all controllers and enter idle.
    pub fn clear_controllers(&mut self) {
        self.controllers.clear();
    }

    /// Approximate combat state for `INCOMBAT-<char>`. The original helper's
    /// internal field is open; this model treats a provoked actor or an active
    /// attack/engage controller as in combat.
    pub fn in_combat(&self) -> bool {
        self.provoked
            || self.controllers.iter().any(|controller| {
                matches!(
                    controller.kind,
                    super::controller::ControllerKind::Attack(_)
                        | super::controller::ControllerKind::Engage(_)
                )
            })
    }

    /// Turn to face a world point.
    pub fn face_point(&mut self, point: WorldPoint) {
        if point.is_finite() && self.position.distance_sq(point) > 1.0e-8 {
            self.facing = angle_to(self.position, point);
        }
    }

    /// Set a tag.
    pub fn set_tag(&mut self, tag: impl Into<String>) {
        self.tags.insert(tag.into());
    }

    /// True when the exact tag is present.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }

    /// Clear a tag.
    pub fn clear_tag(&mut self, tag: &str) -> bool {
        self.tags.remove(tag)
    }

    /// Clear target if it equals `target`.
    pub(crate) fn clear_target_if(&mut self, target: ActorId) {
        if self.target == Some(target) {
            self.target = None;
        }
    }
}

/// Input used to spawn/restore an AI actor.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorSpawn {
    /// Entity/character reference.
    pub character: CharacterRef,
    /// Case-insensitive script name.
    pub script_name: String,
    /// World position.
    pub position: WorldPoint,
    /// Initial facing angle in radians.
    pub facing: f32,
    /// Actor kind (`actor+0x13c`).
    pub kind: ActorKind,
    /// Walk mode.
    pub walk_mode: WalkMode,
    /// Free-form flags.
    pub flags: u32,
    /// Free-form tags.
    pub tags: BTreeSet<String>,
    /// Alive state (defaults to `true`).
    pub alive: bool,
    /// Frozen state (defaults to `false`).
    pub frozen: bool,
    /// Can-be-hit state (defaults to `true`).
    pub can_be_hit: bool,
    /// Locked state (defaults to `false`).
    pub locked: bool,
}

impl ActorSpawn {
    /// Construct a spawn with defaults: alive, not frozen, hittable, walk mode.
    pub fn new(
        character: CharacterRef,
        script_name: impl Into<String>,
        position: WorldPoint,
    ) -> Self {
        Self {
            character,
            script_name: script_name.into(),
            position,
            facing: 0.0,
            kind: ActorKind::NORMAL,
            walk_mode: WalkMode::Walk,
            flags: 0,
            tags: BTreeSet::new(),
            alive: true,
            frozen: false,
            can_be_hit: true,
            locked: false,
        }
    }

    pub fn with_facing(mut self, facing: f32) -> Self {
        self.facing = facing;
        self
    }

    pub fn with_kind(mut self, kind: ActorKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn with_walk_mode(mut self, walk_mode: WalkMode) -> Self {
        self.walk_mode = walk_mode;
        self
    }

    pub fn with_flags(mut self, flags: u32) -> Self {
        self.flags = flags;
        self
    }

    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.insert(tag.into());
        self
    }
}

impl Default for ActorSpawn {
    fn default() -> Self {
        Self::new(CharacterRef(0), String::new(), WorldPoint::ZERO)
    }
}
