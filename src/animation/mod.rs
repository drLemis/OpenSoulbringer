//! Deterministic actor animation runtime and pose state (Phase 8 P8.1.1).
//!
//! The runtime owns per-character clip playback: the current clip name/kind,
//! frame index, frame clock, loop/one-shot state, movement/facing inputs, and
//! scripted capture/combat override timers. It is intentionally independent of
//! the renderer: `#60` consumes [`AnimationSnapshot`] / [`ActorAnimationSnapshot`]
//! and can resolve sprite profiles from the exposed model name, clip kind,
//! frame index, and facing sector.
//!
//! Timing uses whole milliseconds driven by the session tick (`100 ms` per
//! tick). No wall-clock time or random source is used, so playback is fully
//! deterministic for a fixed action/tick sequence. Animation state is kept on
//! [`crate::session::GameSession`] outside `GameSnapshot` so existing replay
//! checkpoints and persistent snapshot hashes stay byte-for-byte stable.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::TAU;

use crate::ai::ActorId;
use crate::entity::CharacterId;

/// Animation milliseconds per session simulation tick.
pub const SESSION_TICK_MS: u32 = 100;
/// How long a locomotion clip stays active after the last observed movement.
pub const MOVEMENT_LINGER_MS: u32 = 300;
/// Default frame duration for most clips.
pub const DEFAULT_FRAME_DURATION_MS: u32 = 100;

/// Semantic animation clip category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnimationClipKind {
    Idle,
    Walk,
    Run,
    Attack,
    Hurt,
    Death,
    Capture,
}

impl AnimationClipKind {
    /// Stable lowercase label used in snapshots and tests.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Run => "run",
            Self::Attack => "attack",
            Self::Hurt => "hurt",
            Self::Death => "death",
            Self::Capture => "capture",
        }
    }

    /// Default clip name for built-in clips.
    pub const fn default_name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Run => "run",
            Self::Attack => "attack",
            Self::Hurt => "hurt",
            Self::Death => "death",
            Self::Capture => "capture",
        }
    }
}

/// Loop versus one-shot playback mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AnimationPlayback {
    /// Repeat the clip indefinitely.
    #[default]
    Loop,
    /// Play once and hold the final frame when complete.
    OneShot,
}

impl AnimationPlayback {
    pub const fn is_looping(self) -> bool {
        matches!(self, Self::Loop)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Loop => "loop",
            Self::OneShot => "one_shot",
        }
    }
}

/// One playable animation clip descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationClip {
    pub kind: AnimationClipKind,
    pub name: String,
    pub frame_count: u32,
    pub frame_duration_ms: u32,
    pub playback: AnimationPlayback,
}

impl AnimationClip {
    /// Construct a normalized clip (at least one frame and 1 ms per frame).
    pub fn new(
        kind: AnimationClipKind,
        name: impl Into<String>,
        frame_count: u32,
        frame_duration_ms: u32,
        playback: AnimationPlayback,
    ) -> Self {
        Self {
            kind,
            name: name.into(),
            frame_count: frame_count.max(1),
            frame_duration_ms: frame_duration_ms.max(1),
            playback,
        }
    }

    /// Default clip for a built-in semantic kind.
    pub fn default_for(kind: AnimationClipKind) -> Self {
        match kind {
            AnimationClipKind::Idle => Self::new(kind, "idle", 4, 250, AnimationPlayback::Loop),
            AnimationClipKind::Walk => Self::new(
                kind,
                "walk",
                6,
                DEFAULT_FRAME_DURATION_MS,
                AnimationPlayback::Loop,
            ),
            AnimationClipKind::Run => Self::new(kind, "run", 6, 80, AnimationPlayback::Loop),
            AnimationClipKind::Attack => Self::new(
                kind,
                "attack",
                4,
                DEFAULT_FRAME_DURATION_MS,
                AnimationPlayback::OneShot,
            ),
            AnimationClipKind::Hurt => Self::new(
                kind,
                "hurt",
                2,
                DEFAULT_FRAME_DURATION_MS,
                AnimationPlayback::OneShot,
            ),
            AnimationClipKind::Death => {
                Self::new(kind, "death", 5, 150, AnimationPlayback::OneShot)
            }
            AnimationClipKind::Capture => Self::new(
                kind,
                "capture",
                4,
                DEFAULT_FRAME_DURATION_MS,
                AnimationPlayback::OneShot,
            ),
        }
    }

