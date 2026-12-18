//! Clean-room manual parity state models and view interfaces.
//!
//! The types in this module model the interactive behavior documented in the
//! printed Soulbringer manual (see `docs/reference/manual-parity-data.json`).
//! They are deterministic, renderer-independent, and contain no original
//! manual prose, artwork, or screen coordinates. The existing window screen
//! stack in [`super::screens`] remains unchanged; these models can be wired to
//! any front end or inspected by headless tests.
//!
//! Covered manual areas:
//! - eight-control options panel (blood, effects, tooltips, text display,
//!   always run, music, SFX, speech);
//! - character panel with five named statistics and locked advancement
//!   spending (maximum level 41);
//! - combo editor (up to 15 actions, custom name, loop start at any action,
//!   action markers);
//! - action sidebar (six categories, up to five actions per object, blue
//!   current action, combat-only combos);
//! - save/load confirmation flow (slot -> typed save name -> Return -> Yes/No);
//! - seven cursor kinds with animated/still target states;
//! - journal list/detail with completed strike-through and bookmark return;
//! - panel shortcuts (I/C/M/J/F5/F6/Esc/Space) and run state.

use std::collections::BTreeMap;
use std::fmt;

use crate::config::AudioSection;
use crate::entity::MAX_CHARACTER_LEVEL;
use crate::inventory::ItemClass;

use super::input::InputAction;

/// Maximum actions listed for one object in the action sidebar.
pub const MAX_ACTIONS_PER_OBJECT: usize = 5;
/// Maximum actions in one custom combo.
pub const MAX_COMBO_ACTIONS: usize = 15;
/// Combo buttons selectable with the number keys `1..=9, 0`.
pub const COMBO_BUTTON_COUNT: usize = 10;
/// Action slots selectable with `Q`, `W`, `E`, `R`, `T`.
pub const ACTION_SLOT_COUNT: usize = 5;
/// Manual sidebar categories.
pub const SIDEBAR_CATEGORY_COUNT: usize = 6;

/// Maximum characters accepted for a combo name typed in the editor.
pub const MAX_COMBO_NAME_LEN: usize = 64;
/// Maximum characters accepted for a save name typed in the save flow.
pub const MAX_SAVE_NAME_LEN: usize = 64;

// -------------------------------------------------------------------------
// Options panel (manual printed pages 5-7)
// -------------------------------------------------------------------------

/// The eight interactive options controls in manual order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OptionsControlId {
    Blood,
    Effects,
    Tooltips,
    TextDisplay,
    AlwaysRun,
    Music,
    Sfx,
    Speech,
}

/// Control interaction kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionsControlKind {
    /// Discrete multi-value choice.
    Choice,
    /// Two-state on/off toggle.
    Toggle,
    /// Bounded percentage slider.
    Slider,
}

impl OptionsControlId {
    /// All eight controls in printed manual order.
    pub const ALL: [Self; 8] = [
        Self::Blood,
        Self::Effects,
        Self::Tooltips,
        Self::TextDisplay,
        Self::AlwaysRun,
        Self::Music,
        Self::Sfx,
        Self::Speech,
    ];

    /// Stable machine identifier (`blood`, `text_display`, ...).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Blood => "blood",
            Self::Effects => "effects",
            Self::Tooltips => "tooltips",
            Self::TextDisplay => "text_display",
            Self::AlwaysRun => "always_run",
            Self::Music => "music",
            Self::Sfx => "sfx",
            Self::Speech => "speech",
        }
    }

    /// Clean-room display label for screen headers.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Blood => "Blood",
            Self::Effects => "Effects",
            Self::Tooltips => "Tooltips",
            Self::TextDisplay => "Text Display",
            Self::AlwaysRun => "Always Run",
            Self::Music => "Music",
            Self::Sfx => "Sfx",
            Self::Speech => "Speech",
        }
    }

    /// Control interaction kind.
    pub const fn kind(self) -> OptionsControlKind {
        match self {
            Self::Blood | Self::Effects | Self::TextDisplay => OptionsControlKind::Choice,
            Self::Tooltips | Self::AlwaysRun => OptionsControlKind::Toggle,
            Self::Music | Self::Sfx | Self::Speech => OptionsControlKind::Slider,
        }
    }

    /// Index in [`Self::ALL`].
    pub const fn index(self) -> usize {
        match self {
            Self::Blood => 0,
            Self::Effects => 1,
            Self::Tooltips => 2,
            Self::TextDisplay => 3,
            Self::AlwaysRun => 4,
            Self::Music => 5,
            Self::Sfx => 6,
            Self::Speech => 7,
        }
    }
}

/// Blood effect value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BloodSetting {
    Gore,
    #[default]
    Normal,
    Off,
}

impl BloodSetting {
    pub const ALL: [Self; 3] = [Self::Gore, Self::Normal, Self::Off];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Gore => "gore",
            Self::Normal => "normal",
            Self::Off => "off",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Gore => "Gore",
            Self::Normal => "Normal",
            Self::Off => "Off",
        }
    }

    pub const fn effect(self) -> &'static str {
        match self {
            Self::Gore => "Full blood and limb effects in combat",
            Self::Normal => "Reduced blood and no limb removal",
            Self::Off => "No blood; hit effects remain",
        }
    }
}

/// Visual effect density value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EffectsSetting {
    High,
    #[default]
    Normal,
    Low,
}

impl EffectsSetting {
    pub const ALL: [Self; 3] = [Self::High, Self::Normal, Self::Low];

    pub const fn id(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Normal => "normal",
            Self::Low => "low",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Normal => "Normal",
            Self::Low => "Low",
        }
    }

    pub const fn effect(self) -> &'static str {
        match self {
            Self::High => "Highest effect density; for fast machines",
            Self::Normal => "Default effect density",
            Self::Low => "Reduced density for slower machines",
        }
    }
}

/// Dialogue text timing value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextDisplaySetting {
    Fast,
    #[default]
    Medium,
    Slow,
    Click,
}

impl TextDisplaySetting {
    pub const ALL: [Self; 4] = [Self::Fast, Self::Medium, Self::Slow, Self::Click];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Medium => "medium",
            Self::Slow => "slow",
            Self::Click => "click",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Medium => "Medium",
            Self::Slow => "Slow",
            Self::Click => "Click",
        }
    }

    pub const fn effect(self) -> &'static str {
        match self {
            Self::Fast => "Text leaves quickly",
            Self::Medium => "Text follows speech duration",
            Self::Slow => "Text remains longer",
            Self::Click => "Text remains until a primary mouse click",
        }
    }
}

/// Current values of the eight manual options controls.
///
/// The manual does not state defaults or slider ranges. The defaults here are
/// synthetic and mirror the existing config audio defaults; percentages use
/// `0..=100` in five-point steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsValues {
    pub blood: BloodSetting,
    pub effects: EffectsSetting,
    pub tooltips_on: bool,
    pub text_display: TextDisplaySetting,
    pub always_run: bool,
    pub music: u8,
    pub sfx: u8,
    pub speech: u8,
}

impl Default for OptionsValues {
    fn default() -> Self {
        Self {
            blood: BloodSetting::Normal,
            effects: EffectsSetting::Normal,
            tooltips_on: true,
            text_display: TextDisplaySetting::Medium,
            always_run: false,
            music: 75,
            sfx: 100,
            speech: 75,
        }
    }
}

fn gain_to_percent(gain: f32) -> u8 {
    if !gain.is_finite() {
        return 0;
    }
    (gain.clamp(0.0, 1.0) * 100.0).round() as u8
}

fn percent_to_gain(percent: u8) -> f32 {
    f32::from(percent.min(100)) / 100.0
}

impl From<crate::config::BloodSetting> for BloodSetting {
    fn from(value: crate::config::BloodSetting) -> Self {
        match value {
            crate::config::BloodSetting::Gore => Self::Gore,
            crate::config::BloodSetting::Normal => Self::Normal,
            crate::config::BloodSetting::Off => Self::Off,
        }
    }
}

impl From<BloodSetting> for crate::config::BloodSetting {
    fn from(value: BloodSetting) -> Self {
        match value {
            BloodSetting::Gore => Self::Gore,
            BloodSetting::Normal => Self::Normal,
            BloodSetting::Off => Self::Off,
        }
    }
}

impl From<crate::config::EffectsSetting> for EffectsSetting {
    fn from(value: crate::config::EffectsSetting) -> Self {
        match value {
            crate::config::EffectsSetting::High => Self::High,
            crate::config::EffectsSetting::Normal => Self::Normal,
            crate::config::EffectsSetting::Low => Self::Low,
        }
    }
}

impl From<EffectsSetting> for crate::config::EffectsSetting {
    fn from(value: EffectsSetting) -> Self {
        match value {
            EffectsSetting::High => Self::High,
            EffectsSetting::Normal => Self::Normal,
            EffectsSetting::Low => Self::Low,
        }
    }
}

impl From<crate::config::TextDisplaySetting> for TextDisplaySetting {
    fn from(value: crate::config::TextDisplaySetting) -> Self {
        match value {
            crate::config::TextDisplaySetting::Fast => Self::Fast,
            crate::config::TextDisplaySetting::Medium => Self::Medium,
            crate::config::TextDisplaySetting::Slow => Self::Slow,
            crate::config::TextDisplaySetting::Click => Self::Click,
        }
    }
}

impl From<TextDisplaySetting> for crate::config::TextDisplaySetting {
    fn from(value: TextDisplaySetting) -> Self {
        match value {
            TextDisplaySetting::Fast => Self::Fast,
            TextDisplaySetting::Medium => Self::Medium,
            TextDisplaySetting::Slow => Self::Slow,
            TextDisplaySetting::Click => Self::Click,
        }
    }
}

impl OptionsValues {
    /// Build values from the resolved config (`[options]` and `[audio]`).
    pub fn from_settings(effective: &crate::config::EffectiveSettings) -> Self {
        Self {
            blood: effective.options.blood.into(),
            effects: effective.options.effects.into(),
            tooltips_on: effective.options.tooltips,
            text_display: effective.options.text_display.into(),
            always_run: effective.options.always_run,
            music: gain_to_percent(effective.audio.music),
            sfx: gain_to_percent(effective.audio.sfx),
            speech: gain_to_percent(effective.audio.voice),
        }
    }

    /// Write all eight controls back into effective settings.
    ///
    /// Returns `true` when any field differed before the write.
    pub fn apply_to_effective(&self, effective: &mut crate::config::EffectiveSettings) -> bool {
        let before = effective.clone();
        effective.options.blood = self.blood.into();
        effective.options.effects = self.effects.into();
        effective.options.tooltips = self.tooltips_on;
        effective.options.text_display = self.text_display.into();
        effective.options.always_run = self.always_run;
        effective.audio.music = percent_to_gain(self.music);
        effective.audio.sfx = percent_to_gain(self.sfx);
        effective.audio.voice = percent_to_gain(self.speech);
        *effective != before
    }

