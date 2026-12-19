//! Session-owned presentation, world-presentation, control, and quest state.
//!
//! These states are driven by script action commands and are kept in
//! `GameSnapshot` so replay and parity tests can assert script effects without
//! a renderer or audio device. Unknown original animation/camera/fade curves
//! are modeled as deterministic session state; see
//! `docs/notes/script-closure-implementation.md` for the exact rules.

use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, BTreeSet};

use crate::entity::Alignment;

/// `field_a` value for an active quest log entry (`QLAdd` / `QLAddScroll`).
pub const QUEST_ACTIVE: u32 = 1;
/// `field_a` value for a completed quest log entry (`QLRemove`).
pub const QUEST_COMPLETED: u32 = 0;

/// One typed `QUESTLOG` entry: three counted strings plus two `u32` fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestEntry {
    pub id: String,
    pub title: String,
    pub body: String,
    /// Quest state: `QUEST_ACTIVE` (`1`) or `QUEST_COMPLETED` (`0`).
    pub field_a: u32,
    /// Origin flag: `0` for `QLAdd`, `1` for `QLAddScroll`. Preserved across
    /// completion and save/load.
    pub field_b: u32,
}

impl QuestEntry {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
        field_a: u32,
        field_b: u32,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            field_a,
            field_b,
        }
    }

    pub fn is_completed(&self) -> bool {
        self.field_a == QUEST_COMPLETED
    }

    /// Mark this entry as completed in place without changing `field_b`.
    pub fn mark_completed(&mut self) {
        self.field_a = QUEST_COMPLETED;
    }
}

/// Ordered quest log store. Duplicate ids update the existing entry in place,
/// matching the save section's list-of-entries shape while keeping order
/// deterministic.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestLog {
    entries: Vec<QuestEntry>,
}

impl QuestLog {
    pub fn entries(&self) -> &[QuestEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&QuestEntry> {
        self.entries
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
    }

    /// Add an entry or replace the existing entry with the same id in place.
    ///
    /// A duplicate id keeps its original position and is overwritten with the
    /// new title, body, and state fields, which reactivates it when the caller
    /// passes `QUEST_ACTIVE`. Returns `true` when a new entry was appended.
    pub fn add(&mut self, entry: QuestEntry) -> bool {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|existing| existing.id.eq_ignore_ascii_case(&entry.id))
        {
            *existing = entry;
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// Mark the entry with the given id completed in place. Returns `true`
    /// when an entry matched. Order and `field_b` are preserved.
    pub fn complete(&mut self, id: &str) -> bool {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
        {
            entry.mark_completed();
            return true;
        }
        false
    }

    /// Remove the entry with the given id from the log. Returns `true` when
    /// one was present.
    pub fn delete(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !entry.id.eq_ignore_ascii_case(id));
        self.entries.len() != before
    }

    /// Number of entries that are not completed.
    pub fn active_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| !entry.is_completed())
            .count()
    }

    /// Number of completed entries.
    pub fn completed_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.is_completed())
            .count()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Default duration in session ticks (`100 ms` each) for automatic map,
/// teleport, load, and window transition fades.
pub const TRANSITION_FADE_TICKS: u32 = 4;

/// Screen fade state (`Fade` / `UUFade` / `PalFade`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FadeState {
    /// Current opacity level (`0` transparent .. `100` opaque).
    pub level: i32,
    /// Target opacity level of the active or last fade.
    pub target: i32,
    /// Starting level of the active fade.
    pub from: i32,
    /// Duration of the fade in session ticks.
    pub duration_ticks: u32,
    /// Ticks elapsed in the active fade.
    pub elapsed_ticks: u32,
    /// True while a fade transition is in progress.
    pub active: bool,
    /// Number of `Fade` commands applied.
    pub fade_count: u64,
}

impl FadeState {
    pub fn start(&mut self, target: i32, duration_ticks: u32) {
        self.from = self.level;
        self.target = target;
        self.duration_ticks = duration_ticks;
        self.elapsed_ticks = 0;
        self.fade_count = self.fade_count.saturating_add(1);
        if duration_ticks == 0 {
            self.level = target;
            self.active = false;
        } else {
            self.active = true;
        }
    }