    /// Scripted capture clip: frame count follows the capture duration in
    /// session ticks, bounded so malformed script durations cannot allocate
    /// huge frame counters.
    pub fn for_capture(name: impl Into<String>, total_ms: u32) -> Self {
        let frames = total_ms.div_ceil(SESSION_TICK_MS).clamp(1, 64);
        Self::new(
            AnimationClipKind::Capture,
            name,
            frames,
            DEFAULT_FRAME_DURATION_MS,
            AnimationPlayback::OneShot,
        )
    }

    /// Total playback duration in milliseconds.
    pub fn duration_ms(&self) -> u32 {
        self.frame_count.saturating_mul(self.frame_duration_ms)
    }
}

/// `SetMCap` animation override recorded for one character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationMcapOverride {
    pub animation: String,
    pub value: i32,
    pub mode: String,
}

/// Per-character inputs sampled from the session world/AI/combat state.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorAnimationInput {
    pub character_id: CharacterId,
    pub actor_id: Option<ActorId>,
    pub name: String,
    /// Resolved profile/model name for this character (or `None` when empty).
    pub model: Option<String>,
    /// Raw world position in entity units.
    pub position: (i32, i32),
    pub facing: f32,
    /// Hint that the actor is moving this tick (velocity/controller driven).
    pub moving: bool,
    pub running: bool,
    pub alive: bool,
    /// True while an AI/combat attack controller is active.
    pub attacking: bool,
    /// AI `actor+0x120` hurt/death request flag.
    pub hurt_requested: bool,
    /// AI `actor+0x124` hurt/death code when `hurt_requested`.
    pub hurt_code: Option<u8>,
}

/// Decoded action/capture animation selection supplied by the combat action
/// profile. The clip uses the action capture name (or a weapon action frame
/// label) and the per-action frame count so different actions expose distinct
/// animation state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionAttackAnimation {
    pub clip_name: String,
    pub capture_pose: Option<String>,
    pub frame_count: u32,
    pub frame_duration_ms: u32,
    pub windup_frames: u32,
    pub active_frames: u32,
    pub recovery_frames: u32,
    pub active_start_frame: u32,
    pub active_end_frame: u32,
    pub selection_frame: u16,
}

impl ActionAttackAnimation {
    pub fn duration_ms(&self) -> u32 {
        self.frame_count
            .max(1)
            .saturating_mul(self.frame_duration_ms.max(1))
    }
}

/// Scripted capture in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ScriptedCapture {
    animation: String,
    remaining_ms: u32,
    total_ms: u32,
}

/// Per-actor deterministic animation state.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorAnimationState {
    pub character_id: CharacterId,
    pub actor_id: Option<ActorId>,
    pub name: String,
    pub model: Option<String>,
    /// Current clip descriptor (name, kind, frames, duration, playback).
    pub clip: AnimationClip,
    /// Decoded action clip selected by a combat action profile while
    /// `attack_remaining_ms` is running.
    pub attack_clip: Option<AnimationClip>,
    /// Current zero-based frame index inside `clip`.
    pub frame_index: u32,
    /// Milliseconds elapsed inside the current frame.
    pub frame_clock_ms: u32,
    /// True when a one-shot clip has reached its final frame.
    pub completed: bool,
    /// Facing angle input in radians, normalized for sector calculation.
    pub facing: f32,
    /// Eight-way facing sector (`0` = +X/east, increasing counter-clockwise).
    pub facing_sector: u8,
    /// Current scripted capture pose name, when a capture is active.
    pub pose: Option<String>,
    /// True while the locomotion input is walk/run.
    pub moving: bool,
    /// Remaining scripted capture duration in milliseconds.
    pub capture_remaining_ms: Option<u32>,
    /// Remaining attack one-shot duration in milliseconds.
    pub attack_remaining_ms: Option<u32>,
    /// Remaining hurt one-shot duration in milliseconds.
    pub hurt_remaining_ms: Option<u32>,
    /// Last hurt/death animation code.
    pub hurt_code: Option<u8>,
    /// Last `SetMCap` override for this character.
    pub mcap_override: Option<AnimationMcapOverride>,
    /// True while the character is dead (death clip holds its final frame).
    pub dead: bool,
    last_position: Option<(i32, i32)>,
    moving_linger_ms: u32,
    running: bool,
    was_attacking: bool,
    was_hurt_requested: bool,
    scripted_capture: Option<ScriptedCapture>,
}