    /// Build values from the existing audio config; non-audio controls keep
    /// their defaults.
    pub fn from_audio(audio: &AudioSection) -> Self {
        Self {
            music: gain_to_percent(audio.music),
            sfx: gain_to_percent(audio.sfx),
            speech: gain_to_percent(audio.voice),
            ..Self::default()
        }
    }

    /// Write the three slider values back into the existing audio config.
    pub fn apply_audio_to(&self, audio: &mut AudioSection) {
        audio.music = percent_to_gain(self.music);
        audio.sfx = percent_to_gain(self.sfx);
        audio.voice = percent_to_gain(self.speech);
    }

    /// Value names for a choice or toggle control; empty for sliders.
    pub fn choice_labels(control: OptionsControlId) -> &'static [&'static str] {
        match control {
            OptionsControlId::Blood => &["Gore", "Normal", "Off"],
            OptionsControlId::Effects => &["High", "Normal", "Low"],
            OptionsControlId::Tooltips | OptionsControlId::AlwaysRun => &["On", "Off"],
            OptionsControlId::TextDisplay => &["Fast", "Medium", "Slow", "Click"],
            OptionsControlId::Music | OptionsControlId::Sfx | OptionsControlId::Speech => &[],
        }
    }

    /// Current value label for a control.
    pub fn value_text(&self, control: OptionsControlId) -> String {
        match control {
            OptionsControlId::Blood => self.blood.label().to_owned(),
            OptionsControlId::Effects => self.effects.label().to_owned(),
            OptionsControlId::Tooltips => on_off(self.tooltips_on).to_owned(),
            OptionsControlId::TextDisplay => self.text_display.label().to_owned(),
            OptionsControlId::AlwaysRun => on_off(self.always_run).to_owned(),
            OptionsControlId::Music => format!("{}%", self.music),
            OptionsControlId::Sfx => format!("{}%", self.sfx),
            OptionsControlId::Speech => format!("{}%", self.speech),
        }
    }

    /// Index of the selected choice/toggle value, or `None` for a slider.
    pub fn value_index(&self, control: OptionsControlId) -> Option<usize> {
        match control {
            OptionsControlId::Blood => {
                Some(BloodSetting::ALL.iter().position(|v| *v == self.blood)?)
            }
            OptionsControlId::Effects => Some(
                EffectsSetting::ALL
                    .iter()
                    .position(|v| *v == self.effects)?,
            ),
            OptionsControlId::Tooltips => Some(if self.tooltips_on { 0 } else { 1 }),
            OptionsControlId::TextDisplay => Some(
                TextDisplaySetting::ALL
                    .iter()
                    .position(|v| *v == self.text_display)?,
            ),
            OptionsControlId::AlwaysRun => Some(if self.always_run { 0 } else { 1 }),
            OptionsControlId::Music | OptionsControlId::Sfx | OptionsControlId::Speech => None,
        }
    }

    /// Select a specific choice/toggle index. Returns `true` when accepted.
    pub fn set_value_index(&mut self, control: OptionsControlId, index: usize) -> bool {
        match control {
            OptionsControlId::Blood => BloodSetting::ALL
                .get(index)
                .copied()
                .map(|value| {
                    self.blood = value;
                })
                .is_some(),
            OptionsControlId::Effects => EffectsSetting::ALL
                .get(index)
                .copied()
                .map(|value| {
                    self.effects = value;
                })
                .is_some(),
            OptionsControlId::Tooltips => match index {
                0 => {
                    self.tooltips_on = true;
                    true
                }
                1 => {
                    self.tooltips_on = false;
                    true
                }
                _ => false,
            },
            OptionsControlId::TextDisplay => TextDisplaySetting::ALL
                .get(index)
                .copied()
                .map(|value| {
                    self.text_display = value;
                })
                .is_some(),
            OptionsControlId::AlwaysRun => match index {
                0 => {
                    self.always_run = true;
                    true
                }
                1 => {
                    self.always_run = false;
                    true
                }
                _ => false,
            },
            OptionsControlId::Music | OptionsControlId::Sfx | OptionsControlId::Speech => false,
        }
    }

    /// Adjust a control by `delta` steps (negative left, positive right).
    /// Choice/toggle values wrap; sliders move in five-point steps and clamp
    /// to `0..=100`. Returns `true` when the value changed.
    pub fn adjust(&mut self, control: OptionsControlId, delta: i8) -> bool {
        if delta == 0 {
            return false;
        }
        match control {
            OptionsControlId::Blood => {
                let before = self.blood;
                let index = cycled_index(before as usize, BloodSetting::ALL.len(), delta);
                self.blood = BloodSetting::ALL[index];
                self.blood != before
            }
            OptionsControlId::Effects => {
                let before = self.effects;
                let index = cycled_index(before as usize, EffectsSetting::ALL.len(), delta);
                self.effects = EffectsSetting::ALL[index];
                self.effects != before
            }
            OptionsControlId::Tooltips => {
                let before = self.tooltips_on;
                if delta.unsigned_abs() % 2 == 1 {
                    self.tooltips_on = !self.tooltips_on;
                }
                self.tooltips_on != before
            }
            OptionsControlId::TextDisplay => {
                let before = self.text_display;
                let index = cycled_index(before as usize, TextDisplaySetting::ALL.len(), delta);
                self.text_display = TextDisplaySetting::ALL[index];
                self.text_display != before
            }
            OptionsControlId::AlwaysRun => {
                let before = self.always_run;
                if delta.unsigned_abs() % 2 == 1 {
                    self.always_run = !self.always_run;
                }
                self.always_run != before
            }
            OptionsControlId::Music => adjust_slider(&mut self.music, delta),
            OptionsControlId::Sfx => adjust_slider(&mut self.sfx, delta),
            OptionsControlId::Speech => adjust_slider(&mut self.speech, delta),
        }
    }

    /// Manual page 6: Text Display has no effect while speech volume is above
    /// zero.
    pub fn text_display_effect_active(&self) -> bool {
        self.speech == 0
    }
}

fn on_off(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

fn cycled_index(current: usize, len: usize, delta: i8) -> usize {
    if len == 0 {
        return 0;
    }
    let len = len as isize;
    (current as isize + isize::from(delta)).rem_euclid(len) as usize
}

fn adjust_slider(value: &mut u8, delta: i8) -> bool {
    let before = *value;
    let step = i16::from(delta) * 5;
    *value = (i16::from(*value) + step).clamp(0, 100) as u8;
    *value != before
}

/// Interactive options panel state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsPanelState {
    pub values: OptionsValues,
    selected: usize,
    hovered: Option<usize>,
}

impl OptionsPanelState {
    pub fn new(values: OptionsValues) -> Self {
        Self {
            values,
            selected: 0,
            hovered: None,
        }
    }

    pub fn from_audio(audio: &AudioSection) -> Self {
        Self::new(OptionsValues::from_audio(audio))
    }

    pub fn selected_index(&self) -> usize {
        self.selected.min(OptionsControlId::ALL.len() - 1)
    }

    pub fn selected_control(&self) -> OptionsControlId {
        OptionsControlId::ALL[self.selected_index()]
    }

    pub fn hovered_index(&self) -> Option<usize> {
        self.hovered
    }

    pub fn select_index(&mut self, index: usize) -> bool {
        if index >= OptionsControlId::ALL.len() {
            return false;
        }
        self.selected = index;
        true
    }

    pub fn select(&mut self, control: OptionsControlId) -> bool {
        self.selected = control.index();
        true
    }

    pub fn hover_index(&mut self, index: Option<usize>) {
        self.hovered = index.filter(|index| *index < OptionsControlId::ALL.len());
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = OptionsControlId::ALL.len() as isize;
        if len == 0 {
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(len);
        self.selected = next as usize;
    }

    pub fn adjust(&mut self, delta: i8) -> bool {
        self.values.adjust(self.selected_control(), delta)
    }

    pub fn adjust_left(&mut self) -> bool {
        self.adjust(-1)
    }

    pub fn adjust_right(&mut self) -> bool {
        self.adjust(1)
    }

    /// Activate the selected control (same as stepping right/cycling).
    pub fn activate(&mut self) -> bool {
        self.adjust_right()
    }

    pub fn apply_audio_to(&self, audio: &mut AudioSection) {
        self.values.apply_audio_to(audio);
    }
}

/// One rendered row in the clean-room options panel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsControlView {
    pub id: OptionsControlId,
    pub label: String,
    pub kind: OptionsControlKind,
    pub value: String,
    pub value_index: Option<usize>,
    pub choices: Vec<String>,
    pub selected: bool,
    pub hovered: bool,
    pub effect: String,
}

/// Renderer-independent options panel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsPanelView {
    pub title: String,
    pub controls: Vec<OptionsControlView>,
    pub footer: String,
    /// True when speech volume above zero suppresses Text Display timing.
    pub text_display_suppressed: bool,
}

pub fn options_panel_view(state: &OptionsPanelState) -> OptionsPanelView {
    let selected = state.selected_index();
    let controls = OptionsControlId::ALL
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let effect = match id {
                OptionsControlId::Blood => state.values.blood.effect(),
                OptionsControlId::Effects => state.values.effects.effect(),
                OptionsControlId::Tooltips => {
                    if state.values.tooltips_on {
                        "Shown across game and interface"
                    } else {
                        "Limited to in-game objects"
                    }
                }
                OptionsControlId::TextDisplay => state.values.text_display.effect(),
                OptionsControlId::AlwaysRun => {
                    if state.values.always_run {
                        "Run whenever possible"
                    } else {
                        "Run on double-click or shift-click"
                    }
                }
                OptionsControlId::Music => "Music volume",
                OptionsControlId::Sfx => "Sound-effect volume",
                OptionsControlId::Speech => "Voice-over volume",
            };
            OptionsControlView {
                id: *id,
                label: id.label().to_owned(),
                kind: id.kind(),
                value: state.values.value_text(*id),
                value_index: state.values.value_index(*id),
                choices: OptionsValues::choice_labels(*id)
                    .iter()
                    .map(|choice| (*choice).to_owned())
                    .collect(),
                selected: index == selected,
                hovered: state.hovered == Some(index),
                effect: effect.to_owned(),
            }
        })
        .collect();
    OptionsPanelView {
        title: "Options".to_owned(),
        controls,
        footer: "Left/Right: change  Up/Down: select  Esc: back".to_owned(),
        text_display_suppressed: state.values.speech > 0,
    }
}

// -------------------------------------------------------------------------
// Character panel (manual printed pages 15-17)
// -------------------------------------------------------------------------

/// The five named statistics shown on the character screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CharacterStat {
    Combat,
    Strength,
    Speed,
    Magic,
    Health,
}

