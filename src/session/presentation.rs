//! Session-owned presentation, world-presentation, control, and quest state.
//!
//! These states are driven by script action commands and are kept in
//! `GameSnapshot` so replay and parity tests can assert script effects without
//! a renderer or audio device. Unknown original animation/camera/fade curves
//! are modeled as deterministic session state; see
//! `docs/notes/script-closure-implementation.md` for the exact rules.

use std::collections::{BTreeMap, BTreeSet};

/// One typed `QUESTLOG` entry: three counted strings plus two `u32` fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestEntry {
    pub id: String,
    pub title: String,
    pub body: String,
    pub field_a: u32,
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
}

/// Ordered quest log store. Duplicate ids update the existing entry in place,
/// matching the save section's list-of-entries shape while keeping order
/// deterministic.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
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

    /// Remove the entry with the given id. Returns `true` when one was present.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !entry.id.eq_ignore_ascii_case(id));
        self.entries.len() != before
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Screen fade state (`Fade` / `UUFade` / `PalFade`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
        self.moving = false;
        self.move_remaining_ticks = 0;
        self.cut_count = self.cut_count.saturating_add(1);
        self.last_cut_args = args.to_vec();
    }

    pub fn pan(&mut self, args: &[String]) {
        self.target_preset = args.first().cloned();
        self.moving = true;
        self.move_remaining_ticks = 1;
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
        self.moving = false;
        self.move_remaining_ticks = 0;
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureNotification {
    pub delay_ms: u32,
    pub vig: String,
}

/// Last or active capture animation record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduledNotification {
    pub due_ms: u64,
    pub vig: String,
    pub source_character: String,
}

/// Sword draw/remember state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
}

/// Active/queued weather cue state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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

#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiquidState {
    pub surface: String,
    pub level: i32,
    pub depth: i32,
    pub anim: i32,
}

/// One `AddBigFire` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FireRecord {
    pub x: i32,
    pub y: i32,
}

/// One `MoveCart` record (diamond mine cart logic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CartState {
    pub id: i32,
    pub last_direction: String,
    pub move_count: u64,
}

/// One generic `FX_*` effect invocation record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectRecord {
    pub name: String,
    pub args: Vec<String>,
}

/// One `MoveC_1tel` teleport move record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeleportMoveRecord {
    pub character: String,
    pub teleport: String,
    pub posid: String,
    pub mode: Option<String>,
    pub applied: bool,
}

/// Teleport/mover enable state and move history.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TeleportState {
    pub enabled: BTreeMap<String, bool>,
    pub movers: BTreeMap<String, bool>,
    pub moves: Vec<TeleportMoveRecord>,
}

/// One `AddFilter` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterControlRecord {
    pub character: String,
    pub flag: Option<String>,
    pub timeout_ticks: Option<u32>,
    pub remaining_ticks: Option<u32>,
    pub nested: Vec<String>,
    pub active: bool,
    pub completed: bool,
}

/// One recorded `AddControl` entry.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ControlSpec {
    pub character: String,
    pub subcommand: String,
    pub args: Vec<String>,
}

/// Deterministic sequence selection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SequenceState {
    pub character: String,
    pub mode: SequenceMode,
    pub entries: Vec<ControlSpec>,
    pub selected: Option<usize>,
    pub activation_count: u64,
}

/// UI panel request state (`ShopPanel`, etc.).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiPanelState {
    pub kind: String,
    pub fields: Vec<String>,
}

/// Model/object swap record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapRecord {
    pub command: String,
    pub from: String,
    pub to: String,
}

/// All presentation and script-driven world state owned by the session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PresentationState {
    pub fade: FadeState,
    pub camera: CameraState,
    pub ui_toggles: UiToggles,
    pub player_model: Option<String>,
    pub sword: SwordState,
    /// Latest capture animation per character (lowercase character key).
    pub captures: BTreeMap<String, String>,
    pub last_capture: Option<CaptureRecord>,
    pub scheduled_notifications: Vec<ScheduledNotification>,
    pub fired_notifications: Vec<String>,
    pub weather: WeatherState,
    pub liquids: BTreeMap<String, LiquidState>,
    pub water_type: Option<i32>,
    pub water_anim_speed: Option<i32>,
    pub big_fires: Vec<FireRecord>,
    pub carts: BTreeMap<i32, CartState>,
    pub effects: Vec<EffectRecord>,
    pub teleports: TeleportState,
    pub filters: Vec<FilterRecord>,
    pub filter_controls: Vec<FilterControlRecord>,
    pub wait_until_damaged: BTreeSet<String>,
    pub sight_of_player: BTreeSet<String>,
    pub pending_control_sequences: BTreeMap<String, Vec<ControlSpec>>,
    pub sequences: BTreeMap<String, SequenceState>,
    pub ui_panel: Option<UiPanelState>,
    pub destroyed_hex_compass: Option<String>,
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

    pub fn tick_clocks(&mut self) {
        self.fade.tick();
        self.camera.tick();
    }
}