impl ActorAnimationState {
    fn new(input: &ActorAnimationInput) -> Self {
        let facing = normalize_facing(input.facing);
        let mut state = Self {
            character_id: input.character_id,
            actor_id: input.actor_id,
            name: input.name.clone(),
            model: input.model.clone(),
            clip: AnimationClip::default_for(AnimationClipKind::Idle),
            attack_clip: None,
            frame_index: 0,
            frame_clock_ms: 0,
            completed: false,
            facing,
            facing_sector: facing_sector(facing),
            pose: None,
            moving: false,
            capture_remaining_ms: None,
            attack_remaining_ms: None,
            hurt_remaining_ms: None,
            hurt_code: None,
            mcap_override: None,
            dead: !input.alive,
            last_position: None,
            moving_linger_ms: 0,
            running: input.running,
            was_attacking: input.attacking,
            was_hurt_requested: input.hurt_requested,
            scripted_capture: None,
        };
        if state.dead {
            state.hurt_code = input.hurt_code;
        }
        state.refresh();
        state
    }

    /// Current playback mode.
    pub fn playback(&self) -> AnimationPlayback {
        self.clip.playback
    }

    /// True when the current clip loops.
    pub fn is_looping(&self) -> bool {
        self.clip.playback.is_looping()
    }

    /// Total duration of the current clip in milliseconds.
    pub fn clip_duration_ms(&self) -> u32 {
        self.clip.duration_ms()
    }

    fn apply_input(&mut self, input: &ActorAnimationInput, player_model: Option<&str>) {
        self.character_id = input.character_id;
        self.actor_id = input.actor_id;
        self.name = input.name.clone();
        let is_player = input.name.eq_ignore_ascii_case("P");
        self.model = if is_player && player_model.is_some_and(|value| !value.trim().is_empty()) {
            player_model.map(str::to_owned)
        } else {
            input.model.clone()
        };
        let facing = normalize_facing(input.facing);
        self.facing = facing;
        self.facing_sector = facing_sector(facing);

        let moved = self
            .last_position
            .is_some_and(|last| last != input.position);
        self.last_position = Some(input.position);
        if moved || input.moving {
            self.moving_linger_ms = MOVEMENT_LINGER_MS;
        }
        self.running = input.running;

        if !input.alive {
            if !self.dead {
                self.begin_death(input.hurt_code);
            } else if let Some(code) = input.hurt_code {
                if self.hurt_code != Some(code) {
                    self.hurt_code = Some(code);
                }
            }
        } else if self.dead {
            self.revive();
        } else if input.hurt_requested && !self.was_hurt_requested {
            self.begin_hurt(input.hurt_code);
        }

        if input.attacking
            && !self.was_attacking
            && !self.dead
            && self.attack_remaining_ms.is_none()
        {
            self.begin_attack();
        }
        self.was_attacking = input.attacking;
        self.was_hurt_requested = input.hurt_requested;
        self.refresh();
    }

    fn refresh(&mut self) {
        let desired = self.desired_clip();
        let changed = desired != self.clip;
        if changed {
            self.clip = desired;
            self.frame_index = 0;
            self.frame_clock_ms = 0;
            self.completed = false;
            if let Some(mcap) = &self.mcap_override {
                if mcap.animation.eq_ignore_ascii_case(&self.clip.name) && mcap.value >= 0 {
                    self.frame_index = (mcap.value as u32) % self.clip.frame_count.max(1);
                }
            }
        }
        self.moving = !self.dead
            && self.scripted_capture.is_none()
            && self.moving_linger_ms > 0
            && matches!(
                self.clip.kind,
                AnimationClipKind::Walk | AnimationClipKind::Run
            );
        self.capture_remaining_ms = self.scripted_capture.as_ref().map(|c| c.remaining_ms);
    }