impl CharacterStat {
    pub const ALL: [Self; 5] = [
        Self::Combat,
        Self::Strength,
        Self::Speed,
        Self::Magic,
        Self::Health,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Combat => 0,
            Self::Strength => 1,
            Self::Speed => 2,
            Self::Magic => 3,
            Self::Health => 4,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Combat => "combat",
            Self::Strength => "strength",
            Self::Speed => "speed",
            Self::Magic => "magic",
            Self::Health => "health",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Combat => "Combat",
            Self::Strength => "Strength",
            Self::Speed => "Speed",
            Self::Magic => "Magic",
            Self::Health => "Health",
        }
    }

    /// Paraphrased gameplay effect from manual pages 15-16.
    pub const fn effect(self) -> &'static str {
        match self {
            Self::Combat => "Improves weapon move learning, dodging, and parrying",
            Self::Strength => "Increases damage dealt and carry capacity",
            Self::Speed => "Raises combat movement speed and defense",
            Self::Magic => "Determines mana point total",
            Self::Health => "Determines health and survival",
        }
    }
}

/// Result of leaving the character panel; all spending up to this point is
/// locked and remaining points carry forward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterPanelCommit {
    pub stats: [u16; CharacterStat::ALL.len()],
    pub locked_points: u32,
    pub carried_points: u32,
}

/// Character screen state with advancement-point spending and locking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterPanelState {
    pub name: String,
    pub stats: [u16; 5],
    pending_spent: [u16; 5],
    pub advancement_points: u32,
    pub hit_points: i32,
    pub max_hit_points: i32,
    pub mana_points: i32,
    pub max_mana_points: i32,
    pub defense: i32,
    pub gold: u32,
    pub level: u8,
    pub experience: u32,
    pub next_level_experience: Option<u64>,
    /// Five-element Seculorum values when the character can sense them.
    /// `None` models an untrained character or one without magic ability.
    pub seculorum: Option<[i16; 5]>,
    selected_stat: usize,
    /// Hovered stat row index from pointer movement, when any.
    pub hovered_stat: Option<usize>,
    /// Optional display-only status line from the active screen.
    pub status_line: Option<String>,
    open: bool,
}

impl CharacterPanelState {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            stats: [0; 5],
            pending_spent: [0; 5],
            advancement_points: 0,
            hit_points: 0,
            max_hit_points: 0,
            mana_points: 0,
            max_mana_points: 0,
            defense: 0,
            gold: 0,
            level: 1,
            experience: 0,
            next_level_experience: None,
            seculorum: None,
            selected_stat: 0,
            hovered_stat: None,
            status_line: None,
            open: true,
        }
    }

    pub fn with_points(mut self, points: u32) -> Self {
        self.advancement_points = points;
        self
    }

    pub fn with_stats(mut self, stats: [u16; 5]) -> Self {
        self.stats = stats;
        self
    }

    pub fn with_vitals(
        mut self,
        hit_points: i32,
        max_hit_points: i32,
        mana_points: i32,
        max_mana_points: i32,
    ) -> Self {
        self.hit_points = hit_points;
        self.max_hit_points = max_hit_points;
        self.mana_points = mana_points;
        self.max_mana_points = max_mana_points;
        self
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn selected_stat(&self) -> CharacterStat {
        CharacterStat::ALL[self.selected_stat.min(CharacterStat::ALL.len() - 1)]
    }

    /// Selected stat row index in `CharacterStat::ALL` order.
    pub fn selected_index(&self) -> usize {
        self.selected_stat.min(CharacterStat::ALL.len() - 1)
    }

    pub fn select_stat(&mut self, stat: CharacterStat) -> bool {
        self.selected_stat = stat.index();
        true
    }

    pub fn select_index(&mut self, index: usize) -> bool {
        if index < CharacterStat::ALL.len() {
            self.selected_stat = index;
            true
        } else {
            false
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = CharacterStat::ALL.len() as isize;
        self.selected_stat = (self.selected_stat as isize + delta).rem_euclid(len) as usize;
    }

    /// Spend one point on the selected stat.
    pub fn increment_selected(&mut self) -> bool {
        self.increment(self.selected_stat())
    }

    /// Refund one pending point on the selected stat.
    pub fn decrement_selected(&mut self) -> bool {
        self.decrement(self.selected_stat())
    }

    /// Set the hovered stat row from pointer input.
    pub fn hover_stat(&mut self, index: Option<usize>) {
        self.hovered_stat = index.filter(|index| *index < CharacterStat::ALL.len());
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status_line = status;
    }

    pub fn pending_spent(&self, stat: CharacterStat) -> u16 {
        self.pending_spent[stat.index()]
    }

    pub fn can_increment(&self, _stat: CharacterStat) -> bool {
        self.open && self.advancement_points > 0
    }

    pub fn can_decrement(&self, stat: CharacterStat) -> bool {
        self.open && self.pending_spent[stat.index()] > 0
    }

    /// Spend one advancement point on `stat`. Returns `true` on success.
    pub fn increment(&mut self, stat: CharacterStat) -> bool {
        if !self.can_increment(stat) {
            return false;
        }
        self.stats[stat.index()] = self.stats[stat.index()].saturating_add(1);
        self.pending_spent[stat.index()] = self.pending_spent[stat.index()].saturating_add(1);
        self.advancement_points -= 1;
        true
    }

    /// Refund one point spent on `stat` since this panel was opened. Points
    /// locked by an earlier panel visit cannot be removed.
    pub fn decrement(&mut self, stat: CharacterStat) -> bool {
        if !self.can_decrement(stat) {
            return false;
        }
        self.stats[stat.index()] = self.stats[stat.index()].saturating_sub(1);
        self.pending_spent[stat.index()] -= 1;
        self.advancement_points = self.advancement_points.saturating_add(1);
        true
    }

    /// Grant advancement points (game start or level-up).
    pub fn grant_points(&mut self, points: u32) -> u32 {
        self.advancement_points = self.advancement_points.saturating_add(points);
        self.advancement_points
    }

    /// Advance one level if below the manual cap of 41 and grant level-up
    /// points. Returns `true` when a level was gained.
    pub fn level_up(&mut self, points: u32) -> bool {
        if self.level >= MAX_CHARACTER_LEVEL {
            return false;
        }
        self.level += 1;
        self.grant_points(points);
        true
    }

    /// Set the displayed level, clamped to the manual maximum of 41.
    pub fn set_level(&mut self, level: u8) {
        self.level = level.min(MAX_CHARACTER_LEVEL);
    }

    /// Leave the character screen. Spent points become fixed and unspent
    /// points carry forward. Calling this while already closed returns the
    /// current committed snapshot without changing anything.
    pub fn leave_panel(&mut self) -> CharacterPanelCommit {
        let locked_points = self.pending_spent.iter().map(|v| u32::from(*v)).sum();
        self.hovered_stat = None;
        let commit = CharacterPanelCommit {
            stats: self.stats,
            locked_points,
            carried_points: self.advancement_points,
        };
        self.pending_spent = [0; 5];
        self.open = false;
        commit
    }

    /// Reopen the character panel for another spending session.
    pub fn reopen_panel(&mut self) {
        self.pending_spent = [0; 5];
        self.open = true;
    }
}

/// One stat row in the character panel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterStatRowView {
    pub stat: CharacterStat,
    pub label: String,
    pub value: u16,
    pub pending_spent: u16,
    pub selected: bool,
    pub hovered: bool,
    pub can_increment: bool,
    pub can_decrement: bool,
    pub effect: String,
}

/// Renderer-independent character panel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterPanelView {
    pub title: String,
    pub name: String,
    pub stat_rows: Vec<CharacterStatRowView>,
    pub hit_points: i32,
    pub max_hit_points: i32,
    pub hp_text: String,
    pub mana_text: String,
    pub defense: i32,
    pub gold: u32,
    pub level: u8,
    pub max_level: u8,
    pub experience_text: String,
    /// True only when Seculorum can be sensed and displayed.
    pub seculorum_visible: bool,
    /// Formatted Seculorum values when visible.
    pub seculorum_text: Option<String>,
    pub advancement_points: u32,
    pub panel_open: bool,
    pub status_line: Option<String>,
    pub footer: String,
}

pub fn character_panel_view(state: &CharacterPanelState) -> CharacterPanelView {
    let selected = state.selected_stat().index();
    let stat_rows = CharacterStat::ALL
        .iter()
        .map(|stat| CharacterStatRowView {
            stat: *stat,
            label: stat.label().to_owned(),
            value: state.stats[stat.index()],
            pending_spent: state.pending_spent(*stat),
            selected: stat.index() == selected,
            hovered: state.hovered_stat == Some(stat.index()),
            can_increment: state.can_increment(*stat),
            can_decrement: state.can_decrement(*stat),
            effect: stat.effect().to_owned(),
        })
        .collect();
    let experience_text = match state.next_level_experience {
        Some(next) if state.level < MAX_CHARACTER_LEVEL => {
            format!("{} / {next}", state.experience)
        }
        _ => format!("{} (max level)", state.experience),
    };
    let seculorum_text = state.seculorum.map(|values| {
        const ELEMENTS: [&str; 5] = ["Fire", "Earth", "Air", "Water", "Spirit"];
        ELEMENTS
            .iter()
            .zip(values.iter())
            .map(|(label, value)| format!("{label} {value}"))
            .collect::<Vec<_>>()
            .join("  ")
    });
    CharacterPanelView {
        title: "Character".to_owned(),
        name: state.name.clone(),
        stat_rows,
        hit_points: state.hit_points,
        max_hit_points: state.max_hit_points,
        hp_text: format!("{}/{}", state.hit_points, state.max_hit_points),
        mana_text: format!("{}/{}", state.mana_points, state.max_mana_points),
        defense: state.defense,
        gold: state.gold,
        level: state.level.min(MAX_CHARACTER_LEVEL),
        max_level: MAX_CHARACTER_LEVEL,
        experience_text,
        seculorum_visible: seculorum_text.is_some(),
        seculorum_text,
        advancement_points: state.advancement_points,
        panel_open: state.open,
        status_line: state.status_line.clone(),
        footer: "Left/Right: spend/refund  Up/Down: select stat  Esc: leave (locks spending)"
            .to_owned(),
    }
}

// -------------------------------------------------------------------------
// Combo editor (manual printed pages 19-20)
// -------------------------------------------------------------------------

/// Five magical elements used by Seculorum and element action markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MagicElement {
    Fire,
    Earth,
    Air,
    Water,
    Spirit,
}

impl MagicElement {
    pub const ALL: [Self; 5] = [
        Self::Fire,
        Self::Earth,
        Self::Air,
        Self::Water,
        Self::Spirit,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Fire => "fire",
            Self::Earth => "earth",
            Self::Air => "air",
            Self::Water => "water",
            Self::Spirit => "spirit",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fire => "Fire",
            Self::Earth => "Earth",
            Self::Air => "Air",
            Self::Water => "Water",
            Self::Spirit => "Spirit",
        }
    }
}

