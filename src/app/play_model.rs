//! Renderer-free windowed-play map transition model.
//!
//! The window loop owns terrain resources and camera state, but transition
//! decisions are pure session observations: detect a map id change, detect a
//! new [`MapArrival`] sequence, and produce the status feedback line. Tests use
//! this model without opening a window or GPU device.

use crate::session::{GameSession, MapArrival};

/// What changed between two session observations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowMapObservation {
    /// The active map id changed (terrain/world resources need a refresh).
    pub map_changed: bool,
    /// New arrival record for this observation, if any.
    pub arrival: Option<MapArrival>,
    /// Status line to show for the arrival, if any.
    pub status: Option<String>,
}

impl WindowMapObservation {
    /// True when the window must rebuild terrain/world resources for a new map.
    pub fn needs_world_refresh(&self) -> bool {
        self.map_changed
    }

    /// True when the player moved without a map change (for example an in-map
    /// teleport); the camera should recenter on the player.
    pub fn needs_camera_sync(&self) -> bool {
        !self.map_changed && self.arrival.is_some()
    }
}

/// Tracks the active map id and map-arrival sequence for the window loop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowMapModel {
    current_map: Option<String>,
    last_arrival_sequence: u64,
}

impl WindowMapModel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Last observed active map id.
    pub fn current_map(&self) -> Option<&str> {
        self.current_map.as_deref()
    }

    /// Re-baseline without reporting an arrival. Use after start/load/quickload
    /// and after the window has already refreshed world resources.
    pub fn sync(&mut self, session: &GameSession) {
        self.current_map = session.map().map(|world| world.entry().level.clone());
        self.last_arrival_sequence = session.arrival_sequence();
    }

    /// Observe the session after a tick. Returns map/arrival changes since the
    /// previous observation and updates the cursor.
    pub fn observe(&mut self, session: &GameSession) -> WindowMapObservation {
        let map = session.map().map(|world| world.entry().level.clone());
        let map_changed = self.current_map != map;
        let sequence = session.arrival_sequence();
        let sequence_changed = self.last_arrival_sequence != sequence;
        self.current_map = map;
        self.last_arrival_sequence = sequence;
        let arrival = sequence_changed
            .then(|| session.last_map_arrival().cloned())
            .flatten();
        let status = arrival.as_ref().map(MapArrival::status_message);
        WindowMapObservation {
            map_changed,
            arrival,
            status,
        }
    }
}