    /// Restart a fade from an explicit opacity level.
    pub fn restart_from(&mut self, from: i32, target: i32, duration_ticks: u32) {
        self.level = from.clamp(0, 100);
        self.from = self.level;
        self.target = target;
        self.duration_ticks = duration_ticks;
        self.elapsed_ticks = 0;
        self.fade_count = self.fade_count.saturating_add(1);
        if duration_ticks == 0 {
            self.level = target;
            self.active = false;
        } else {
            self.active = true;
        }
    }

    /// Complete the active fade immediately at its target level.
    ///
    /// Used by cutscene fast-forward (`UUFade` wait) and skip cleanup.
    pub fn complete(&mut self) {
        if self.active {
            self.level = self.target;
            self.elapsed_ticks = self.duration_ticks;
            self.active = false;
        }
    }

    /// Snap to a settled opacity level without starting a fade.
    pub fn snap_to(&mut self, level: i32) {
        let level = level.clamp(0, 100);
        self.level = level;
        self.from = level;
        self.target = level;
        self.duration_ticks = 0;
        self.elapsed_ticks = 0;
        self.active = false;
    }

    /// Overlay alpha (`0..=255`) for the current opacity level.
    pub fn alpha(&self) -> u8 {
        let level = self.level.clamp(0, 100) as u32;
        ((level * 255 + 50) / 100) as u8
    }

    /// True when the fade overlay changes any pixel in the current state.
    pub fn is_visible(&self) -> bool {
        self.level > 0
    }

    /// True when the overlay is fully opaque.
    pub fn is_opaque(&self) -> bool {
        self.level >= 100
    }

    pub fn tick(&mut self) {
        if !self.active {
            return;
        }
        self.elapsed_ticks = self.elapsed_ticks.saturating_add(1);
        if self.elapsed_ticks >= self.duration_ticks {
            self.level = self.target;
            self.active = false;
            self.elapsed_ticks = self.duration_ticks;
        } else if self.duration_ticks > 0 {
            let delta = self.target - self.from;
            self.level = self.from
                + (delta.saturating_mul(self.elapsed_ticks as i32) / self.duration_ticks as i32);
        }
    }
}

/// Camera follow mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraMode {
    #[default]
    Normal,
    Free,
    Locked,
}

impl CameraMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Free => "free",
            Self::Locked => "locked",
        }
    }
}

/// Session camera presentation state (`CamCut`, `CamPan`, `CamCentre`,
/// `SetCamMove*`, `FreeCam`, `NormalCam`, `CamNLock`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CameraState {
    pub mode: CameraMode,
    pub lock_angle: Option<i32>,
    /// Current camera preset/position name after a cut.
    pub current_preset: Option<String>,
    /// Target preset of an active pan.
    pub target_preset: Option<String>,
    /// Last `CamCentre` target.
    pub centre_target: Option<String>,
    /// Current camera move constant (`SetCamMoveConstant`).
    pub move_constant: Option<i32>,
    /// True while a camera pan/move is in progress.
    pub moving: bool,
    /// Ticks remaining in the active camera move.
    pub move_remaining_ticks: u32,
    /// Total ticks of the active camera move.
    pub move_total_ticks: u32,
    pub cut_count: u64,
    pub pan_count: u64,
    pub centre_count: u64,
    pub last_cut_args: Vec<String>,
    pub last_pan_args: Vec<String>,
    pub camera_complete_count: u64,
}

impl CameraState {
    pub fn cut(&mut self, args: &[String]) {
        self.current_preset = args.first().cloned();
        self.target_preset = None;
        self.centre_target = None;
        self.moving = false;
        self.move_remaining_ticks = 0;
        self.move_total_ticks = 0;
        self.lock_angle = args
            .get(1)
            .and_then(|token| token.trim().parse::<i32>().ok());
        self.cut_count = self.cut_count.saturating_add(1);
        self.last_cut_args = args.to_vec();
    }

    pub fn pan(&mut self, args: &[String]) {
        self.target_preset = args.first().cloned();
        self.centre_target = None;
        self.moving = true;
        let duration = self.move_constant.unwrap_or(1).clamp(1, 60) as u32;
        self.move_total_ticks = duration;
        self.move_remaining_ticks = duration;
        self.pan_count = self.pan_count.saturating_add(1);
        self.last_pan_args = args.to_vec();
    }

    pub fn centre(&mut self, target: &str) {
        self.centre_target = Some(target.to_owned());
        self.centre_count = self.centre_count.saturating_add(1);
    }

    pub fn set_move_normal(&mut self, value: Option<i32>) {
        self.mode = CameraMode::Normal;
        self.move_constant = value;
        self.target_preset = None;
        self.moving = false;
        self.move_remaining_ticks = 0;
        self.move_total_ticks = 0;
    }