/// Damage marker shown on combo/action rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DamageMarker {
    Cut,
    Crush,
    Pierce,
}

impl DamageMarker {
    pub const ALL: [Self; 3] = [Self::Cut, Self::Crush, Self::Pierce];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Crush => "crush",
            Self::Pierce => "pierce",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Crush => "Crush",
            Self::Pierce => "Pierce",
        }
    }
}

/// Markers displayed on combo actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionMarker {
    /// Action always requires manual target selection.
    Targeted,
    /// Damage type marker.
    Damage(DamageMarker),
    /// Element marker for spells and some other actions.
    Element(MagicElement),
}

impl ActionMarker {
    pub fn id(&self) -> String {
        match self {
            Self::Targeted => "targeted".to_owned(),
            Self::Damage(damage) => damage.id().to_owned(),
            Self::Element(element) => element.id().to_owned(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Targeted => "Targeted".to_owned(),
            Self::Damage(damage) => damage.label().to_owned(),
            Self::Element(element) => element.label().to_owned(),
        }
    }
}

/// One action entry placed in a combo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboAction {
    pub name: String,
    /// Object that supplies the action; combos may mix carried objects.
    pub object_id: Option<String>,
    pub action_id: Option<i32>,
    pub markers: Vec<ActionMarker>,
}

impl ComboAction {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            object_id: None,
            action_id: None,
            markers: Vec::new(),
        }
    }

    pub fn with_object(mut self, object_id: impl Into<String>) -> Self {
        self.object_id = Some(object_id.into());
        self
    }

    pub fn with_action_id(mut self, action_id: i32) -> Self {
        self.action_id = Some(action_id);
        self
    }

    pub fn with_marker(mut self, marker: ActionMarker) -> Self {
        self.markers.push(marker);
        self
    }

    pub fn with_markers(mut self, markers: impl IntoIterator<Item = ActionMarker>) -> Self {
        self.markers.extend(markers);
        self
    }
}

/// One named combo and its ordered actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboDefinition {
    pub name: String,
    pub actions: Vec<ComboAction>,
    /// Optional action index where looping begins; earlier actions run once.
    pub loop_start: Option<usize>,
}

impl Default for ComboDefinition {
    fn default() -> Self {
        Self::new("Combo1")
    }
}

impl ComboDefinition {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            actions: Vec::new(),
            loop_start: None,
        }
    }
}

/// Error type for combo editor operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComboError {
    MaxActions { max: usize },
    InvalidIndex { index: usize, len: usize },
    EmptyName,
    NameTooLong { max: usize },
    NotRenaming,
    NoCombos,
}

impl fmt::Display for ComboError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxActions { max } => write!(f, "combo already has the maximum of {max} actions"),
            Self::InvalidIndex { index, len } => {
                write!(
                    f,
                    "combo action index {index} is out of range for length {len}"
                )
            }
            Self::EmptyName => write!(f, "combo name cannot be empty"),
            Self::NameTooLong { max } => write!(f, "combo name exceeds {max} characters"),
            Self::NotRenaming => write!(f, "combo is not being renamed"),
            Self::NoCombos => write!(f, "no combo is selected"),
        }
    }
}

impl std::error::Error for ComboError {}

/// Interactive combo editor with multiple combo buttons and rename state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboEditorState {
    combos: Vec<ComboDefinition>,
    current_combo: usize,
    selected_action: Option<usize>,
    name_buffer: Option<String>,
    open: bool,
}

impl Default for ComboEditorState {
    fn default() -> Self {
        Self::single("Combo1")
    }
}

impl ComboEditorState {
    /// Create editor state; an empty combo list receives `Combo1`.
    pub fn new(mut combos: Vec<ComboDefinition>) -> Self {
        if combos.is_empty() {
            combos.push(ComboDefinition::default());
        }
        Self {
            combos,
            current_combo: 0,
            selected_action: None,
            name_buffer: None,
            open: true,
        }
    }

    pub fn single(name: impl Into<String>) -> Self {
        Self::new(vec![ComboDefinition::new(name)])
    }

    pub fn open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        if !open {
            self.name_buffer = None;
        }
    }

    pub fn combo_count(&self) -> usize {
        self.combos.len()
    }

    pub fn combos(&self) -> &[ComboDefinition] {
        &self.combos
    }

    pub fn current_combo_index(&self) -> usize {
        self.current_combo
    }

    pub fn current_combo(&self) -> &ComboDefinition {
        &self.combos[self.current_combo.min(self.combos.len() - 1)]
    }

    fn current_mut(&mut self) -> &mut ComboDefinition {
        let index = self.current_combo.min(self.combos.len() - 1);
        &mut self.combos[index]
    }

    pub fn select_combo(&mut self, index: usize) -> bool {
        if index >= self.combos.len() {
            return false;
        }
        self.current_combo = index;
        self.selected_action = None;
        self.name_buffer = None;
        true
    }

    pub fn cycle_combo(&mut self, delta: isize) -> bool {
        if self.combos.is_empty() {
            return false;
        }
        let len = self.combos.len() as isize;
        self.current_combo = (self.current_combo as isize + delta).rem_euclid(len) as usize;
        self.selected_action = None;
        self.name_buffer = None;
        true
    }

    pub fn add_combo(&mut self, combo: ComboDefinition) -> usize {
        self.combos.push(combo);
        self.combos.len() - 1
    }

    pub fn actions(&self) -> &[ComboAction] {
        &self.current_combo().actions
    }

    pub fn loop_start(&self) -> Option<usize> {
        self.current_combo().loop_start
    }

    pub fn selected_action(&self) -> Option<&ComboAction> {
        let index = self.selected_action?;
        self.actions().get(index)
    }

    pub fn selected_action_index(&self) -> Option<usize> {
        self.selected_action
            .filter(|index| *index < self.actions().len())
    }

    pub fn select_action(&mut self, index: Option<usize>) -> bool {
        match index {
            None => {
                self.selected_action = None;
                true
            }
            Some(index) => {
                if index < self.actions().len() {
                    self.selected_action = Some(index);
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Append an action, enforcing the manual maximum of 15 actions.
    pub fn add_action(&mut self, action: ComboAction) -> Result<usize, ComboError> {
        if self.actions().len() >= MAX_COMBO_ACTIONS {
            return Err(ComboError::MaxActions {
                max: MAX_COMBO_ACTIONS,
            });
        }
        let combo = self.current_mut();
        combo.actions.push(action);
        Ok(combo.actions.len() - 1)
    }

    /// Insert an action at `index`, enforcing the manual maximum of 15.
    pub fn insert_action(
        &mut self,
        index: usize,
        action: ComboAction,
    ) -> Result<usize, ComboError> {
        let len = self.actions().len();
        if index > len {
            return Err(ComboError::InvalidIndex { index, len });
        }
        if len >= MAX_COMBO_ACTIONS {
            return Err(ComboError::MaxActions {
                max: MAX_COMBO_ACTIONS,
            });
        }
        let combo = self.current_mut();
        combo.actions.insert(index, action);
        if let Some(loop_start) = combo.loop_start
            && index <= loop_start
        {
            combo.loop_start = Some(loop_start + 1);
        }
        Ok(index)
    }

    /// Remove one action, keeping an existing loop start attached to the same
    /// remaining action when possible.
    pub fn remove_action(&mut self, index: usize) -> Result<ComboAction, ComboError> {
        let len = self.actions().len();
        if index >= len {
            return Err(ComboError::InvalidIndex { index, len });
        }
        let combo = self.current_mut();
        let removed = combo.actions.remove(index);
        combo.loop_start = match combo.loop_start {
            Some(loop_start) if index < loop_start => Some(loop_start - 1),
            Some(loop_start) if index == loop_start => None,
            other => other,
        };
        let action_len = combo.actions.len();
        self.selected_action = match self.selected_action {
            Some(selected) if selected == index => None,
            Some(selected) if selected > index => Some(selected - 1),
            other => other.filter(|selected| *selected < action_len),
        };
        Ok(removed)
    }

    /// Move an action to another index while keeping the loop anchor on the
    /// original action.
    pub fn move_action(&mut self, from: usize, to: usize) -> Result<(), ComboError> {
        let len = self.actions().len();
        if from >= len {
            return Err(ComboError::InvalidIndex { index: from, len });
        }
        if to >= len {
            return Err(ComboError::InvalidIndex { index: to, len });
        }
        if from == to {
            return Ok(());
        }
        let combo = self.current_mut();
        let loop_start = combo.loop_start;
        let action = combo.actions.remove(from);
        combo.actions.insert(to, action);
        combo.loop_start = loop_start.map(|anchor| {
            if from == anchor {
                to
            } else if from < anchor && to >= anchor {
                anchor - 1
            } else if from > anchor && to <= anchor {
                anchor + 1
            } else {
                anchor
            }
        });
        self.selected_action = match self.selected_action {
            Some(selected) if selected == from => Some(to),
            Some(selected) => {
                if from < selected && to >= selected {
                    Some(selected - 1)
                } else if from > selected && to <= selected {
                    Some(selected + 1)
                } else {
                    Some(selected)
                }
            }
            None => None,
        };
        Ok(())
    }

    /// Set the loop-start action index, or clear it with `None`.
    pub fn set_loop_start(&mut self, index: Option<usize>) -> Result<(), ComboError> {
        if let Some(index) = index {
            let len = self.actions().len();
            if index >= len {
                return Err(ComboError::InvalidIndex { index, len });
            }
        }
        self.current_mut().loop_start = index;
        Ok(())
    }

    /// Toggle the loop button beside one action row.
    pub fn toggle_loop_at(&mut self, index: usize) -> Result<bool, ComboError> {
        let len = self.actions().len();
        if index >= len {
            return Err(ComboError::InvalidIndex { index, len });
        }
        let combo = self.current_mut();
        if combo.loop_start == Some(index) {
            combo.loop_start = None;
            Ok(false)
        } else {
            combo.loop_start = Some(index);
            Ok(true)
        }
    }

    pub fn is_renaming(&self) -> bool {
        self.name_buffer.is_some()
    }

    pub fn name_buffer(&self) -> Option<&str> {
        self.name_buffer.as_deref()
    }

    /// Click the current combo name to start editing it.
    pub fn begin_rename(&mut self) -> bool {
        if !self.open {
            return false;
        }
        self.name_buffer = Some(self.current_combo().name.clone());
        true
    }

    pub fn rename_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        let Some(buffer) = self.name_buffer.as_mut() else {
            return false;
        };
        if buffer.chars().count() >= MAX_COMBO_NAME_LEN {
            return false;
        }
        buffer.push(ch);
        true
    }

    pub fn rename_text(&mut self, text: &str) -> bool {
        let Some(buffer) = self.name_buffer.as_mut() else {
            return false;
        };
        for ch in text.chars() {
            if ch.is_control() {
                continue;
            }
            if buffer.chars().count() >= MAX_COMBO_NAME_LEN {
                return false;
            }
            buffer.push(ch);
        }
        true
    }

    pub fn rename_backspace(&mut self) -> bool {
        self.name_buffer
            .as_mut()
            .is_some_and(|buffer| buffer.pop().is_some())
    }

    pub fn cancel_rename(&mut self) {
        self.name_buffer = None;
    }

    /// Confirm the typed name with Return. Empty names are rejected.
    pub fn confirm_rename(&mut self) -> Result<(), ComboError> {
        let Some(buffer) = self.name_buffer.as_ref() else {
            return Err(ComboError::NotRenaming);
        };
        let name = buffer.trim();
        if name.is_empty() {
            return Err(ComboError::EmptyName);
        }
        if name.chars().count() > MAX_COMBO_NAME_LEN {
            return Err(ComboError::NameTooLong {
                max: MAX_COMBO_NAME_LEN,
            });
        }
        let name = name.to_owned();
        self.current_mut().name = name;
        self.name_buffer = None;
        Ok(())
    }

    /// Directly rename without the typing buffer.
    pub fn rename_to(&mut self, name: &str) -> Result<(), ComboError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(ComboError::EmptyName);
        }
        if trimmed.chars().count() > MAX_COMBO_NAME_LEN {
            return Err(ComboError::NameTooLong {
                max: MAX_COMBO_NAME_LEN,
            });
        }
        self.current_mut().name = trimmed.to_owned();
        Ok(())
    }
}