    fn desired_clip(&self) -> AnimationClip {
        if self.dead {
            return AnimationClip::default_for(AnimationClipKind::Death);
        }
        if let Some(capture) = &self.scripted_capture {
            return AnimationClip::for_capture(capture.animation.clone(), capture.total_ms);
        }
        if self.hurt_remaining_ms.unwrap_or(0) > 0 {
            return AnimationClip::default_for(AnimationClipKind::Hurt);
        }
        if self.attack_remaining_ms.unwrap_or(0) > 0 {
            if let Some(clip) = &self.attack_clip {
                return clip.clone();
            }
            return AnimationClip::default_for(AnimationClipKind::Attack);
        }
        if self.moving_linger_ms > 0 {
            return AnimationClip::default_for(if self.running {
                AnimationClipKind::Run
            } else {
                AnimationClipKind::Walk
            });
        }
        AnimationClip::default_for(AnimationClipKind::Idle)
    }

    fn begin_capture(&mut self, animation: &str, duration_ms: u32) {
        let total_ms = duration_ms.max(SESSION_TICK_MS);
        self.scripted_capture = Some(ScriptedCapture {
            animation: animation.to_owned(),
            remaining_ms: total_ms,
            total_ms,
        });
        self.pose = Some(animation.to_owned());
        self.hurt_remaining_ms = None;
        self.attack_remaining_ms = None;
        self.moving_linger_ms = 0;
        self.frame_index = 0;
        self.frame_clock_ms = 0;
        self.completed = false;
        self.refresh();
    }

    fn begin_attack(&mut self) {
        let attack = AnimationClip::default_for(AnimationClipKind::Attack);
        self.attack_clip = None;
        self.attack_remaining_ms = Some(attack.duration_ms());
        self.frame_index = 0;
        self.frame_clock_ms = 0;
        self.completed = false;
        self.refresh();
    }

    fn begin_action_attack(&mut self, animation: &ActionAttackAnimation) {
        let attack = AnimationClip::new(
            AnimationClipKind::Attack,
            animation.clip_name.clone(),
            animation.frame_count.max(1),
            animation.frame_duration_ms.max(1),
            AnimationPlayback::OneShot,
        );
        self.attack_remaining_ms = Some(attack.duration_ms());
        self.attack_clip = Some(attack);
        if animation.capture_pose.is_some() {
            self.pose = animation.capture_pose.clone();
        }
        self.frame_index = 0;
        self.frame_clock_ms = 0;
        self.completed = false;
        self.refresh();
    }

    fn begin_hurt(&mut self, code: Option<u8>) {
        let hurt = AnimationClip::default_for(AnimationClipKind::Hurt);
        self.hurt_remaining_ms = Some(hurt.duration_ms());
        self.hurt_code = Some(code.unwrap_or(0));
        self.attack_remaining_ms = None;
        self.attack_clip = None;
        self.frame_index = 0;
        self.frame_clock_ms = 0;
        self.completed = false;
        self.refresh();
    }

    fn begin_death(&mut self, code: Option<u8>) {
        self.dead = true;
        if code.is_some() {
            self.hurt_code = code;
        }
        self.scripted_capture = None;
        self.pose = None;
        self.capture_remaining_ms = None;
        self.attack_remaining_ms = None;
        self.attack_clip = None;
        self.hurt_remaining_ms = None;
        self.moving_linger_ms = 0;
        self.frame_index = 0;
        self.frame_clock_ms = 0;
        self.completed = false;
        self.refresh();
    }

    fn revive(&mut self) {
        self.dead = false;
        self.hurt_code = None;
        self.scripted_capture = None;
        self.pose = None;
        self.capture_remaining_ms = None;
        self.attack_remaining_ms = None;
        self.attack_clip = None;
        self.hurt_remaining_ms = None;
        self.completed = false;
        self.frame_index = 0;
        self.frame_clock_ms = 0;
        self.refresh();
    }

    fn advance(&mut self, dt_ms: u32) {
        if dt_ms == 0 {
            return;
        }
        self.moving_linger_ms = self.moving_linger_ms.saturating_sub(dt_ms);
        if let Some(remaining) = self.attack_remaining_ms {
            let next = remaining.saturating_sub(dt_ms);
            self.attack_remaining_ms = (next > 0).then_some(next);
            if self.attack_remaining_ms.is_none() {
                self.attack_clip = None;
                if self.pose.is_some() && self.scripted_capture.is_none() {
                    self.pose = None;
                }
            }
        }
        if let Some(remaining) = self.hurt_remaining_ms {
            let next = remaining.saturating_sub(dt_ms);
            self.hurt_remaining_ms = (next > 0).then_some(next);
        }
        if let Some(capture) = self.scripted_capture.as_mut() {
            capture.remaining_ms = capture.remaining_ms.saturating_sub(dt_ms);
        }
        if self
            .scripted_capture
            .as_ref()
            .is_some_and(|capture| capture.remaining_ms == 0)
        {
            self.scripted_capture = None;
            self.pose = None;
        }
        self.refresh();
        self.advance_frame(dt_ms);
    }

