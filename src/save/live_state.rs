//! Engine sidecar for live state that the original three save files do not
//! carry: character world positions, facing, profiles, model/visibility,
//! character AI hooks, AI actors and controller stacks, combat attack slots,
//! script waits/cursors, and presentation/camera state.
//!
//! The sidecar is deterministic JSON (`s_live.json`) stored beside
//! `s_main.sav` in a slot directory. It contains only engine state strings and
//! numbers, never raw asset or save-section bytes. A missing sidecar keeps the
//! legacy start-point reconstruction. A present but invalid sidecar is a hard
//! load error before any live session state changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::script::ScriptCursor;
use crate::session::magic::MAX_SECULORUM_BIAS;
use crate::session::{McapOverride, PresentationState, SpellSchool, SpellbookState};

use super::error::SaveError;
use super::hardening::WriteOptions;

/// File name of the live-state sidecar inside a save slot directory.
pub const LIVE_STATE_FILE_NAME: &str = "s_live.json";
/// Supported live-state sidecar schema version.
pub const LIVE_STATE_SCHEMA_VERSION: u32 = 2;
/// Earlier schema version accepted on read (positions/facing/profile/model
/// only). Saves always write [`LIVE_STATE_SCHEMA_VERSION`].
pub const LIVE_STATE_LEGACY_SCHEMA_VERSION: u32 = 1;
const MAX_NAME_BYTES: usize = 4096;
const MAX_ACTORS: usize = 10_000;
const MAX_CONTROLLERS_PER_ACTOR: usize = 4096;
const MAX_COMBAT_SLOTS: usize = 10_000;

fn default_true() -> bool {
    true
}

fn corrupt(message: impl Into<String>) -> SaveError {
    SaveError::Corrupt {
        file: LIVE_STATE_FILE_NAME,
        offset: 0,
        message: message.into(),
    }
}

fn validate_text(what: &str, text: &str, allow_empty: bool) -> Result<(), SaveError> {
    if text.len() > MAX_NAME_BYTES {
        return Err(corrupt(format!("{what} exceeds {MAX_NAME_BYTES} bytes")));
    }
    if text.contains('\0') {
        return Err(corrupt(format!("{what} contains an embedded NUL")));
    }
    if !allow_empty && text.trim().is_empty() {
        return Err(corrupt(format!("{what} must not be empty")));
    }
    Ok(())
}

fn validate_finite(what: &str, value: f32) -> Result<(), SaveError> {
    if !value.is_finite() {
        return Err(corrupt(format!("{what} is not finite")));
    }
    Ok(())
}

fn validate_finite_f64(what: &str, value: f64) -> Result<(), SaveError> {
    if !value.is_finite() {
        return Err(corrupt(format!("{what} is not finite")));
    }
    Ok(())
}

/// Planar world point in raw AI/entity units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LivePoint {
    pub x: f32,
    pub y: f32,
}

impl LivePoint {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn validate(&self, what: &str) -> Result<(), SaveError> {
        validate_finite(&format!("{what}.x"), self.x)?;
        validate_finite(&format!("{what}.y"), self.y)
    }
}

/// Integer world position used by character AI hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveWorldPosition {
    pub x: u16,
    pub y: u16,
    pub z: i32,
}

/// Grid coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveGridCoord {
    pub x: u32,
    pub y: u32,
}

/// Cell coordinate used by the engage controller destination cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCellCoord {
    pub x: u16,
    pub y: u16,
}

/// Axis-aligned world rectangle used by wander bounds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveRect {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl LiveRect {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        validate_finite(&format!("{what}.min_x"), self.min_x)?;
        validate_finite(&format!("{what}.min_y"), self.min_y)?;
        validate_finite(&format!("{what}.max_x"), self.max_x)?;
        validate_finite(&format!("{what}.max_y"), self.max_y)
    }
}

/// Saved path cells and waypoints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LivePath {
    pub cells: Vec<LiveGridCoord>,
    pub waypoints: Vec<LivePoint>,
}