/// One action row in the combo editor view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboActionView {
    pub index: usize,
    pub name: String,
    pub object_id: Option<String>,
    pub markers: Vec<String>,
    pub marker_ids: Vec<String>,
    pub selected: bool,
    pub loop_start: bool,
}

/// Renderer-independent combo editor view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboEditorView {
    pub title: String,
    pub combo_names: Vec<String>,
    pub current_combo: usize,
    pub name: String,
    pub renaming: bool,
    pub name_buffer: Option<String>,
    pub actions: Vec<ComboActionView>,
    pub loop_start: Option<usize>,
    /// True when a loop line is drawn from the combo bottom to an action.
    pub loop_line_visible: bool,
    pub selected_action: Option<usize>,
    pub max_actions: usize,
    pub footer: String,
}

pub fn combo_editor_view(state: &ComboEditorState) -> ComboEditorView {
    let combo = state.current_combo();
    let actions = combo
        .actions
        .iter()
        .enumerate()
        .map(|(index, action)| ComboActionView {
            index,
            name: action.name.clone(),
            object_id: action.object_id.clone(),
            markers: action.markers.iter().map(ActionMarker::label).collect(),
            marker_ids: action.markers.iter().map(ActionMarker::id).collect(),
            selected: state.selected_action == Some(index),
            loop_start: combo.loop_start == Some(index),
        })
        .collect();
    ComboEditorView {
        title: "Combo".to_owned(),
        combo_names: state
            .combos
            .iter()
            .map(|combo| combo.name.clone())
            .collect(),
        current_combo: state.current_combo_index(),
        name: combo.name.clone(),
        renaming: state.is_renaming(),
        name_buffer: state.name_buffer().map(str::to_owned),
        actions,
        loop_start: combo.loop_start,
        loop_line_visible: combo.loop_start.is_some(),
        selected_action: state.selected_action_index(),
        max_actions: MAX_COMBO_ACTIONS,
        footer: "Click name to rename  RMB action to edit  Click loop beside action  Esc: back"
            .to_owned(),
    }
}

// -------------------------------------------------------------------------
// Action sidebar (manual printed pages 10-11)
// -------------------------------------------------------------------------

/// The six manual action-sidebar object categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SidebarCategory {
    PotionsScrolls,
    MagicBooks,
    RangedWeapons,
    MeleeWeapons,
    Food,
    Miscellaneous,
}

impl SidebarCategory {
    pub const ALL: [Self; 6] = [
        Self::PotionsScrolls,
        Self::MagicBooks,
        Self::RangedWeapons,
        Self::MeleeWeapons,
        Self::Food,
        Self::Miscellaneous,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::PotionsScrolls => 0,
            Self::MagicBooks => 1,
            Self::RangedWeapons => 2,
            Self::MeleeWeapons => 3,
            Self::Food => 4,
            Self::Miscellaneous => 5,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::PotionsScrolls => "potions_scrolls",
            Self::MagicBooks => "magic_books",
            Self::RangedWeapons => "ranged_weapons",
            Self::MeleeWeapons => "melee_weapons",
            Self::Food => "food",
            Self::Miscellaneous => "miscellaneous",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PotionsScrolls => "Potions/Scrolls",
            Self::MagicBooks => "Magic Books",
            Self::RangedWeapons => "Ranged Weapons",
            Self::MeleeWeapons => "Melee Weapons",
            Self::Food => "Food",
            Self::Miscellaneous => "Miscellaneous",
        }
    }

    /// Approximate mapping from the existing item class byte to a sidebar
    /// category. Magic books have no distinct `ItemClass`, so they return
    /// `None` here.
    pub const fn from_item_class(class: ItemClass) -> Option<Self> {
        match class {
            ItemClass::PotionScrollBomb => Some(Self::PotionsScrolls),
            ItemClass::Bow => Some(Self::RangedWeapons),
            ItemClass::MeleeWeapon => Some(Self::MeleeWeapons),
            ItemClass::FoodHerbMushroom => Some(Self::Food),
            ItemClass::KeyQuestWand => Some(Self::Miscellaneous),
            ItemClass::None | ItemClass::Other(_) => None,
        }
    }

    /// Category selected by a manual action-key or `None`.
    pub const fn from_input_action(action: InputAction) -> Option<Self> {
        match action {
            InputAction::SelectPotionsScrolls => Some(Self::PotionsScrolls),
            InputAction::SelectMagicBooks => Some(Self::MagicBooks),
            InputAction::SelectRangedWeapons => Some(Self::RangedWeapons),
            InputAction::SelectMeleeWeapons => Some(Self::MeleeWeapons),
            InputAction::SelectFood => Some(Self::Food),
            InputAction::SelectMiscellaneous => Some(Self::Miscellaneous),
            _ => None,
        }
    }
}

/// One action shown in the object action list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarAction {
    pub name: String,
    pub markers: Vec<ActionMarker>,
    /// Greyed out when unavailable (for example insufficient mana).
    pub enabled: bool,
    /// Decoded `actions.dat` action ID backing this sidebar row.
    pub action_id: Option<i32>,
    /// Object definition ID that supplies the action.
    pub object_id: Option<String>,
}

impl SidebarAction {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            markers: Vec::new(),
            enabled: true,
            action_id: None,
            object_id: None,
        }
    }

    pub fn with_markers(mut self, markers: impl IntoIterator<Item = ActionMarker>) -> Self {
        self.markers.extend(markers);
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_action_id(mut self, action_id: i32) -> Self {
        self.action_id = Some(action_id);
        self
    }

    pub fn with_object_id(mut self, object_id: impl Into<String>) -> Self {
        self.object_id = Some(object_id.into());
        self
    }

    /// Convert this sidebar row into a combo action carrying its markers.
    pub fn to_combo_action(&self) -> ComboAction {
        ComboAction {
            name: self.name.clone(),
            object_id: self.object_id.clone(),
            action_id: self.action_id,
            markers: self.markers.clone(),
        }
    }
}

/// One selectable object in a sidebar category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarObject {
    pub name: String,
    actions: Vec<SidebarAction>,
}

/// Error type for action-sidebar invariants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarError {
    TooManyActions { object: String, max: usize },
    InvalidIndex { index: usize, len: usize },
}

impl fmt::Display for SidebarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyActions { object, max } => {
                write!(f, "object '{object}' exceeds the maximum of {max} actions")
            }
            Self::InvalidIndex { index, len } => {
                write!(f, "sidebar index {index} is out of range for length {len}")
            }
        }
    }
}

impl std::error::Error for SidebarError {}

impl SidebarObject {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            actions: Vec::new(),
        }
    }

    pub fn try_with_actions(
        name: impl Into<String>,
        actions: Vec<SidebarAction>,
    ) -> Result<Self, SidebarError> {
        let mut object = Self::new(name);
        object.set_actions(actions)?;
        Ok(object)
    }

    pub fn actions(&self) -> &[SidebarAction] {
        &self.actions
    }

    pub fn set_actions(&mut self, actions: Vec<SidebarAction>) -> Result<(), SidebarError> {
        if actions.len() > MAX_ACTIONS_PER_OBJECT {
            return Err(SidebarError::TooManyActions {
                object: self.name.clone(),
                max: MAX_ACTIONS_PER_OBJECT,
            });
        }
        self.actions = actions;
        Ok(())
    }

    pub fn add_action(&mut self, action: SidebarAction) -> Result<usize, SidebarError> {
        if self.actions.len() >= MAX_ACTIONS_PER_OBJECT {
            return Err(SidebarError::TooManyActions {
                object: self.name.clone(),
                max: MAX_ACTIONS_PER_OBJECT,
            });
        }
        self.actions.push(action);
        Ok(self.actions.len() - 1)
    }
}

/// Action sidebar state: category, current object, current action, combos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSidebarState {
    objects: BTreeMap<SidebarCategory, Vec<SidebarObject>>,
    selected_category: SidebarCategory,
    object_index: usize,
    current_action: usize,
    hovered_action: Option<usize>,
    combos: Vec<String>,
    selected_combo: Option<usize>,
}

impl Default for ActionSidebarState {
    fn default() -> Self {
        Self {
            objects: BTreeMap::new(),
            selected_category: SidebarCategory::PotionsScrolls,
            object_index: 0,
            current_action: 0,
            hovered_action: None,
            combos: Vec::new(),
            selected_combo: None,
        }
    }
}