    pub fn normal_cam(&mut self) {
        self.mode = CameraMode::Normal;
        self.lock_angle = None;
        self.current_preset = None;
        self.target_preset = None;
        self.centre_target = None;
        self.moving = false;
        self.move_remaining_ticks = 0;
        self.move_total_ticks = 0;
    }

    /// Complete the active camera pan/move immediately at its target preset.
    ///
    /// Used by cutscene fast-forward (`UUCameraComplete` wait).
    pub fn complete_move(&mut self) {
        if !self.moving {
            return;
        }
        if let Some(target) = self.target_preset.take() {
            self.current_preset = Some(target);
        }
        self.move_remaining_ticks = 0;
        self.moving = false;
    }

    pub fn tick(&mut self) {
        if !self.moving {
            return;
        }
        if self.move_remaining_ticks > 0 {
            self.move_remaining_ticks -= 1;
        }
        if self.move_remaining_ticks == 0 {
            if let Some(target) = self.target_preset.take() {
                self.current_preset = Some(target);
            }
            self.moving = false;
        }
    }
}

/// Presentation/UI toggles controlled by scripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiToggles {
    pub photo_mode: bool,
    pub teleport_names_visible: bool,
    pub mouse_visible: bool,
}

impl Default for UiToggles {
    fn default() -> Self {
        Self {
            photo_mode: false,
            teleport_names_visible: false,
            mouse_visible: true,
        }
    }
}

/// One timed notification queued by `Capture` / `TDCapture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureNotification {
    pub delay_ms: u32,
    pub vig: String,
}

/// Last or active capture animation record.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CaptureRecord {
    pub character: String,
    pub animation: String,
    pub position_id: Option<String>,
    pub duration: Option<i32>,
    pub mode: Option<String>,
    pub notifications: Vec<CaptureNotification>,
    pub command: String,
}

/// A VIG body queued to run at an absolute session clock time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledNotification {
    pub due_ms: u64,
    pub vig: String,
    pub source_character: String,
}

/// Sword draw/remember state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SwordState {
    pub drawn: bool,
    pub remembered: Option<bool>,
    pub operations: u64,
}

impl SwordState {
    pub fn set_drawn(&mut self, drawn: bool) {
        self.drawn = drawn;
        self.operations = self.operations.saturating_add(1);
    }

    pub fn set_drawn_and_remember(&mut self, drawn: bool) {
        self.remembered = Some(self.drawn);
        self.drawn = drawn;
        self.operations = self.operations.saturating_add(1);
    }

    /// Visible weapon state. Before any script sword command the legacy HUD
    /// draws the sword silhouette; afterwards the scripted state controls it.
    pub fn presented_drawn(&self) -> bool {
        self.operations == 0 || self.drawn
    }
}

/// Active/queued weather cue state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WeatherState {
    pub rain: Option<(i32, i32)>,
    pub hail: Option<(i32, i32)>,
    pub snow: Option<(i32, i32)>,
    pub mist: Option<(i32, i32)>,
    pub sand: Option<(i32, i32)>,
    pub wind: Option<(i32, i32, i32)>,
    pub set_weather: Option<[i32; 8]>,
    pub update_count: u64,
    /// Snapshot of the cues active at the most recent `UpdateWeather`.
    pub active_cues: Vec<WeatherCue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeatherCue {
    pub kind: String,
    pub values: Vec<i32>,
}

impl WeatherState {
    pub fn cue_pair(&mut self, kind: &str, first: i32, second: i32) {
        match kind {
            "rain" => self.rain = Some((first, second)),
            "hail" => self.hail = Some((first, second)),
            "snow" => self.snow = Some((first, second)),
            "mist" => self.mist = Some((first, second)),
            "sand" => self.sand = Some((first, second)),
            _ => {}
        }
    }

    pub fn cue_wind(&mut self, values: (i32, i32, i32)) {
        self.wind = Some(values);
    }