impl LivePath {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        if self.cells.len() > 1_000_000 || self.waypoints.len() > 1_000_000 {
            return Err(corrupt(format!("{what} is unreasonably large")));
        }
        for (index, point) in self.waypoints.iter().enumerate() {
            point.validate(&format!("{what}.waypoints[{index}]"))?;
        }
        Ok(())
    }
}

/// Movement controller path state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveMovementState {
    #[serde(default)]
    pub path: Option<LivePath>,
    #[serde(default)]
    pub goal: Option<LivePoint>,
    pub next_waypoint: usize,
    pub path_failed: bool,
}

impl LiveMovementState {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        if let Some(path) = &self.path {
            path.validate(&format!("{what}.path"))?;
            if self.next_waypoint > path.waypoints.len() {
                return Err(corrupt(format!(
                    "{what}.next_waypoint is past the saved waypoint list"
                )));
            }
        }
        if let Some(goal) = &self.goal {
            goal.validate(&format!("{what}.goal"))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveAiBehaviorMode {
    Idle,
    Scripted,
    Wander,
    Follow,
    Engage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveEntityWalkMode {
    Default,
    Walk,
    Run,
    Other(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveAlignment {
    Good,
    Bad,
    Neutral,
}

/// Saved live `CharacterAiState` hook fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCharacterAiState {
    pub behavior: LiveAiBehaviorMode,
    pub frozen: bool,
    pub can_be_hit: bool,
    pub locked: bool,
    pub walk_mode: LiveEntityWalkMode,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub movement_target: Option<LiveWorldPosition>,
    #[serde(default)]
    pub animation: Option<String>,
    #[serde(default)]
    pub alignment: Option<LiveAlignment>,
}

impl LiveCharacterAiState {
    fn validate(&self, name: &str) -> Result<(), SaveError> {
        if let Some(target) = &self.target {
            validate_text(&format!("character {name:?} AI target"), target, false)?;
        }
        if let Some(animation) = &self.animation {
            validate_text(&format!("character {name:?} AI animation"), animation, true)?;
        }
        Ok(())
    }
}

/// One world-entity object removed by player interaction for a map.
///
/// Entity objects from `nwobj.dat` are respawned from the static placement
/// list on load, so the sidecar records which live objects were picked up or
/// removed from a container. The key is the active map name plus the object's
/// stable placement fields; `parent` names the direct container for removed
/// child objects and is empty for top-level objects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveWorldObjectRemoval {
    /// Active map/level name the object belonged to.
    pub map: String,
    /// Object instance name (`Object::name`).
    pub name: String,
    /// Object item type (`Object::item_type`).
    pub item_type: String,
    /// Raw 24.8 world X.
    pub x: u16,
    /// Raw 24.8 world Y.
    pub y: u16,
    /// Direct container's object name for a removed child, or empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
}

impl LiveWorldObjectRemoval {
    /// Create a top-level removal record.
    pub fn new(
        map: impl Into<String>,
        name: impl Into<String>,
        item_type: impl Into<String>,
        x: u16,
        y: u16,
    ) -> Self {
        Self {
            map: map.into(),
            name: name.into(),
            item_type: item_type.into(),
            x,
            y,
            parent: String::new(),
        }
    }

    /// Set the direct container object name for a removed child object.
    pub fn with_parent(mut self, parent: impl Into<String>) -> Self {
        self.parent = parent.into();
        self
    }

    fn validate(&self) -> Result<(), SaveError> {
        validate_text("world removal map", &self.map, false)?;
        validate_text("world removal name", &self.name, false)?;
        validate_text("world removal item type", &self.item_type, false)?;
        validate_text("world removal parent", &self.parent, true)?;
        Ok(())
    }
}

/// Engine-side world object state not carried by the original save files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveWorldState {
    /// Objects removed by interaction, in deterministic removal order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_objects: Vec<LiveWorldObjectRemoval>,
}

impl LiveWorldState {
    /// True when no world object mutations are recorded.
    pub fn is_empty(&self) -> bool {
        self.removed_objects.is_empty()
    }

    fn validate(&self) -> Result<(), SaveError> {
        for removal in &self.removed_objects {
            removal.validate()?;
        }
        Ok(())
    }
}

/// Saved live state for one character entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCharacterState {
    /// Character script id (`Character.script_id` / `s_main.sav` P name).
    pub name: String,
    /// Character profile name (`Character.profile`).
    pub profile: String,
    /// 24.8 fixed-point world X.
    pub x: u16,
    /// 24.8 fixed-point world Y.
    pub y: u16,
    /// Integer world height Z.
    pub z: i32,
    /// Facing angle in radians.
    pub facing: f32,
    /// Stable entity character ID (`CharacterId`). Optional for schema 1.
    #[serde(default)]
    pub id: Option<u32>,
    /// Model index (`Character.model_index`).
    #[serde(default)]
    pub model_index: Option<u32>,
    /// Character visibility flag.
    #[serde(default = "default_true")]
    pub visible: bool,
    /// `mcap` placement flag.
    #[serde(default)]
    pub mcap: bool,
    /// Saved character AI hook fields.
    #[serde(default)]
    pub ai: Option<LiveCharacterAiState>,
}

impl LiveCharacterState {
    pub fn validate(&self) -> Result<(), SaveError> {
        validate_text("character name", &self.name, false)?;
        validate_text("character profile", &self.profile, true)?;
        if !self.facing.is_finite() {
            return Err(corrupt(format!(
                "character {:?} has a non-finite facing angle",
                self.name
            )));
        }
        if self.id == Some(0) {
            return Err(corrupt(format!(
                "character {:?} has invalid ID 0",
                self.name
            )));
        }
        if let Some(ai) = &self.ai {
            ai.validate(&self.name)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveAiWalkMode {
    Walk,
    Run,
    Other(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveActorAnimation {
    #[serde(default)]
    pub pose: Option<String>,
    pub hurt_requested: bool,
    pub hurt_code: u8,
}

impl LiveActorAnimation {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        if let Some(pose) = &self.pose {
            validate_text(&format!("{what}.pose"), pose, true)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveWanderPhase {
    MovingToTarget,
    WaitingAtTarget,
    ReturningHome,
    WaitingAtHome,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveAttackPhase {
    Approach,
    Windup,
    Recover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveAttackStyle {
    AttackDemo,
    AttackDemo2,
    StaticAttack,
    MeleeAttack,
    StaticMeleeAttack,
    MeleeAttackBlands,
    StaticMeleeAttackBlands,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveEngageTarget {
    Actor { actor: u32, last_known: LivePoint },
    Point { point: LivePoint },
}

impl LiveEngageTarget {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        match self {
            Self::Actor { last_known, .. } => last_known.validate(&format!("{what}.last_known")),
            Self::Point { point } => point.validate(&format!("{what}.point")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveLookAtTarget {
    Actor { actor: u32 },
    Point { point: LivePoint },
}

impl LiveLookAtTarget {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        if let Self::Point { point } = self {
            point.validate(&format!("{what}.point"))?;
        }
        Ok(())
    }
}

/// Saved AI controller state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LiveControllerKind {
    Idle,
    Engage {
        target: LiveEngageTarget,
        radius: f32,
        face_on_arrival: bool,
        path_margin: f32,
        destination_cell: Option<LiveCellCoord>,
        path_failed_flag: bool,
        wait_flag: bool,
        path_distance: f32,
        movement: LiveMovementState,
    },
    Wander {
        home: LivePoint,
        bounds: LiveRect,
        restricted: bool,
        return_home: bool,
        pause_seconds: f32,
        attack_on_sight: bool,
        attack_if_provoked_only: bool,
        phase: LiveWanderPhase,
        cycle: u32,
        destination: Option<LivePoint>,
        wait_remaining: f32,
        path_length_threshold: f32,
        path_distance: f32,
        max_refill_waypoints: u32,
        movement: LiveMovementState,
    },
    Follow {
        target: u32,
        stop_distance: f32,
        long_range: bool,
        within_range: bool,
        movement: LiveMovementState,
    },
    Attack {
        style: LiveAttackStyle,
        target: Option<u32>,
        if_provoked_only: bool,
        phase: LiveAttackPhase,
        timer: f32,
        swing_index: u32,
        movement: LiveMovementState,
    },
    MoveTo {
        destination: LivePoint,
        mode: Option<String>,
        force_run: Option<bool>,
        /// `MoveCDir` record arrival facing angle (`None` for `MoveC`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        face_angle: Option<f32>,
        movement: LiveMovementState,
    },
    LookAt {
        target: LiveLookAtTarget,
        follow: bool,
        turn: bool,
    },
}

impl LiveControllerKind {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        match self {
            Self::Idle => Ok(()),
            Self::Engage {
                target,
                radius,
                path_margin,
                path_distance,
                movement,
                ..
            } => {
                target.validate(&format!("{what}.target"))?;
                validate_finite(&format!("{what}.radius"), *radius)?;
                validate_finite(&format!("{what}.path_margin"), *path_margin)?;
                validate_finite(&format!("{what}.path_distance"), *path_distance)?;
                movement.validate(&format!("{what}.movement"))
            }
            Self::Wander {
                home,
                bounds,
                pause_seconds,
                destination,
                wait_remaining,
                path_length_threshold,
                path_distance,
                movement,
                ..
            } => {
                home.validate(&format!("{what}.home"))?;
                bounds.validate(&format!("{what}.bounds"))?;
                validate_finite(&format!("{what}.pause_seconds"), *pause_seconds)?;
                if let Some(destination) = destination {
                    destination.validate(&format!("{what}.destination"))?;
                }
                validate_finite(&format!("{what}.wait_remaining"), *wait_remaining)?;
                validate_finite(
                    &format!("{what}.path_length_threshold"),
                    *path_length_threshold,
                )?;
                validate_finite(&format!("{what}.path_distance"), *path_distance)?;
                movement.validate(&format!("{what}.movement"))
            }
            Self::Follow {
                stop_distance,
                movement,
                ..
            } => {
                validate_finite(&format!("{what}.stop_distance"), *stop_distance)?;
                movement.validate(&format!("{what}.movement"))
            }
            Self::Attack {
                timer, movement, ..
            } => {
                validate_finite(&format!("{what}.timer"), *timer)?;
                movement.validate(&format!("{what}.movement"))
            }
            Self::MoveTo {
                destination,
                mode,
                face_angle,
                movement,
                ..
            } => {
                destination.validate(&format!("{what}.destination"))?;
                if let Some(mode) = mode {
                    validate_text(&format!("{what}.mode"), mode, true)?;
                }
                if let Some(face_angle) = face_angle {
                    validate_finite(&format!("{what}.face_angle"), *face_angle)?;
                }
                movement.validate(&format!("{what}.movement"))
            }
            Self::LookAt { target, .. } => target.validate(&format!("{what}.target")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveController {
    pub kind: LiveControllerKind,
    pub created_frame: u64,
    pub elapsed: f32,
}

impl LiveController {
    fn validate(&self, what: &str) -> Result<(), SaveError> {
        validate_finite(&format!("{what}.elapsed"), self.elapsed)?;
        self.kind.validate(&format!("{what}.kind"))
    }
}

/// Saved live AI actor state, including its controller stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveAiActor {
    pub id: u32,
    pub character: u32,
    pub script_name: String,
    pub kind: u32,
    pub position: LivePoint,
    pub facing: f32,
    pub velocity: LivePoint,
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
    pub walk_mode: LiveAiWalkMode,
    pub flags: u32,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub target: Option<u32>,
    pub animation: LiveActorAnimation,
    #[serde(default)]
    pub controllers: Vec<LiveController>,
}

impl LiveAiActor {
    fn validate(&self) -> Result<(), SaveError> {
        if self.id == 0 {
            return Err(corrupt("AI actor has invalid ID 0"));
        }
        validate_text("AI actor script name", &self.script_name, false)?;
        let what = format!("AI actor {:?}", self.script_name);
        self.position.validate(&format!("{what}.position"))?;
        validate_finite(&format!("{what}.facing"), self.facing)?;
        self.velocity.validate(&format!("{what}.velocity"))?;
        self.animation.validate(&format!("{what}.animation"))?;
        if self.controllers.len() > MAX_CONTROLLERS_PER_ACTOR {
            return Err(corrupt(format!(
                "{what} has too many controllers ({})",
                self.controllers.len()
            )));
        }
        for (index, controller) in self.controllers.iter().enumerate() {
            controller.validate(&format!("{what}.controllers[{index}]"))?;
        }
        let mut tags = BTreeSet::new();
        for tag in &self.tags {
            validate_text(&format!("{what} tag"), tag, true)?;
            if !tags.insert(tag.as_str()) {
                return Err(corrupt(format!("{what} has duplicate tag {tag:?}")));
            }
        }
        Ok(())
    }
}

/// Saved AI engine state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveAiState {
    pub next_actor_id: u32,
    pub rng_state: u64,
    pub actors: Vec<LiveAiActor>,
}

impl LiveAiState {
    fn validate(&self) -> Result<(), SaveError> {
        if self.next_actor_id == 0 {
            return Err(corrupt("AI next_actor_id must be nonzero"));
        }
        if self.actors.len() > MAX_ACTORS {
            return Err(corrupt("AI actor list is unreasonably large"));
        }
        let mut actor_ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        for actor in &self.actors {
            actor.validate()?;
            if !actor_ids.insert(actor.id) {
                return Err(corrupt(format!("duplicate AI actor ID {}", actor.id)));
            }
            if !names.insert(actor.script_name.to_ascii_lowercase()) {
                return Err(corrupt(format!(
                    "duplicate AI actor name {:?}",
                    actor.script_name
                )));
            }
            if self.next_actor_id <= actor.id {
                return Err(corrupt(format!(
                    "AI next_actor_id {} is not above actor ID {}",
                    self.next_actor_id, actor.id
                )));
            }
        }
        for actor in &self.actors {
            if let Some(target) = actor.target {
                if !actor_ids.contains(&target) {
                    return Err(corrupt(format!(
                        "AI actor {:?} targets missing actor ID {}",
                        actor.script_name, target
                    )));
                }
            }
            for (index, controller) in actor.controllers.iter().enumerate() {
                let what = format!("AI actor {:?} controller {index}", actor.script_name);
                match &controller.kind {
                    LiveControllerKind::Engage {
                        target: LiveEngageTarget::Actor { actor: target, .. },
                        ..
                    } => {
                        if !actor_ids.contains(target) {
                            return Err(corrupt(format!(
                                "{what} targets missing actor ID {target}"
                            )));
                        }
                    }
                    LiveControllerKind::Follow { target, .. } => {
                        if !actor_ids.contains(target) {
                            return Err(corrupt(format!(
                                "{what} follows missing actor ID {target}"
                            )));
                        }
                    }
                    LiveControllerKind::Attack {
                        target: Some(target),
                        ..
                    } => {
                        if !actor_ids.contains(target) {
                            return Err(corrupt(format!(
                                "{what} attacks missing actor ID {target}"
                            )));
                        }
                    }
                    LiveControllerKind::LookAt {
                        target: LiveLookAtTarget::Actor { actor: target },
                        ..
                    } => {
                        if !actor_ids.contains(target) {
                            return Err(corrupt(format!(
                                "{what} looks at missing actor ID {target}"
                            )));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveAttackCommand {
    AttackDemo,
    AttackDemo2,
    StaticAttack,
    MeleeAttack,
    StaticMeleeAttack,
    MeleeAttackBlands,
    StaticMeleeAttackBlands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveCombatPhase {
    Active,
    Cooldown,
}

/// Saved attack slot state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCombatSlot {
    pub actor: u32,
    pub command: LiveAttackCommand,
    pub window_ms: f64,
    pub cooldown_ms: f64,
    pub phase: LiveCombatPhase,
    pub elapsed_ms: f64,
    pub window_remaining_ms: f64,
    pub cooldown_remaining_ms: f64,
}

impl LiveCombatSlot {
    fn validate(&self) -> Result<(), SaveError> {
        let what = format!("combat slot for actor {}", self.actor);
        validate_finite_f64(&format!("{what}.window_ms"), self.window_ms)?;
        if self.window_ms <= 0.0 {
            return Err(corrupt(format!("{what}.window_ms must be positive")));
        }
        for (name, value) in [
            ("cooldown_ms", self.cooldown_ms),
            ("elapsed_ms", self.elapsed_ms),
            ("window_remaining_ms", self.window_remaining_ms),
            ("cooldown_remaining_ms", self.cooldown_remaining_ms),
        ] {
            validate_finite_f64(&format!("{what}.{name}"), value)?;
            if value < 0.0 {
                return Err(corrupt(format!("{what}.{name} must be nonnegative")));
            }
        }
        Ok(())
    }
}

/// Saved combat runtime state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveCombatState {
    pub rng_state: u32,
    #[serde(default)]
    pub slots: Vec<LiveCombatSlot>,
}

impl LiveCombatState {
    fn validate(&self) -> Result<(), SaveError> {
        if self.slots.len() > MAX_COMBAT_SLOTS {
            return Err(corrupt("combat slot list is unreasonably large"));
        }
        let mut actors = BTreeSet::new();
        for slot in &self.slots {
            slot.validate()?;
            if !actors.insert(slot.actor) {
                return Err(corrupt(format!(
                    "duplicate combat slot for actor {}",
                    slot.actor
                )));
            }
        }
        Ok(())
    }
}

/// Saved suspended script cursor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LivePendingJob {
    pub script_file: String,
    pub block: String,
    pub cursor: ScriptCursor,
}

impl LivePendingJob {
    fn validate(&self) -> Result<(), SaveError> {
        validate_text("pending job script file", &self.script_file, false)?;
        validate_text("pending job block", &self.block, false)?;
        self.cursor.validate().map_err(corrupt)
    }
}

/// Saved pending script wait.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LivePendingWait {
    Speech,
    Choice,
    Character {
        char_id: String,
        timeout_ticks: Option<u64>,
    },
    Ticks {
        remaining: u64,
    },
    /// Clock wait stored as remaining milliseconds relative to the save tick.
    Clock {
        remaining_ms: u64,
    },
    Fade,
    Camera,
    DoorStill {
        door: String,
    },
}

impl LivePendingWait {
    fn validate(&self) -> Result<(), SaveError> {
        match self {
            Self::Character { char_id, .. } => {
                validate_text("pending wait character", char_id, false)
            }
            Self::DoorStill { door } => validate_text("pending wait door", door, false),
            _ => Ok(()),
        }
    }
}

/// Saved session script control flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveScriptState {
    pub global_setup_done: bool,
    pub script_paused: bool,
    pub script_logon: bool,
    pub script_abort: bool,
    pub messages_enabled: bool,
}

/// Saved script bookkeeping not stored in `s_script.sav`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveScriptMetaState {
    #[serde(default)]
    pub mcap_overrides: BTreeMap<String, McapOverride>,
    #[serde(default)]
    pub profile_flags: BTreeMap<String, bool>,
}

impl LiveScriptMetaState {
    fn validate(&self) -> Result<(), SaveError> {
        for (key, value) in &self.mcap_overrides {
            validate_text("mcap override key", key, false)?;
            validate_text("mcap override character", &value.character, false)?;
            validate_text("mcap override animation", &value.animation, false)?;
            validate_text("mcap override mode", &value.mode, false)?;
        }
        for key in self.profile_flags.keys() {
            validate_text("profile flag key", key, false)?;
        }
        Ok(())
    }
}

/// Complete live-state sidecar document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveState {
    /// Schema version, currently [`LIVE_STATE_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Player model chosen by `SetPCModel`, when any.
    #[serde(default)]
    pub player_model: Option<String>,
    /// Character entries in deterministic character-id order on write.
    pub characters: Vec<LiveCharacterState>,
    /// Global level-up point counter.
    #[serde(default)]
    pub skill_points: u32,
    /// Next entity character ID allocator value.
    #[serde(default)]
    pub next_character_id: Option<u32>,
    /// Live AI actors, controllers, RNG, and ID allocator.
    #[serde(default)]
    pub ai: Option<LiveAiState>,
    /// Live combat attack slots and combat RNG.
    #[serde(default)]
    pub combat: Option<LiveCombatState>,
    /// Suspended script job with its resumable cursor.
    #[serde(default)]
    pub pending_job: Option<LivePendingJob>,
    /// Current script wait.
    #[serde(default)]
    pub pending_wait: Option<LivePendingWait>,
    /// Script control flags (`Logon`/`Pause`/`Abort`/messages/global setup).
    #[serde(default)]
    pub script_state: Option<LiveScriptState>,
    /// Script bookkeeping not represented in `s_script.sav`.
    #[serde(default)]
    pub script_meta: Option<LiveScriptMetaState>,
    /// Session presentation, camera, fade, weather, and control state.
    #[serde(default)]
    pub presentation: Option<PresentationState>,
    /// World interaction mutations omitted when empty so existing sidecars
    /// keep their exact JSON layout.
    #[serde(default, skip_serializing_if = "LiveWorldState::is_empty")]
    pub world: LiveWorldState,
    /// Per-character learned spells, attuned schools, and Seculorum state.
    /// Keyed by character name (case-insensitively unique); omitted when empty
    /// so older sidecars keep their exact JSON layout.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub magic: BTreeMap<String, SpellbookState>,
}

impl LiveState {
    /// Build a legacy-shaped live-state document with only positions,
    /// profiles, and the player model.
    pub fn new(player_model: Option<String>, characters: Vec<LiveCharacterState>) -> Self {
        Self {
            schema_version: LIVE_STATE_SCHEMA_VERSION,
            player_model,
            characters,
            skill_points: 0,
            next_character_id: None,
            ai: None,
            combat: None,
            pending_job: None,
            pending_wait: None,
            script_state: None,
            script_meta: None,
            presentation: None,
            world: LiveWorldState::default(),
            magic: BTreeMap::new(),
        }
    }

    /// Validate schema version, field bounds, finite float values, unique
    /// case-insensitive character names, AI references, and script cursor
    /// bounds.
    pub fn validate(&self) -> Result<(), SaveError> {
        if self.schema_version != LIVE_STATE_LEGACY_SCHEMA_VERSION
            && self.schema_version != LIVE_STATE_SCHEMA_VERSION
        {
            return Err(SaveError::UnsupportedVersion {
                file: LIVE_STATE_FILE_NAME,
                found: self.schema_version,
                expected: LIVE_STATE_SCHEMA_VERSION,
            });
        }
        if let Some(model) = &self.player_model {
            validate_text("player model", model, true)?;
        }
        self.world.validate()?;
        let mut seen = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut max_id = 0u32;
        for entry in &self.characters {
            entry.validate()?;
            let key = entry.name.to_ascii_lowercase();
            if !seen.insert(key) {
                return Err(corrupt(format!(
                    "duplicate character {:?} in live-state sidecar",
                    entry.name
                )));
            }
            if let Some(id) = entry.id {
                if !ids.insert(id) {
                    return Err(corrupt(format!(
                        "duplicate character ID {id} in live-state sidecar"
                    )));
                }
                max_id = max_id.max(id);
            }
        }
        if let Some(next) = self.next_character_id {
            if next == 0 || next <= max_id {
                return Err(corrupt(format!(
                    "next_character_id {next} is not above the saved character IDs"
                )));
            }
        }
        if let Some(ai) = &self.ai {
            ai.validate()?;
        }
        if let Some(combat) = &self.combat {
            combat.validate()?;
        }
        if let Some(job) = &self.pending_job {
            job.validate()?;
        }
        if let Some(wait) = &self.pending_wait {
            wait.validate()?;
        }
        if let Some(meta) = &self.script_meta {
            meta.validate()?;
        }
        if self.magic.len() > MAX_ACTORS {
            return Err(corrupt("magic state map is unreasonably large"));
        }
        let character_keys: BTreeSet<String> = self
            .characters
            .iter()
            .map(|entry| entry.name.to_ascii_lowercase())
            .collect();
        let mut magic_keys = BTreeSet::new();
        for (name, book) in &self.magic {
            validate_text("magic character name", name, false)?;
            let key = name.to_ascii_lowercase();
            if !magic_keys.insert(key.clone()) {
                return Err(corrupt(format!(
                    "duplicate magic state character {name:?} in live-state sidecar"
                )));
            }
            if !character_keys.contains(&key) {
                return Err(corrupt(format!(
                    "magic state character {name:?} is not present in s_main.sav"
                )));
            }
            validate_spellbook_state(name, book)?;
        }
        Ok(())
    }

    /// Serialize deterministic pretty JSON with a trailing newline.
    pub fn to_json(&self) -> Result<Vec<u8>, SaveError> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self).map_err(|error| SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("serialize live-state sidecar: {error}"),
        })?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Parse and validate live-state sidecar JSON bytes.
    pub fn from_json(bytes: &[u8]) -> Result<Self, SaveError> {
        let state: Self = serde_json::from_slice(bytes).map_err(|error| SaveError::Corrupt {
            file: LIVE_STATE_FILE_NAME,
            offset: 0,
            message: format!("parse live-state sidecar: {error}"),
        })?;
        state.validate()?;
        Ok(state)
    }

    /// Look up one character entry by case-insensitive script id.
    pub fn character(&self, name: &str) -> Option<&LiveCharacterState> {
        self.characters
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
    }
}

fn validate_spellbook_state(name: &str, book: &SpellbookState) -> Result<(), SaveError> {
    if book.attuned_schools.len() > SpellSchool::ALL.len() {
        return Err(corrupt(format!(
            "character {name:?} has too many attuned spell schools"
        )));
    }
    if book.learned_spells.len() > 10_000 {
        return Err(corrupt(format!(
            "character {name:?} has too many learned spells"
        )));
    }
    if book.learned_spells.iter().any(|id| *id < 0) {
        return Err(corrupt(format!(
            "character {name:?} has a negative learned spell action ID"
        )));
    }
    let bound = i32::from(MAX_SECULORUM_BIAS);
    for (element, value) in [
        ("fire", book.seculorum.fire),
        ("earth", book.seculorum.earth),
        ("air", book.seculorum.air),
        ("water", book.seculorum.water),
        ("spirit", book.seculorum.spirit),
    ] {
        if i32::from(value).abs() > bound {
            return Err(corrupt(format!(
                "character {name:?} Seculorum {element} value {value} is out of bounds"
            )));
        }
    }
    if !book.seculorum.is_balanced() {
        return Err(corrupt(format!(
            "character {name:?} Seculorum is not zero-sum balanced"
        )));
    }
    Ok(())
}

/// Path to `s_live.json` in one slot directory.
pub fn live_state_path(slot_dir: &Path) -> PathBuf {
    slot_dir.join(LIVE_STATE_FILE_NAME)
}

/// Read and validate `s_live.json` when present.
pub fn read_live_state_if_present(slot_dir: &Path) -> Result<Option<LiveState>, SaveError> {
    let path = live_state_path(slot_dir);
    match fs::read(&path) {
        Ok(bytes) => Ok(Some(LiveState::from_json(&bytes)?)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SaveError::Io {
            path,
            message: error.to_string(),
        }),
    }
}

/// Serialize and atomically write `s_live.json` with the supplied options.
pub fn write_live_state_file(
    slot_dir: &Path,
    state: &LiveState,
    options: &WriteOptions,
) -> Result<(), SaveError> {
    let bytes = state.to_json()?;
    super::hardening::write_file_with_options(&live_state_path(slot_dir), &bytes, options)
}

/// Remove `s_live.json` when it exists so a slot saved back to reconstructed
/// baseline state does not keep a stale sidecar.
pub fn remove_live_state_if_present(slot_dir: &Path) -> Result<(), SaveError> {
    let path = live_state_path(slot_dir);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(SaveError::Io {
            path,
            message: error.to_string(),
        }),
    }
}
