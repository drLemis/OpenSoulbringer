//! Deterministic `wsfx.dat` world-sound scheduling.
//!
//! Records are matched by current level and named trigger area (or the `all`
//! wildcard) and by player cell for ambient/emitter transitions. The scheduler
//! is pure: it returns actions and transitions for the session audio engine to
//! apply, so headless tests stay deterministic.

use super::events::SfxTarget;
use super::tables::{WsfxMode, WsfxRecord, WsfxTable};

/// Cooldown in milliseconds for ambient (mode `2`) re-triggers.
pub const WSFX_AMBIENT_COOLDOWN_MS: u64 = 5_000;

/// One world-sound action produced by [`WsfxScheduler::evaluate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsfxAction {
    /// Play (or restart) the record's WAV.
    Play {
        row: usize,
        name: String,
        percent: u32,
        looped: bool,
        target: SfxTarget,
        mode: WsfxMode,
    },
    /// Stop a previously looping record after the player leaves its area.
    Stop {
        row: usize,
        name: String,
        mode: WsfxMode,
    },
}

impl WsfxAction {
    /// Return the WAV basename for this action.
    pub fn name(&self) -> &str {
        match self {
            Self::Play { name, .. } | Self::Stop { name, .. } => name,
        }
    }

    /// Return the source `wsfx.dat` record row.
    pub fn row(&self) -> usize {
        match self {
            Self::Play { row, .. } | Self::Stop { row, .. } => *row,
        }
    }
}

/// Location transitions and actions for one scheduler evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WsfxFrame {
    /// Record actions in table order.
    pub actions: Vec<WsfxAction>,
    /// Named areas newly entered since the previous evaluation.
    pub entered_areas: Vec<String>,
    /// True when the player moved to a different cell (or map).
    pub cell_changed: bool,
    /// True when the active level changed.
    pub level_changed: bool,
}

#[derive(Debug, Clone)]
struct RecordState {
    active_key: Option<String>,
    last_trigger_ms: Option<u64>,
    next_random_ms: Option<u64>,
    playing: bool,
    last_cell: Option<(i32, i32)>,
}

impl Default for RecordState {
    fn default() -> Self {
        Self {
            active_key: None,
            last_trigger_ms: None,
            next_random_ms: None,
            playing: false,
            last_cell: None,
        }
    }
}

#[derive(Debug, Clone)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Pure per-record scheduling state machine for `wsfx.dat`.
#[derive(Debug, Clone)]
pub struct WsfxScheduler {
    states: Vec<RecordState>,
    last_level: Option<String>,
    last_cell: Option<(i32, i32)>,
    last_areas: Vec<String>,
    rng: SplitMix64,
}

impl WsfxScheduler {
    /// Create a scheduler with a deterministic RNG seed.
    pub fn new(seed: u64) -> Self {
        Self {
            states: Vec::new(),
            last_level: None,
            last_cell: None,
            last_areas: Vec::new(),
            rng: SplitMix64::new(seed ^ 0xA5A5_5A5A_1234_5678),
        }
    }

    /// Number of record states currently tracked.
    pub fn tracked_records(&self) -> usize {
        self.states.len()
    }

    /// Evaluate one player location at session time `now_ms`.
    pub fn evaluate(
        &mut self,
        level: &str,
        cell: (i32, i32),
        areas: &[String],
        now_ms: u64,
        table: &WsfxTable,
    ) -> WsfxFrame {
        if self.states.len() < table.len() {
            self.states.resize(table.len(), RecordState::default());
        }
        let level_key = level.to_ascii_lowercase();
        let level_changed = self
            .last_level
            .as_deref()
            .is_none_or(|previous| previous != level_key);
        let cell_changed = level_changed || self.last_cell != Some(cell);

        let mut current_areas = Vec::with_capacity(areas.len());
        for area in areas {
            let lower = area.to_ascii_lowercase();
            if !current_areas.contains(&lower) {
                current_areas.push(lower);
            }
        }
        let entered_areas = areas
            .iter()
            .filter(|area| {
                let lower = area.to_ascii_lowercase();
                !self.last_areas.contains(&lower)
            })
            .cloned()
            .collect();

        let mut frame = WsfxFrame {
            actions: Vec::new(),
            entered_areas,
            cell_changed,
            level_changed,
        };

        for (row, record) in table.records().iter().enumerate() {
            evaluate_record(
                record,
                &level_key,
                cell,
                &current_areas,
                &mut self.states[row],
                &mut self.rng,
                now_ms,
                &mut frame,
            );
        }

        self.last_level = Some(level_key);
        self.last_cell = Some(cell);
        self.last_areas = current_areas;
        frame
    }
}