    pub fn update(&mut self) {
        self.update_count = self.update_count.saturating_add(1);
        let mut cues = Vec::new();
        if let Some(values) = self.set_weather {
            cues.push(WeatherCue {
                kind: "setweather".to_owned(),
                values: values.to_vec(),
            });
        }
        for (kind, value) in [
            ("rain", self.rain),
            ("hail", self.hail),
            ("snow", self.snow),
            ("mist", self.mist),
            ("sand", self.sand),
        ] {
            if let Some((first, second)) = value {
                cues.push(WeatherCue {
                    kind: kind.to_owned(),
                    values: vec![first, second],
                });
            }
        }
        if let Some((a, b, c)) = self.wind {
            cues.push(WeatherCue {
                kind: "wind".to_owned(),
                values: vec![a, b, c],
            });
        }
        self.active_cues = cues;
    }
}

/// One `SetLiquid` surface entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiquidState {
    pub surface: String,
    pub level: i32,
    pub depth: i32,
    pub anim: i32,
    /// Session tick when the script appended this record. Wave phase starts at
    /// zero on this tick so mid-level `SetLiquid` calls keep their own origin.
    #[serde(default)]
    pub started_tick: u64,
}

/// One `AddBigFire` record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FireRecord {
    pub x: i32,
    pub y: i32,
}

/// One `MoveCart` record (diamond mine cart logic).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CartState {
    pub id: i32,
    pub last_direction: String,
    pub move_count: u64,
    /// World position in map units, initialized from `rtr.dat` when present.
    pub position: Option<(i32, i32)>,
}

/// One generic `FX_*` effect invocation record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectRecord {
    pub name: String,
    pub args: Vec<String>,
}

/// One `MoveC_1tel` teleport move record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeleportMoveRecord {
    pub character: String,
    pub teleport: String,
    pub posid: String,
    pub mode: Option<String>,
    pub applied: bool,
}

/// Teleport/mover enable state and move history.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TeleportState {
    pub enabled: BTreeMap<String, bool>,
    pub movers: BTreeMap<String, bool>,
    pub moves: Vec<TeleportMoveRecord>,
}

/// One `AddFilter` entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterRecord {
    pub character: String,
    pub kind: String,
    pub args: Vec<String>,
    pub active: bool,
    pub completed: bool,
    pub remaining_ticks: Option<u32>,
}

/// One `AddControl <char> FILTER timeout N SetScriptFlagControl <flag>`
/// wrapper state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilterControlRecord {
    pub character: String,
    pub flag: Option<String>,
    pub timeout_ticks: Option<u32>,
    pub remaining_ticks: Option<u32>,
    pub nested: Vec<String>,
    pub active: bool,
    pub completed: bool,
    /// True when the control was queued behind an active
    /// `AddFilter <char> CompletesOnSightOfPlayer`. Its timeout does not run
    /// until the character actually sees the player.
    #[serde(default)]
    pub requires_sight_of_player: bool,
}

/// One recorded `AddControl` entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ControlSpec {
    pub character: String,
    pub subcommand: String,
    pub args: Vec<String>,
}

/// Deterministic sequence selection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SequenceMode {
    #[default]
    None,
    Loop,
    Random,
}

impl SequenceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Loop => "loop",
            Self::Random => "random",
        }
    }
}

/// Resolved control sequence for one character.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SequenceState {
    pub character: String,
    pub mode: SequenceMode,
    pub entries: Vec<ControlSpec>,
    pub selected: Option<usize>,
    pub activation_count: u64,
}

/// UI panel request state (`ShopPanel`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiPanelState {
    pub kind: String,
    pub fields: Vec<String>,
}

/// Typed shop panel request (`ShopPanel <shop> <a> <b> <keeper> <mode>`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ShopPanelState {
    pub shop: String,
    /// First integer percent factor argument.
    pub factor_a: i32,
    /// Second integer percent factor argument.
    pub factor_b: i32,
    pub keeper: String,
    pub mode: String,
    pub active: bool,
    pub request_count: u64,
}

/// Typed spell panel request (`SpellPanel <school>`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SpellPanelState {
    pub school: String,
    pub fields: Vec<String>,
    pub active: bool,
    pub request_count: u64,
}

/// Typed message-pump request (`MessagePumpLongGreen <id>` and variants).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MessagePumpState {
    pub kind: String,
    pub message_id: String,
    pub active: bool,
    pub request_count: u64,
}

/// One active HUD message created by `Message` / `MessageId`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudMessage {
    pub text: String,
    /// Raw duration argument from the script command, when present.
    pub duration: Option<i64>,
    pub remaining_ticks: Option<u32>,
}

/// Completed HUD message kept for inspection (bounded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudMessageRecord {
    pub text: String,
    pub duration: Option<i64>,
    pub suppressed: bool,
}