    fn advance_frame(&mut self, dt_ms: u32) {
        let frame_duration = self.clip.frame_duration_ms.max(1);
        let frame_count = self.clip.frame_count.max(1);
        match self.clip.playback {
            AnimationPlayback::Loop => {
                self.frame_clock_ms = self.frame_clock_ms.saturating_add(dt_ms);
                if self.frame_clock_ms >= frame_duration {
                    let steps = self.frame_clock_ms / frame_duration;
                    self.frame_clock_ms %= frame_duration;
                    self.frame_index = (self.frame_index + steps) % frame_count;
                }
                self.completed = false;
            }
            AnimationPlayback::OneShot => {
                if self.completed {
                    self.frame_index = frame_count - 1;
                    self.frame_clock_ms = frame_duration;
                    return;
                }
                self.frame_clock_ms = self.frame_clock_ms.saturating_add(dt_ms);
                while self.frame_clock_ms >= frame_duration {
                    self.frame_clock_ms -= frame_duration;
                    if self.frame_index + 1 >= frame_count {
                        self.frame_index = frame_count - 1;
                        self.frame_clock_ms = frame_duration;
                        self.completed = true;
                        break;
                    }
                    self.frame_index += 1;
                }
            }
        }
    }
}

/// Read-only per-actor animation snapshot consumed by the renderer (`#60`) and
/// parity tests.
#[derive(Debug, Clone, PartialEq)]
pub struct ActorAnimationSnapshot {
    pub character_id: CharacterId,
    pub actor_id: Option<ActorId>,
    pub name: String,
    pub model: Option<String>,
    pub clip: String,
    pub kind: AnimationClipKind,
    pub frame_index: u32,
    pub frame_count: u32,
    pub frame_clock_ms: u32,
    pub frame_duration_ms: u32,
    pub playback: AnimationPlayback,
    pub looping: bool,
    pub completed: bool,
    pub facing: f32,
    pub facing_sector: u8,
    pub pose: Option<String>,
    pub moving: bool,
    pub dead: bool,
    pub hurt_code: Option<u8>,
    pub capture_remaining_ms: Option<u32>,
    pub mcap_override: Option<AnimationMcapOverride>,
}

impl From<&ActorAnimationState> for ActorAnimationSnapshot {
    fn from(state: &ActorAnimationState) -> Self {
        Self {
            character_id: state.character_id,
            actor_id: state.actor_id,
            name: state.name.clone(),
            model: state.model.clone(),
            clip: state.clip.name.clone(),
            kind: state.clip.kind,
            frame_index: state.frame_index,
            frame_count: state.clip.frame_count,
            frame_clock_ms: state.frame_clock_ms,
            frame_duration_ms: state.clip.frame_duration_ms,
            playback: state.clip.playback,
            looping: state.clip.playback.is_looping(),
            completed: state.completed,
            facing: state.facing,
            facing_sector: state.facing_sector,
            pose: state.pose.clone(),
            moving: state.moving,
            dead: state.dead,
            hurt_code: state.hurt_code,
            capture_remaining_ms: state.capture_remaining_ms,
            mcap_override: state.mcap_override.clone(),
        }
    }
}

/// Read-only snapshot of the whole animation runtime.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnimationSnapshot {
    pub player_model: Option<String>,
    /// Actors in ascending character ID order.
    pub actors: Vec<ActorAnimationSnapshot>,
}

impl AnimationSnapshot {
    pub fn actor(&self, character_id: CharacterId) -> Option<&ActorAnimationSnapshot> {
        self.actors
            .iter()
            .find(|actor| actor.character_id == character_id)
    }

    pub fn actor_by_name(&self, name: &str) -> Option<&ActorAnimationSnapshot> {
        self.actors
            .iter()
            .find(|actor| actor.name.eq_ignore_ascii_case(name))
    }
}