impl ActionSidebarState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_objects(&mut self, category: SidebarCategory, objects: Vec<SidebarObject>) {
        self.objects.insert(category, objects);
        self.clamp_selection();
    }

    /// Replace all category object lists while preserving the selected
    /// category, the current object by name when possible, and the current
    /// action index. Used to refresh the live sidebar after inventory changes.
    pub fn replace_objects(&mut self, mut objects: BTreeMap<SidebarCategory, Vec<SidebarObject>>) {
        let previous_object = self.current_object().map(|object| object.name.clone());
        let previous_object_index = self.object_index;
        let previous_action = self.current_action;
        for category in SidebarCategory::ALL {
            objects.entry(category).or_default();
        }
        self.objects = objects;
        let list_len = self.objects(self.selected_category).len();
        if list_len == 0 {
            self.object_index = 0;
            self.current_action = 0;
            self.hovered_action = None;
            return;
        }
        if let Some(name) = previous_object.as_deref() {
            if let Some(index) = self
                .objects(self.selected_category)
                .iter()
                .position(|object| object.name == name)
            {
                self.object_index = index;
            } else {
                self.object_index = previous_object_index.min(list_len - 1);
            }
        } else {
            self.object_index = previous_object_index.min(list_len - 1);
        }
        let action_len = self.current_object().map(|o| o.actions.len()).unwrap_or(0);
        if action_len == 0 {
            self.current_action = 0;
            self.hovered_action = None;
        } else {
            self.current_action = previous_action.min(action_len - 1);
            if let Some(hovered) = self.hovered_action {
                self.hovered_action = (hovered < action_len).then_some(hovered);
            }
        }
    }

    pub fn add_object(&mut self, category: SidebarCategory, object: SidebarObject) -> usize {
        let list = self.objects.entry(category).or_default();
        list.push(object);
        list.len() - 1
    }

    pub fn objects(&self, category: SidebarCategory) -> &[SidebarObject] {
        self.objects
            .get(&category)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn selected_category(&self) -> SidebarCategory {
        self.selected_category
    }

    pub fn select_category(&mut self, category: SidebarCategory) -> bool {
        let changed = self.selected_category != category;
        self.selected_category = category;
        self.object_index = 0;
        self.current_action = 0;
        self.hovered_action = None;
        changed
    }

    pub fn select_category_index(&mut self, index: usize) -> bool {
        let Some(category) = SidebarCategory::ALL.get(index).copied() else {
            return false;
        };
        self.select_category(category);
        true
    }

    /// Select a category from one of the manual category-selection actions.
    pub fn select_category_for_action(&mut self, action: InputAction) -> bool {
        let Some(category) = SidebarCategory::from_input_action(action) else {
            return false;
        };
        self.select_category(category);
        true
    }

    pub fn object_index(&self) -> usize {
        self.object_index
    }

    pub fn select_object(&mut self, index: usize) -> bool {
        let len = self.objects(self.selected_category).len();
        if index >= len {
            return false;
        }
        if self.object_index != index {
            self.object_index = index;
            self.current_action = 0;
            self.hovered_action = None;
        }
        true
    }

    /// Cycle objects within the active category with wrapping.
    pub fn cycle_object(&mut self, delta: isize) -> bool {
        let len = self.objects(self.selected_category).len();
        if len == 0 {
            return false;
        }
        let len_isize = len as isize;
        self.object_index = (self.object_index as isize + delta).rem_euclid(len_isize) as usize;
        self.current_action = 0;
        self.hovered_action = None;
        true
    }

    pub fn current_object(&self) -> Option<&SidebarObject> {
        self.objects(self.selected_category).get(self.object_index)
    }

    pub fn current_object_index(&self) -> Option<usize> {
        self.current_object().map(|_| self.object_index)
    }

    pub fn current_actions(&self) -> &[SidebarAction] {
        self.current_object()
            .map(SidebarObject::actions)
            .unwrap_or(&[])
    }

    pub fn current_action_index(&self) -> Option<usize> {
        (self.current_action < self.current_actions().len()).then_some(self.current_action)
    }

    /// Currently highlighted (blue) action and default combat action.
    pub fn current_action(&self) -> Option<&SidebarAction> {
        self.current_actions().get(self.current_action)
    }

    pub fn select_action(&mut self, index: usize) -> bool {
        if index >= self.current_actions().len() {
            return false;
        }
        self.current_action = index;
        true
    }

    pub fn hover_action(&mut self, index: Option<usize>) {
        self.hovered_action = index.filter(|index| *index < self.current_actions().len());
    }

    pub fn hovered_action(&self) -> Option<usize> {
        self.hovered_action
    }

    pub fn add_action_to_current(&mut self, action: SidebarAction) -> Result<usize, SidebarError> {
        let category = self.selected_category;
        let object_index = self.object_index;
        let len = self.objects(category).len();
        if object_index >= len {
            return Err(SidebarError::InvalidIndex {
                index: object_index,
                len,
            });
        }
        self.objects
            .get_mut(&category)
            .and_then(|objects| objects.get_mut(object_index))
            .expect("object index checked above")
            .add_action(action)
    }

    /// Activate one of the five action slots (Q/W/E/R/T mapping). Selects the
    /// slot when present and returns `true` only when the action is enabled.
    pub fn activate_action_slot(&mut self, slot: usize) -> bool {
        if slot >= ACTION_SLOT_COUNT || slot >= self.current_actions().len() {
            return false;
        }
        self.current_action = slot;
        self.current_actions()[slot].enabled
    }

    pub fn set_combos(&mut self, combos: Vec<String>) {
        self.combos = combos;
        if self
            .selected_combo
            .is_some_and(|index| index >= self.combos.len())
        {
            self.selected_combo = None;
        }
    }

    pub fn combos(&self) -> &[String] {
        &self.combos
    }

    pub fn select_combo(&mut self, index: usize) -> bool {
        if index >= self.combos.len() {
            return false;
        }
        self.selected_combo = Some(index);
        true
    }

    pub fn selected_combo(&self) -> Option<usize> {
        self.selected_combo
    }

    pub fn selected_combo_name(&self) -> Option<&str> {
        self.selected_combo
            .and_then(|index| self.combos.get(index).map(String::as_str))
    }

    /// Activate a combo button (`1..=9, 0` mapped to indices `0..=9`). Combos
    /// are usable only in combat.
    pub fn activate_combo(&mut self, button: usize, in_combat: bool) -> bool {
        if !in_combat || button >= COMBO_BUTTON_COUNT || button >= self.combos.len() {
            return false;
        }
        self.selected_combo = Some(button);
        true
    }

    /// Cancel a pending targeted action (RMB over the action sidebar).
    pub fn cancel_target_action(&mut self) -> bool {
        self.hovered_action = None;
        true
    }

    fn clamp_selection(&mut self) {
        let len = self.objects(self.selected_category).len();
        if len == 0 {
            self.object_index = 0;
            self.current_action = 0;
            self.hovered_action = None;
        } else {
            self.object_index = self.object_index.min(len - 1);
            let action_len = self.current_actions().len();
            if action_len == 0 {
                self.current_action = 0;
                self.hovered_action = None;
            } else {
                self.current_action = self.current_action.min(action_len - 1);
                if let Some(hovered) = self.hovered_action {
                    self.hovered_action = (hovered < action_len).then_some(hovered);
                }
            }
        }
    }
}

/// One category tab in the sidebar view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarCategoryView {
    pub category: SidebarCategory,
    pub label: String,
    pub selected: bool,
    pub object_count: usize,
}

/// One object arrow entry in the current category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarObjectView {
    pub index: usize,
    pub name: String,
    pub action_count: usize,
    pub current: bool,
}

/// One action row in the sidebar's action list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarActionView {
    pub index: usize,
    pub name: String,
    pub markers: Vec<String>,
    pub selected: bool,
    pub hovered: bool,
    pub enabled: bool,
}

/// One combo row in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarComboView {
    pub index: usize,
    pub label: String,
    pub selected: bool,
}

/// Renderer-independent action sidebar view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSidebarView {
    pub title: String,
    pub categories: Vec<SidebarCategoryView>,
    pub current_category: SidebarCategory,
    pub objects: Vec<SidebarObjectView>,
    pub current_object: Option<String>,
    pub actions: Vec<SidebarActionView>,
    pub current_action: Option<usize>,
    pub combos: Vec<SidebarComboView>,
    pub selected_combo: Option<usize>,
    pub max_actions_per_object: usize,
    pub footer: String,
}

pub fn action_sidebar_view(state: &ActionSidebarState) -> ActionSidebarView {
    let category = state.selected_category();
    let categories = SidebarCategory::ALL
        .iter()
        .map(|category| SidebarCategoryView {
            category: *category,
            label: category.label().to_owned(),
            selected: *category == state.selected_category(),
            object_count: state.objects(*category).len(),
        })
        .collect();
    let objects = state
        .objects(category)
        .iter()
        .enumerate()
        .map(|(index, object)| SidebarObjectView {
            index,
            name: object.name.clone(),
            action_count: object.actions.len(),
            current: index == state.object_index(),
        })
        .collect();
    let actions = state
        .current_actions()
        .iter()
        .enumerate()
        .map(|(index, action)| SidebarActionView {
            index,
            name: action.name.clone(),
            markers: action.markers.iter().map(ActionMarker::label).collect(),
            selected: state.current_action_index() == Some(index),
            hovered: state.hovered_action() == Some(index),
            enabled: action.enabled,
        })
        .collect();
    let combos = state
        .combos()
        .iter()
        .enumerate()
        .map(|(index, name)| SidebarComboView {
            index,
            label: name.clone(),
            selected: state.selected_combo() == Some(index),
        })
        .collect();
    ActionSidebarView {
        title: "Actions".to_owned(),
        categories,
        current_category: category,
        objects,
        current_object: state.current_object().map(|object| object.name.clone()),
        actions,
        current_action: state.current_action_index(),
        combos,
        selected_combo: state.selected_combo(),
        max_actions_per_object: MAX_ACTIONS_PER_OBJECT,
        footer: "Insert..PageDown: categories  =/-: cycle object  Q/W/E/R/T: action slot"
            .to_owned(),
    }
}

// -------------------------------------------------------------------------
// Save / load flow (manual printed page 7)
// -------------------------------------------------------------------------

/// Save or load screen mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveLoadMode {
    Load,
    Save,
}

/// One save/load screen row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoadSlot {
    pub label: String,
    pub name: String,
    pub detail: String,
}

impl SaveLoadSlot {
    pub fn new(label: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            name: name.into(),
            detail: String::new(),
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}

/// Confirmation prompt kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaveLoadPrompt {
    LoadGame,
    SaveGame,
}

impl SaveLoadPrompt {
    pub const fn text(self) -> &'static str {
        match self {
            Self::LoadGame => "Load game: Yes / No",
            Self::SaveGame => "Save game: Yes / No",
        }
    }
}

/// Active Yes/No confirmation box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoadConfirmation {
    pub prompt: SaveLoadPrompt,
    pub slot: usize,
    /// Typed save name for [`SaveLoadPrompt::SaveGame`]; `None` for loads.
    pub name: Option<String>,
    pub yes_selected: bool,
}

/// Current stage of the save/load flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveLoadStage {
    Browsing,
    EnteringName { slot: usize, name: String },
    Confirming(SaveLoadConfirmation),
}

/// Outcome returned by a save/load flow transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveLoadOutcome {
    None,
    NameRequired,
    PromptOpened,
    NameEntryStarted { slot: usize },
    LoadRequested { slot: usize },
    SaveRequested { slot: usize, name: String },
    Declined,
    Closed,
}

/// State machine for the manual load/save confirmation flows.
///
/// Load: activate a slot -> Yes/No confirmation -> Yes requests a load, No
/// returns to the save/load screen.
/// Save: activate a slot -> type a name and press Return -> Yes/No confirmation
/// -> Yes requests a save with that name, No skips writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoadFlowState {
    mode: SaveLoadMode,
    slots: Vec<SaveLoadSlot>,
    selected: usize,
    hovered: Option<usize>,
    stage: SaveLoadStage,
}