/// One `sglcredit` line request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditLineRecord {
    pub align: String,
    pub duration: i64,
    pub text_key: String,
    pub active: bool,
}

/// Epilogue, credits, and game-over intent state.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EpilogueState {
    pub active: bool,
    pub text_key: Option<String>,
    pub align: Option<String>,
    pub align_left: bool,
    pub left_portrait: Option<String>,
    pub right_portrait: Option<String>,
    pub left_visible: bool,
    pub right_visible: bool,
    pub next_portrait_count: u64,
    pub reset_mouse_click_count: u64,
    pub credit_lines: Vec<CreditLineRecord>,
    pub credit_clear_count: u64,
    pub credits_paused: bool,
    pub credits_skip: bool,
    pub credits_unpause_count: u64,
    pub credits_reset_count: u64,
    pub game_over_requested: bool,
    pub uuepi_wait_count: u64,
    pub command_count: u64,
}

/// Light-radius override state (`SetInsideLightRadius` etc.).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LightRadiusState {
    pub inside_value: Option<i32>,
    pub inside_mode: Option<i32>,
    pub outside_value: Option<i32>,
    pub outside_mode: Option<i32>,
    pub inside_restore_count: u64,
    pub outside_restore_count: u64,
    pub last_inside_restore_mode: Option<i32>,
    pub last_outside_restore_mode: Option<i32>,
}

/// One placed ambient prop/creature/insect record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmbientRecord {
    pub kind: String,
    pub name: String,
    pub position: Option<String>,
    pub args: Vec<String>,
}

/// One dove state for `PlaceDove` / `MoveDove` / `CircleDove` / `RemoveDove`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DoveState {
    pub name: String,
    pub position: Option<String>,
    pub target_position: Option<String>,
    pub flying: bool,
    pub flight_remaining_ticks: u32,
    pub circling_radius: Option<i32>,
    pub placed: bool,
    pub moves: u64,
}

/// One `SetMCap` animation configuration entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McapOverride {
    pub character: String,
    pub animation: String,
    pub value: i32,
    pub mode: String,
}

/// Recorded `StealAllPlayersEquipmentAndPlaceAt` intent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquipmentTheftRecord {
    pub character: String,
    pub position: String,
    /// Item pool indices that were equipped on the player at theft time.
    pub item_ids: Vec<u32>,
    /// True when the live equipment references were cleared.
    pub cleared: bool,
}

/// One inline `Filter <char> <kind> <action...>` wrapper state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineFilterRecord {
    pub character: String,
    pub kind: String,
    pub parse_args: Vec<String>,
    pub action_subcommand: String,
    pub action_args: Vec<String>,
    /// Timeout in session ticks for `Timeout <n>` filters.
    pub remaining_ticks: Option<u32>,
    pub timeout_ticks: Option<u32>,
    pub active: bool,
    pub completed: bool,
    pub failed: bool,
}

/// One delayed control record (`DelayControl <char> <a> <b>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelayedControlRecord {
    pub character: String,
    pub first: i32,
    pub second: i32,
    pub active: bool,
    pub completed_ticks: u32,
}

/// Typed push/pop controller stack for one character.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ControllerStackState {
    pub character: String,
    pub frames: Vec<Vec<ControlSpec>>,
    pub push_count: u64,
    pub pop_count: u64,
}

/// One `SwitchOnSightOfPlayer <char> <action...>` trigger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SightTriggerRecord {
    pub character: String,
    pub subcommand: String,
    pub args: Vec<String>,
    pub triggered: bool,
    pub applied: bool,
    pub trigger_count: u64,
}

/// One special control record (spider commands, sync, notification, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecialControlRecord {
    pub character: String,
    pub kind: String,
    pub args: Vec<String>,
}

/// Model/object swap record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwapRecord {
    pub command: String,
    pub from: String,
    pub to: String,
}