/// Deterministic animation runtime owned by the session.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AnimationRuntime {
    actors: BTreeMap<CharacterId, ActorAnimationState>,
    pending_captures: BTreeMap<String, (String, u32)>,
    pending_mcaps: BTreeMap<String, AnimationMcapOverride>,
    pending_action_attacks: BTreeMap<CharacterId, ActionAttackAnimation>,
    player_model: Option<String>,
}

impl AnimationRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remove all per-actor state and pending scripted requests.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn player_model(&self) -> Option<&str> {
        self.player_model.as_deref()
    }

    pub fn len(&self) -> usize {
        self.actors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.actors.is_empty()
    }

    /// Read-only state for one character.
    pub fn state(&self, character_id: CharacterId) -> Option<&ActorAnimationState> {
        self.actors.get(&character_id)
    }

    /// Read-only state by case-insensitive script name.
    pub fn state_by_name(&self, name: &str) -> Option<&ActorAnimationState> {
        self.actors
            .values()
            .find(|state| state.name.eq_ignore_ascii_case(name))
    }

    /// All actor states in deterministic ascending character-ID order.
    pub fn states(&self) -> impl Iterator<Item = &ActorAnimationState> {
        self.actors.values()
    }

    /// Snapshot for renderers, tests, and diagnostics.
    pub fn snapshot(&self) -> AnimationSnapshot {
        AnimationSnapshot {
            player_model: self.player_model.clone(),
            actors: self
                .actors
                .values()
                .map(ActorAnimationSnapshot::from)
                .collect(),
        }
    }

    pub fn actor_snapshot(&self, character_id: CharacterId) -> Option<ActorAnimationSnapshot> {
        self.actors
            .get(&character_id)
            .map(ActorAnimationSnapshot::from)
    }

    pub fn actor_snapshot_by_name(&self, name: &str) -> Option<ActorAnimationSnapshot> {
        self.state_by_name(name).map(ActorAnimationSnapshot::from)
    }

    /// Record `SetPCModel` / loaded player model override.
    pub fn set_player_model(&mut self, model: Option<&str>) {
        self.player_model = model
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if let Some(player) = self
            .actors
            .values_mut()
            .find(|state| state.name.eq_ignore_ascii_case("P"))
        {
            player.model = self.player_model.clone();
        }
    }

    /// Cancel every active or queued scripted capture (cutscene skip cleanup).
    pub fn cancel_captures(&mut self) {
        self.pending_captures.clear();
        for state in self.actors.values_mut() {
            if state.scripted_capture.take().is_some() {
                state.pose = None;
                state.capture_remaining_ms = None;
                state.refresh();
            }
        }
    }

    /// Finish one scripted capture immediately (cutscene fast-forward).
    pub fn finish_capture(&mut self, name: &str) {
        let key = name.to_ascii_lowercase();
        self.pending_captures.remove(&key);
        if let Some(state) = self
            .actors
            .values_mut()
            .find(|state| state.name.eq_ignore_ascii_case(name))
        {
            if state.scripted_capture.take().is_some() {
                state.pose = None;
                state.capture_remaining_ms = None;
                state.refresh();
            }
        }
    }

    /// Start a scripted `Capture` / `TDCapture` / `TCapture` animation
    /// (`duration_ticks` follows the session capture timer unit of 100 ms).
    pub fn start_capture(&mut self, name: &str, animation: &str, duration_ticks: u32) {
        let key = name.to_ascii_lowercase();
        let duration_ms = duration_ticks.max(1).saturating_mul(SESSION_TICK_MS);
        if let Some(state) = self
            .actors
            .values_mut()
            .find(|state| state.name.eq_ignore_ascii_case(name))
        {
            state.begin_capture(animation, duration_ms);
        } else {
            self.pending_captures
                .insert(key, (animation.to_owned(), duration_ticks.max(1)));
        }
    }

    /// Record a `SetMCap` override for a character.
    pub fn set_mcap(&mut self, name: &str, animation: &str, value: i32, mode: &str) {
        let binding = AnimationMcapOverride {
            animation: animation.to_owned(),
            value,
            mode: mode.to_owned(),
        };
        if let Some(state) = self
            .actors
            .values_mut()
            .find(|state| state.name.eq_ignore_ascii_case(name))
        {
            if state.clip.name.eq_ignore_ascii_case(animation) && value >= 0 {
                state.frame_index = (value as u32) % state.clip.frame_count.max(1);
            }
            state.mcap_override = Some(binding);
        } else {
            self.pending_mcaps
                .insert(name.to_ascii_lowercase(), binding);
        }
    }

    /// Trigger the attack clip for a character (from combat/AI attack events).
    pub fn trigger_attack(&mut self, character_id: CharacterId) {
        if let Some(state) = self.actors.get_mut(&character_id) {
            if !state.dead {
                state.begin_attack();
            }
        }
    }

    /// Trigger a decoded action attack clip for a character. Requests for an
    /// actor not yet synced into the runtime are stored and applied on the next
    /// [`AnimationRuntime::sync`].
    pub fn trigger_action_attack(
        &mut self,
        character_id: CharacterId,
        animation: &ActionAttackAnimation,
    ) {
        if let Some(state) = self.actors.get_mut(&character_id) {
            if !state.dead {
                state.begin_action_attack(animation);
            }
        } else {
            self.pending_action_attacks
                .insert(character_id, animation.clone());
        }
    }

    /// Trigger the hurt clip for a character (non-lethal damage event).
    pub fn trigger_hurt(&mut self, character_id: CharacterId, code: Option<u8>) {
        if let Some(state) = self.actors.get_mut(&character_id) {
            if !state.dead {
                state.begin_hurt(code);
            }
        }
    }

    /// Trigger the death clip for a character.
    pub fn trigger_death(&mut self, character_id: CharacterId, code: Option<u8>) {
        if let Some(state) = self.actors.get_mut(&character_id) {
            state.begin_death(code);
        }
    }

    /// Clear death state after a player respawn.
    pub fn clear_death(&mut self, character_id: CharacterId) {
        if let Some(state) = self.actors.get_mut(&character_id) {
            if state.dead {
                state.revive();
            }
        }
    }

    /// Synchronize per-actor state with the current session world snapshot.
    ///
    /// Removes actors no longer present, creates newly visible actors, updates
    /// facing/movement/model inputs, applies pending scripted requests, and
    /// recomputes clip selection. It does not advance frame clocks; call
    /// [`AnimationRuntime::advance`] once per session tick.
    pub fn sync(&mut self, inputs: &[ActorAnimationInput], player_model: Option<&str>) {
        self.set_player_model(player_model);
        let model = self.player_model.clone();

        let present: BTreeSet<CharacterId> =
            inputs.iter().map(|input| input.character_id).collect();
        self.actors.retain(|id, _| present.contains(id));
        self.pending_action_attacks
            .retain(|id, _| present.contains(id));

        for input in inputs {
            let state = self
                .actors
                .entry(input.character_id)
                .or_insert_with(|| ActorAnimationState::new(input));
            state.apply_input(input, model.as_deref());
            let key = input.name.to_ascii_lowercase();
            if let Some(animation) = self.pending_action_attacks.remove(&input.character_id) {
                if !state.dead {
                    state.begin_action_attack(&animation);
                }
            }
            if let Some((animation, duration_ticks)) = self.pending_captures.remove(&key) {
                state.begin_capture(
                    &animation,
                    duration_ticks.max(1).saturating_mul(SESSION_TICK_MS),
                );
            }
            if let Some(mcap) = self.pending_mcaps.remove(&key) {
                if state.clip.name.eq_ignore_ascii_case(&mcap.animation) && mcap.value >= 0 {
                    state.frame_index = (mcap.value as u32) % state.clip.frame_count.max(1);
                }
                state.mcap_override = Some(mcap);
            }
        }
    }

    /// Advance all clip clocks and override timers by `dt_ms`.
    pub fn advance(&mut self, dt_ms: u32) {
        if dt_ms == 0 {
            return;
        }
        for state in self.actors.values_mut() {
            state.advance(dt_ms);
        }
    }
}

fn normalize_facing(facing: f32) -> f32 {
    if facing.is_finite() { facing } else { 0.0 }
}

/// Eight-way facing sector for `facing` (radians): `0` is +X/east and the
/// sector increases counter-clockwise. Non-finite angles map to sector `0`.
pub fn facing_sector(facing: f32) -> u8 {
    if !facing.is_finite() {
        return 0;
    }
    let normalized = facing.rem_euclid(TAU);
    let sector = (normalized / (TAU / 8.0)).floor() as i32;
    sector.rem_euclid(8) as u8
}