impl SaveLoadFlowState {
    pub fn new(mode: SaveLoadMode, slots: Vec<SaveLoadSlot>) -> Self {
        Self {
            mode,
            slots,
            selected: 0,
            hovered: None,
            stage: SaveLoadStage::Browsing,
        }
    }

    pub fn new_load(slots: Vec<SaveLoadSlot>) -> Self {
        Self::new(SaveLoadMode::Load, slots)
    }

    pub fn new_save(slots: Vec<SaveLoadSlot>) -> Self {
        Self::new(SaveLoadMode::Save, slots)
    }

    pub fn mode(&self) -> SaveLoadMode {
        self.mode
    }

    pub fn slots(&self) -> &[SaveLoadSlot] {
        &self.slots
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn hovered_index(&self) -> Option<usize> {
        self.hovered
    }

    pub fn stage(&self) -> &SaveLoadStage {
        &self.stage
    }

    pub fn confirmation(&self) -> Option<&SaveLoadConfirmation> {
        match &self.stage {
            SaveLoadStage::Confirming(confirmation) => Some(confirmation),
            _ => None,
        }
    }

    pub fn name_buffer(&self) -> Option<&str> {
        match &self.stage {
            SaveLoadStage::EnteringName { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn select_index(&mut self, index: usize) -> bool {
        if index >= self.slots.len() {
            return false;
        }
        self.selected = index;
        true
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.slots.is_empty() {
            return;
        }
        let len = self.slots.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
    }

    pub fn hover_index(&mut self, index: Option<usize>) {
        self.hovered = index.filter(|index| *index < self.slots.len());
    }

    pub fn activate_selected(&mut self) -> SaveLoadOutcome {
        self.click_slot(self.selected)
    }

    /// Click a save/load row.
    pub fn click_slot(&mut self, index: usize) -> SaveLoadOutcome {
        if index >= self.slots.len() {
            return SaveLoadOutcome::None;
        }
        self.selected = index;
        match self.mode {
            SaveLoadMode::Load => {
                self.stage = SaveLoadStage::Confirming(SaveLoadConfirmation {
                    prompt: SaveLoadPrompt::LoadGame,
                    slot: index,
                    name: None,
                    yes_selected: true,
                });
                SaveLoadOutcome::PromptOpened
            }
            SaveLoadMode::Save => {
                self.stage = SaveLoadStage::EnteringName {
                    slot: index,
                    name: String::new(),
                };
                SaveLoadOutcome::NameEntryStarted { slot: index }
            }
        }
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        let SaveLoadStage::EnteringName { name, .. } = &mut self.stage else {
            return false;
        };
        if name.chars().count() >= MAX_SAVE_NAME_LEN {
            return false;
        }
        name.push(ch);
        true
    }

    pub fn type_text(&mut self, text: &str) -> bool {
        let mut any = false;
        for ch in text.chars() {
            any |= self.type_char(ch);
        }
        any
    }

    pub fn backspace(&mut self) -> bool {
        let SaveLoadStage::EnteringName { name, .. } = &mut self.stage else {
            return false;
        };
        name.pop().is_some()
    }

    /// Return key while entering a save name.
    pub fn submit_name(&mut self) -> SaveLoadOutcome {
        let SaveLoadStage::EnteringName { slot, name } = &self.stage else {
            return SaveLoadOutcome::None;
        };
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return SaveLoadOutcome::NameRequired;
        }
        let slot = *slot;
        let name = trimmed.to_owned();
        self.stage = SaveLoadStage::Confirming(SaveLoadConfirmation {
            prompt: SaveLoadPrompt::SaveGame,
            slot,
            name: Some(name),
            yes_selected: true,
        });
        SaveLoadOutcome::PromptOpened
    }

    pub fn set_yes_selected(&mut self, yes: bool) -> bool {
        let Some(confirmation) = self.confirmation_mut() else {
            return false;
        };
        confirmation.yes_selected = yes;
        true
    }

    pub fn toggle_choice(&mut self) -> bool {
        let Some(confirmation) = self.confirmation_mut() else {
            return false;
        };
        confirmation.yes_selected = !confirmation.yes_selected;
        true
    }

    fn confirmation_mut(&mut self) -> Option<&mut SaveLoadConfirmation> {
        match &mut self.stage {
            SaveLoadStage::Confirming(confirmation) => Some(confirmation),
            _ => None,
        }
    }

    /// Confirm the current Yes/No box.
    pub fn confirm(&mut self) -> SaveLoadOutcome {
        let SaveLoadStage::Confirming(confirmation) =
            std::mem::replace(&mut self.stage, SaveLoadStage::Browsing)
        else {
            return SaveLoadOutcome::None;
        };
        if !confirmation.yes_selected {
            return SaveLoadOutcome::Declined;
        }
        match confirmation.prompt {
            SaveLoadPrompt::LoadGame => SaveLoadOutcome::LoadRequested {
                slot: confirmation.slot,
            },
            SaveLoadPrompt::SaveGame => SaveLoadOutcome::SaveRequested {
                slot: confirmation.slot,
                name: confirmation.name.unwrap_or_default(),
            },
        }
    }

    pub fn confirm_yes(&mut self) -> SaveLoadOutcome {
        self.set_yes_selected(true);
        self.confirm()
    }

    pub fn confirm_no(&mut self) -> SaveLoadOutcome {
        self.set_yes_selected(false);
        self.confirm()
    }

    /// Back/Escape: close while browsing, return to the row list from a name
    /// entry or confirmation prompt.
    pub fn back(&mut self) -> SaveLoadOutcome {
        match &self.stage {
            SaveLoadStage::Browsing => SaveLoadOutcome::Closed,
            SaveLoadStage::EnteringName { .. } => {
                self.stage = SaveLoadStage::Browsing;
                SaveLoadOutcome::None
            }
            SaveLoadStage::Confirming(_) => {
                self.stage = SaveLoadStage::Browsing;
                SaveLoadOutcome::Declined
            }
        }
    }
}

/// One save/load row in the view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoadRowView {
    pub label: String,
    pub name: String,
    pub detail: String,
    pub selected: bool,
    pub hovered: bool,
}

/// Confirmation box view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoadConfirmationView {
    pub prompt: String,
    pub slot: usize,
    pub name: Option<String>,
    pub yes_selected: bool,
}

/// Renderer-independent save/load view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveLoadFlowView {
    pub title: String,
    pub mode: SaveLoadMode,
    pub rows: Vec<SaveLoadRowView>,
    pub selected: usize,
    pub name_entry: Option<String>,
    pub confirmation: Option<SaveLoadConfirmationView>,
    pub footer: String,
}

pub fn save_load_flow_view(state: &SaveLoadFlowState) -> SaveLoadFlowView {
    let rows = state
        .slots()
        .iter()
        .enumerate()
        .map(|(index, slot)| SaveLoadRowView {
            label: slot.label.clone(),
            name: slot.name.clone(),
            detail: slot.detail.clone(),
            selected: index == state.selected_index(),
            hovered: state.hovered_index() == Some(index),
        })
        .collect();
    let (name_entry, confirmation) = match state.stage() {
        SaveLoadStage::Browsing => (None, None),
        SaveLoadStage::EnteringName { name, .. } => (Some(name.clone()), None),
        SaveLoadStage::Confirming(conf) => (
            None,
            Some(SaveLoadConfirmationView {
                prompt: conf.prompt.text().to_owned(),
                slot: conf.slot,
                name: conf.name.clone(),
                yes_selected: conf.yes_selected,
            }),
        ),
    };
    SaveLoadFlowView {
        title: match state.mode() {
            SaveLoadMode::Load => "Load Game".to_owned(),
            SaveLoadMode::Save => "Save Game".to_owned(),
        },
        mode: state.mode(),
        rows,
        selected: state.selected_index(),
        name_entry,
        confirmation,
        footer: match state.mode() {
            SaveLoadMode::Load => "Click a save row to confirm  Esc: back".to_owned(),
            SaveLoadMode::Save => "Click a slot, type a name, press Return  Esc: back".to_owned(),
        },
    }
}

// -------------------------------------------------------------------------
// Cursor states (manual printed pages 9-10)
// -------------------------------------------------------------------------

/// The seven cursor kinds from the manual. Target actions have animated and
/// still visual states represented by [`CursorState::target_valid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum CursorKind {
    #[default]
    Normal,
    Cutscene,
    InteractObject,
    PickupItem,
    Talk,
    Fight,
    TargetAction,
}

impl CursorKind {
    pub const ALL: [Self; 7] = [
        Self::Normal,
        Self::Cutscene,
        Self::InteractObject,
        Self::PickupItem,
        Self::Talk,
        Self::Fight,
        Self::TargetAction,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Cutscene => "cutscene",
            Self::InteractObject => "interact_object",
            Self::PickupItem => "pickup_item",
            Self::Talk => "talk",
            Self::Fight => "fight",
            Self::TargetAction => "target_action",
        }
    }
}

/// Cursor state, including the animated/still target visual distinction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CursorState {
    pub kind: CursorKind,
    pub target_valid: bool,
}

impl CursorState {
    pub const fn normal() -> Self {
        Self {
            kind: CursorKind::Normal,
            target_valid: false,
        }
    }

    pub const fn cutscene() -> Self {
        Self {
            kind: CursorKind::Cutscene,
            target_valid: false,
        }
    }

    pub const fn interact_object() -> Self {
        Self {
            kind: CursorKind::InteractObject,
            target_valid: false,
        }
    }

    pub const fn pickup_item() -> Self {
        Self {
            kind: CursorKind::PickupItem,
            target_valid: false,
        }
    }

    pub const fn talk() -> Self {
        Self {
            kind: CursorKind::Talk,
            target_valid: false,
        }
    }

    pub const fn fight() -> Self {
        Self {
            kind: CursorKind::Fight,
            target_valid: false,
        }
    }

    /// Target-action cursor: `valid` renders animated, `false` renders still.
    pub const fn target(valid: bool) -> Self {
        Self {
            kind: CursorKind::TargetAction,
            target_valid: valid,
        }
    }

    pub const fn is_target_action(&self) -> bool {
        matches!(self.kind, CursorKind::TargetAction)
    }

    /// Animated target cursor for a valid target.
    pub const fn is_animated(&self) -> bool {
        self.is_target_action() && self.target_valid
    }

    /// Still target cursor for an invalid target or empty world spot.
    pub const fn is_still(&self) -> bool {
        self.is_target_action() && !self.target_valid
    }

    pub fn id(&self) -> &'static str {
        match self.kind {
            CursorKind::TargetAction if self.target_valid => "target_action.animated",
            CursorKind::TargetAction => "target_action.still",
            other => other.id(),
        }
    }

    /// Whether a left click carries a world/target action.
    pub const fn world_click_enabled(&self) -> bool {
        !matches!(self.kind, CursorKind::Cutscene)
    }

    /// A target action executes only on a valid target.
    pub const fn executes_target_on_click(&self) -> bool {
        self.is_animated()
    }
}