/// All presentation and script-driven world state owned by the session.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PresentationState {
    pub fade: FadeState,
    pub camera: CameraState,
    pub ui_toggles: UiToggles,
    pub player_model: Option<String>,
    pub sword: SwordState,
    /// Latest capture animation per character (lowercase character key).
    pub captures: BTreeMap<String, String>,
    /// Remaining capture duration in ticks per lowercase character key.
    pub active_captures: BTreeMap<String, u32>,
    pub last_capture: Option<CaptureRecord>,
    pub scheduled_notifications: Vec<ScheduledNotification>,
    pub fired_notifications: Vec<String>,
    pub weather: WeatherState,
    pub liquids: BTreeMap<String, LiquidState>,
    pub water_type: Option<i32>,
    pub water_anim_speed: Option<i32>,
    /// Session tick when the active map loaded; water animation time resets to
    /// zero on level load.
    #[serde(default)]
    pub water_started_tick: u64,
    pub big_fires: Vec<FireRecord>,
    pub carts: BTreeMap<i32, CartState>,
    pub effects: Vec<EffectRecord>,
    pub teleports: TeleportState,
    pub filters: Vec<FilterRecord>,
    pub filter_controls: Vec<FilterControlRecord>,
    pub inline_filters: Vec<InlineFilterRecord>,
    pub delayed_controls: Vec<DelayedControlRecord>,
    pub controller_stacks: BTreeMap<String, ControllerStackState>,
    pub sight_triggers: Vec<SightTriggerRecord>,
    pub special_controls: Vec<SpecialControlRecord>,
    pub aggressive_spiders: BTreeSet<String>,
    pub wait_until_damaged: BTreeSet<String>,
    pub sight_of_player: BTreeSet<String>,
    pub pending_control_sequences: BTreeMap<String, Vec<ControlSpec>>,
    pub sequences: BTreeMap<String, SequenceState>,
    pub ui_panel: Option<UiPanelState>,
    pub shop_panel: Option<ShopPanelState>,
    pub spell_panel: Option<SpellPanelState>,
    pub message_pump: Option<MessagePumpState>,
    pub hud_messages: Vec<HudMessage>,
    pub hud_message_history: Vec<HudMessageRecord>,
    pub suppressed_message_count: u64,
    pub epilogue: EpilogueState,
    pub light_radii: LightRadiusState,
    pub ambient_records: Vec<AmbientRecord>,
    pub doves: BTreeMap<String, DoveState>,
    pub equipment_theft: Option<EquipmentTheftRecord>,
    pub factions: BTreeMap<String, Alignment>,
    pub level_sets: BTreeMap<String, bool>,
    pub crucibus_repaired: bool,
    pub destroyed_hex_compass: Option<String>,
    pub hex_compass_destroy_count: u64,
    pub swaps: Vec<SwapRecord>,
    pub recording: bool,
    /// Ordered map-hook names executed for the most recent map load.
    pub map_hook_runs: Vec<String>,
    /// Ordered map-hook names since session creation.
    pub hook_history: Vec<String>,
}

impl PresentationState {
    /// Clear per-map presentation state while keeping the persistent player
    /// model choice and map-hook history.
    pub fn reset_for_map(&mut self) {
        let player_model = self.player_model.clone();
        let hook_history = std::mem::take(&mut self.hook_history);
        *self = Self::default();
        self.player_model = player_model;
        self.hook_history = hook_history;
    }

    /// Start an automatic transition fade-in from black. A script fade that
    /// already targets opaque black is preserved so the script keeps control
    /// of when the screen becomes visible again.
    pub fn begin_transition_fade_in(&mut self, duration_ticks: u32) {
        if self.fade.target >= 100 || (self.fade.is_opaque() && !self.fade.active) {
            return;
        }
        self.fade.restart_from(100, 0, duration_ticks);
    }

    pub fn tick_clocks(&mut self) -> Vec<String> {
        self.fade.tick();
        self.camera.tick();
        // Active HUD message durations (10 ticks per script duration unit).
        self.hud_messages.retain_mut(|message| {
            if let Some(remaining) = message.remaining_ticks.as_mut() {
                if *remaining > 0 {
                    *remaining -= 1;
                }
                *remaining > 0
            } else {
                true
            }
        });
        // Capture animation completion timers.
        let mut finished_captures = Vec::new();
        for (key, remaining) in &mut self.active_captures {
            if *remaining > 0 {
                *remaining -= 1;
            }
            if *remaining == 0 {
                finished_captures.push(key.clone());
            }
        }
        for key in &finished_captures {
            self.active_captures.remove(key);
        }
        // Dove flight completion.
        for dove in self.doves.values_mut() {
            if dove.flying && dove.flight_remaining_ticks > 0 {
                dove.flight_remaining_ticks -= 1;
                if dove.flight_remaining_ticks == 0 {
                    dove.flying = false;
                    if let Some(target) = dove.target_position.clone() {
                        dove.position = Some(target);
                    }
                }
            }
        }
        finished_captures
    }
}