fn random_interval(rng: &mut SplitMix64, freq_seconds: i32) -> u64 {
    let max_ms = u64::from(freq_seconds.max(0) as u32).saturating_mul(1000);
    if max_ms == 0 {
        0
    } else {
        rng.next_u64() % (max_ms + 1)
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_record(
    record: &WsfxRecord,
    level: &str,
    cell: (i32, i32),
    areas: &[String],
    state: &mut RecordState,
    rng: &mut SplitMix64,
    now_ms: u64,
    frame: &mut WsfxFrame,
) {
    let Some(key) = record_match_key(record, level, cell, areas) else {
        let was_active = state.active_key.take().is_some();
        if was_active && state.playing {
            frame.actions.push(WsfxAction::Stop {
                row: record.row,
                name: record.wav.clone(),
                mode: record.mode,
            });
        }
        state.playing = false;
        state.next_random_ms = None;
        state.last_cell = None;
        return;
    };

    let percent = record.volume.clamp(0, 100) as u32;
    let play = |frame: &mut WsfxFrame, looped: bool| {
        frame.actions.push(WsfxAction::Play {
            row: record.row,
            name: record.wav.clone(),
            percent,
            looped,
            target: SfxTarget::Area(record.area.clone()),
            mode: record.mode,
        });
    };

    match record.mode {
        WsfxMode::Emitter => {
            if state.active_key.as_deref() != Some(key.as_str()) {
                state.active_key = Some(key);
                play(frame, false);
            }
        }
        WsfxMode::Ambient => {
            let entering = state.active_key.as_deref() != Some(key.as_str());
            let cell_changed = state.last_cell != Some(cell);
            let cooldown_ok = state
                .last_trigger_ms
                .is_none_or(|last| now_ms.saturating_sub(last) >= WSFX_AMBIENT_COOLDOWN_MS);
            if entering {
                state.active_key = Some(key);
                state.last_cell = Some(cell);
                if cooldown_ok {
                    play(frame, true);
                    state.playing = true;
                    state.last_trigger_ms = Some(now_ms);
                } else {
                    state.playing = false;
                }
            } else {
                state.last_cell = Some(cell);
                if cooldown_ok && (!state.playing || cell_changed) {
                    play(frame, true);
                    state.playing = true;
                    state.last_trigger_ms = Some(now_ms);
                }
            }
        }
        WsfxMode::Random => {
            let entering = state.active_key.as_deref() != Some(key.as_str());
            if entering {
                state.active_key = Some(key);
                let interval = random_interval(rng, record.freq);
                state.next_random_ms = Some(now_ms.saturating_add(interval));
            }
            let due = state.next_random_ms.unwrap_or(now_ms);
            if now_ms >= due {
                play(frame, false);
                let interval = random_interval(rng, record.freq);
                state.next_random_ms = Some(now_ms.saturating_add(interval));
            }
        }
    }
}

fn record_match_key(
    record: &WsfxRecord,
    level: &str,
    cell: (i32, i32),
    areas: &[String],
) -> Option<String> {
    if !record.level.eq_ignore_ascii_case(level) {
        return None;
    }
    if record.area.eq_ignore_ascii_case("all") {
        return match record.mode {
            WsfxMode::Emitter => Some(format!("cell:{}:{}", cell.0, cell.1)),
            WsfxMode::Ambient | WsfxMode::Random => Some("all".to_owned()),
        };
    }
    let area = record.area.to_ascii_lowercase();
    areas.contains(&area).then_some(format!("area:{area}"))
}