/// What the pointer is hovering over in the game view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HoverTarget {
    None,
    UsableObject,
    PickableItem,
    TalkableCharacter,
    AttackableCharacter,
}

/// Inputs used to resolve a cursor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CursorContext {
    pub cutscene: bool,
    pub hover: HoverTarget,
    pub target_action_active: bool,
    pub target_valid: bool,
}

impl CursorContext {
    pub fn resolve(&self) -> CursorState {
        if self.cutscene {
            return CursorState::cutscene();
        }
        if self.target_action_active {
            return CursorState::target(self.target_valid);
        }
        match self.hover {
            HoverTarget::None => CursorState::normal(),
            HoverTarget::UsableObject => CursorState::interact_object(),
            HoverTarget::PickableItem => CursorState::pickup_item(),
            HoverTarget::TalkableCharacter => CursorState::talk(),
            HoverTarget::AttackableCharacter => CursorState::fight(),
        }
    }
}

/// Stateful cursor controller used by the game loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CursorController {
    state: CursorState,
    target_action_active: bool,
    target_valid: bool,
}

impl CursorController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> CursorState {
        self.state
    }

    pub fn target_action_active(&self) -> bool {
        self.target_action_active
    }

    pub fn set_target_action(&mut self, active: bool, valid: bool) -> CursorState {
        self.target_action_active = active;
        self.target_valid = valid;
        self.state = CursorState::target(valid);
        if !active {
            self.state = CursorState::normal();
        }
        self.state
    }

    pub fn update(
        &mut self,
        cutscene: bool,
        hover: HoverTarget,
        target_valid: bool,
    ) -> CursorState {
        self.target_valid = target_valid;
        self.state = CursorContext {
            cutscene,
            hover,
            target_action_active: self.target_action_active,
            target_valid,
        }
        .resolve();
        self.state
    }

    /// RMB over the action sidebar cancels a pending targeted action.
    pub fn cancel_target_action(&mut self, cutscene: bool, hover: HoverTarget) -> CursorState {
        self.target_action_active = false;
        self.update(cutscene, hover, false)
    }
}

/// What a primary mouse click does in a cursor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorClickAction {
    MoveToLocation,
    Disabled,
    InteractObject,
    PickupItem,
    TalkToCharacter,
    AttackCharacter,
    ExecuteTarget,
    BlockedInvalidTarget,
}

impl CursorState {
    /// Click semantics for this cursor state (manual pages 9-10).
    pub const fn click_action(&self) -> CursorClickAction {
        match self.kind {
            CursorKind::Normal => CursorClickAction::MoveToLocation,
            CursorKind::Cutscene => CursorClickAction::Disabled,
            CursorKind::InteractObject => CursorClickAction::InteractObject,
            CursorKind::PickupItem => CursorClickAction::PickupItem,
            CursorKind::Talk => CursorClickAction::TalkToCharacter,
            CursorKind::Fight => CursorClickAction::AttackCharacter,
            CursorKind::TargetAction if self.target_valid => CursorClickAction::ExecuteTarget,
            CursorKind::TargetAction => CursorClickAction::BlockedInvalidTarget,
        }
    }
}

/// Which consumer owns a primary (left) mouse press before world routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PrimaryClickIntent {
    /// Dialogue choice menu consumes the click by row hit test.
    DialogueChoice,
    /// Active spoken dialogue line consumes the click to advance/skip speech.
    AdvanceSpeech,
    /// No dialogue owns the click; dispatch the cursor's world action.
    World(CursorClickAction),
}

/// Resolve primary-click priority. Dialogue choice menus win first, then active
/// speech, then the world cursor state (including cutscene suppression).
pub const fn primary_click_intent(
    dialogue_menu_active: bool,
    dialogue_speaking: bool,
    cursor: CursorState,
) -> PrimaryClickIntent {
    if dialogue_menu_active {
        PrimaryClickIntent::DialogueChoice
    } else if dialogue_speaking {
        PrimaryClickIntent::AdvanceSpeech
    } else {
        PrimaryClickIntent::World(cursor.click_action())
    }
}

// -------------------------------------------------------------------------
// Journal (manual printed pages 16-17)
// -------------------------------------------------------------------------

/// One journal quest entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub id: String,
    pub title: String,
    pub body: String,
    pub completed: bool,
}

impl JournalEntry {
    pub fn new(id: impl Into<String>, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            completed: false,
        }
    }

    pub fn completed(mut self) -> Self {
        self.completed = true;
        self
    }
}

/// Journal list/detail state with completed strike-through and bookmark return.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct JournalPanelState {
    entries: Vec<JournalEntry>,
    selected: usize,
    detail_open: bool,
}

impl JournalPanelState {
    pub fn new(entries: Vec<JournalEntry>) -> Self {
        Self {
            entries,
            selected: 0,
            detail_open: false,
        }
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn select_index(&mut self, index: usize) -> bool {
        if index >= self.entries.len() {
            return false;
        }
        self.selected = index;
        true
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.entries.is_empty() {
            return;
        }
        let len = self.entries.len() as isize;
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
    }

    /// Add an entry or update one with the same id in place. Description
    /// updates preserve list order.
    pub fn add_or_update(&mut self, entry: JournalEntry) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|existing| existing.id.eq_ignore_ascii_case(&entry.id))
        {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    pub fn update_body(&mut self, id: &str, body: impl Into<String>) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
        else {
            return false;
        };
        entry.body = body.into();
        true
    }

    pub fn set_completed(&mut self, id: &str, completed: bool) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
        else {
            return false;
        };
        entry.completed = completed;
        true
    }

    pub fn is_detail_open(&self) -> bool {
        self.detail_open
    }

    /// Click a quest row to show its detailed description.
    pub fn open_selected(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.detail_open = true;
        true
    }

    pub fn open_entry(&mut self, id: &str) -> bool {
        let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.id.eq_ignore_ascii_case(id))
        else {
            return false;
        };
        self.selected = index;
        self.detail_open = true;
        true
    }

    pub fn open_entry_index(&mut self, index: usize) -> bool {
        if index >= self.entries.len() {
            return false;
        }
        self.selected = index;
        self.detail_open = true;
        true
    }

    /// Click the bookmark at top-left to return to the quest list.
    pub fn bookmark_back(&mut self) -> bool {
        let was_open = self.detail_open;
        self.detail_open = false;
        was_open
    }

    pub fn detail_entry(&self) -> Option<&JournalEntry> {
        if !self.detail_open {
            return None;
        }
        self.entries.get(self.selected)
    }
}

/// One journal list row view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalRowView {
    pub id: String,
    pub title: String,
    pub completed: bool,
    /// Completed quests are rendered crossed out.
    pub strike_through: bool,
    pub selected: bool,
}

/// Journal detail view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalDetailView {
    pub id: String,
    pub title: String,
    pub body: String,
    pub completed: bool,
    pub strike_through: bool,
    pub bookmark_visible: bool,
}

/// Renderer-independent journal panel view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalPanelView {
    pub title: String,
    pub rows: Vec<JournalRowView>,
    pub selected: usize,
    pub detail: Option<JournalDetailView>,
    pub footer: String,
}

pub fn journal_panel_view(state: &JournalPanelState) -> JournalPanelView {
    let rows = state
        .entries()
        .iter()
        .enumerate()
        .map(|(index, entry)| JournalRowView {
            id: entry.id.clone(),
            title: entry.title.clone(),
            completed: entry.completed,
            strike_through: entry.completed,
            selected: index == state.selected_index(),
        })
        .collect();
    let detail = state.detail_entry().map(|entry| JournalDetailView {
        id: entry.id.clone(),
        title: entry.title.clone(),
        body: entry.body.clone(),
        completed: entry.completed,
        strike_through: entry.completed,
        bookmark_visible: true,
    });
    JournalPanelView {
        title: "Journal".to_owned(),
        rows,
        selected: state.selected_index(),
        detail,
        footer: "Click quest: detail  Bookmark: back  Esc: close".to_owned(),
    }
}

// -------------------------------------------------------------------------
// Panel shortcuts and run state
// -------------------------------------------------------------------------

/// Full-screen panel opened by a manual shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelScreen {
    Inventory,
    Character,
    Combo,
    Journal,
    Save,
    Load,
    Options,
}

/// Semantic screen shortcut resolved with panel/cutscene context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScreenShortcut {
    OpenPanel(PanelScreen),
    BackToGame,
    SkipSpeech,
    SkipCutscene,
}

/// Resolve manual panel/general shortcuts without changing the existing
/// `screen_input_for_actions` mapping used by the window screen stack.
///
/// - While a panel is open, Space/Escape/`PanelBack` return to gameplay.
/// - Outside panels, I/C/M/J/F5/F6/Esc open their screens, Space skips speech,
///   and `.` skips the active cutscene.
pub fn screen_shortcut_for_actions(
    actions: &[InputAction],
    panel_open: bool,
    cutscene: bool,
) -> Option<ScreenShortcut> {
    if panel_open {
        if actions.iter().any(|action| {
            matches!(
                action,
                InputAction::PanelBack
                    | InputAction::Back
                    | InputAction::SkipSpeech
                    | InputAction::OpenOptions
            )
        }) {
            return Some(ScreenShortcut::BackToGame);
        }
        return None;
    }
    if actions.contains(&InputAction::ToggleInventory) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Inventory));
    }
    if actions.contains(&InputAction::ToggleCharacter) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Character));
    }
    if actions.contains(&InputAction::ToggleCombo) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Combo));
    }
    if actions.contains(&InputAction::ToggleJournal) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Journal));
    }
    if actions.contains(&InputAction::OpenSaveScreen) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Save));
    }
    if actions.contains(&InputAction::OpenLoadScreen) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Load));
    }
    if actions.contains(&InputAction::OpenOptions) {
        return Some(ScreenShortcut::OpenPanel(PanelScreen::Options));
    }
    if cutscene && actions.contains(&InputAction::SkipCutscene) {
        return Some(ScreenShortcut::SkipCutscene);
    }
    if actions.contains(&InputAction::SkipSpeech) {
        return Some(ScreenShortcut::SkipSpeech);
    }
    None
}

/// Run modifier state combining the options toggle, CapsLock, and Shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunState {
    pub options_always_run: bool,
    pub caps_lock_toggled: bool,
}

impl RunState {
    pub fn always_run_active(&self) -> bool {
        self.options_always_run || self.caps_lock_toggled
    }

    pub fn toggle_caps_lock(&mut self) -> bool {
        self.caps_lock_toggled = !self.caps_lock_toggled;
        self.always_run_active()
    }

    pub fn should_run(&self, shift_held: bool) -> bool {
        self.always_run_active() || shift_held
    }
}
