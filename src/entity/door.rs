//! Door model, state machine, and save-record conversion.

use super::bytes::{RawBytes, write_cstr, write_f32, write_u32};
use super::error::EntityError;
use super::ids::DoorId;
use super::save::{DOOR_COMPONENT_SLOT_COUNT, DOOR_RECORD_SIZE, DoorSaveRecord};

/// Default door speed (`0.03` = script integer `300 * 0.0001`).
pub const DEFAULT_DOOR_SPEED: f32 = 0.03;
/// Door flags bit 0: not a door (`NotADoor`).
pub const DOOR_FLAG_NOT_A_DOOR: u8 = 0x01;

/// Door state byte at record offset `+0x91`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DoorState {
    /// State `0`: open, closed ratio `0.0`.
    Open,
    /// State `1`: closed, closed ratio `1.0`.
    Closed,
    /// State `2`: locked, closed ratio `1.0`.
    Locked,
    /// State `4`: closing transition, reaches `Closed`.
    Closing,
    /// State `8`: opening transition, reaches `Open`.
    Opening,
    /// State `0x10`: locking transition, reaches `Locked`.
    Locking,
}

impl DoorState {
    /// Convert the raw state byte. Return `None` for an unknown value.
    pub const fn from_raw(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Open),
            1 => Some(Self::Closed),
            2 => Some(Self::Locked),
            4 => Some(Self::Closing),
            8 => Some(Self::Opening),
            0x10 => Some(Self::Locking),
            _ => None,
        }
    }

    /// Raw state byte.
    pub const fn raw(self) -> u8 {
        match self {
            Self::Open => 0,
            Self::Closed => 1,
            Self::Locked => 2,
            Self::Closing => 4,
            Self::Opening => 8,
            Self::Locking => 0x10,
        }
    }

    /// True for `DOOROPEN-`: states `Open` (`0`) and `Opening` (`8`).
    pub const fn is_open_predicate(self) -> bool {
        matches!(self, Self::Open | Self::Opening)
    }

    /// True for `DOORSTILL-` transitional states: `{4, 8, 0x10}`.
    pub const fn is_transitional(self) -> bool {
        matches!(self, Self::Closing | Self::Opening | Self::Locking)
    }

    /// True for `DOORSTILL-` when the door exists.
    pub const fn is_still(self) -> bool {
        !self.is_transitional()
    }

    /// Final state reached from a transitional state.
    pub const fn final_state(self) -> Option<Self> {
        match self {
            Self::Closing => Some(Self::Closed),
            Self::Opening => Some(Self::Open),
            Self::Locking => Some(Self::Locked),
            _ => None,
        }
    }
}

/// One 36-byte door component slot.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DoorComponent {
    /// Component object index in the level `.dat` list (`+0x00`).
    pub object_index: u32,
    /// Closed position in 24.8 fixed-point raw units (`+0x04`).
    pub closed_position: [u32; 3],
    /// Open position in 24.8 fixed-point raw units (`+0x10`).
    pub open_position: [u32; 3],
    /// First angle in radians (`+0x1C`).
    pub angle_1: f32,
    /// Second angle in radians (`+0x20`).
    pub angle_2: f32,
}

impl DoorComponent {
    /// True when this slot has nonzero data.
    pub fn is_present(&self) -> bool {
        self.object_index != 0
            || self.closed_position != [0; 3]
            || self.open_position != [0; 3]
            || self.angle_1 != 0.0
            || self.angle_2 != 0.0
    }

    /// Closed position divided by 256 (floating world units).
    pub fn closed_position_world(&self) -> [f32; 3] {
        [
            self.closed_position[0] as f32 / 256.0,
            self.closed_position[1] as f32 / 256.0,
            self.closed_position[2] as f32 / 256.0,
        ]
    }

    /// Open position divided by 256 (floating world units).
    pub fn open_position_world(&self) -> [f32; 3] {
        [
            self.open_position[0] as f32 / 256.0,
            self.open_position[1] as f32 / 256.0,
            self.open_position[2] as f32 / 256.0,
        ]
    }

    /// Closed-door ground position `(x, y, z)` in floating world units.
    ///
    /// Observed retail `doors.dat` component triples store the height in the
    /// middle field (`x, height, y`), so this helper swaps the last two values
    /// for map-ground X/Y queries while [`Self::closed_position_world`] keeps
    /// the raw token order and the `/256` fixed-point conversion.
    pub fn ground_position_world(&self) -> [f32; 3] {
        [
            self.closed_position[0] as f32 / 256.0,
            self.closed_position[2] as f32 / 256.0,
            self.closed_position[1] as f32 / 256.0,
        ]
    }

    /// Closed component position in raw world units, ground order `(x, y, z)`.
    pub fn closed_ground_position(&self) -> [f32; 3] {
        [
            self.closed_position[0] as f32,
            self.closed_position[2] as f32,
            self.closed_position[1] as f32,
        ]
    }

    /// Open component position in raw world units, ground order `(x, y, z)`.
    pub fn open_ground_position(&self) -> [f32; 3] {
        [
            self.open_position[0] as f32,
            self.open_position[2] as f32,
            self.open_position[1] as f32,
        ]
    }

    /// Interpolated world position in raw world units, ground order
    /// `(x, y, height)`.
    ///
    /// The serialized component triple is `(x, height, y)`; this helper
    /// swaps the middle and last fields so presentation and collision use
    /// world ground coordinates. `closed_ratio` `1.0` selects the closed
    /// position and `0.0` selects the open position.
    pub fn interpolated_position(&self, closed_ratio: f32) -> [f32; 3] {
        let closed_ratio = closed_ratio.clamp(0.0, 1.0);
        let closed = self.closed_ground_position();
        let open = self.open_ground_position();
        let open_weight = 1.0 - closed_ratio;
        [
            closed[0] + (open[0] - closed[0]) * open_weight,
            closed[1] + (open[1] - closed[1]) * open_weight,
            closed[2] + (open[2] - closed[2]) * open_weight,
        ]
    }

    /// Interpolated rotation in radians. `closed_ratio` `1.0` selects
    /// `angle_1` and `0.0` selects `angle_2`, using the shortest wrap between
    /// the two component angles.
    pub fn interpolated_angle(&self, closed_ratio: f32) -> f32 {
        let closed_ratio = closed_ratio.clamp(0.0, 1.0);
        let difference = wrap_angle(self.angle_1 - self.angle_2);
        self.angle_2 + difference * closed_ratio
    }
}

fn wrap_angle(mut value: f32) -> f32 {
    let pi = std::f32::consts::PI;
    let two_pi = std::f32::consts::TAU;
    while value > pi {
        value -= two_pi;
    }
    while value < -pi {
        value += two_pi;
    }
    value
}

/// Parameters for adding a door to the entity store.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorSpawn {
    /// Door script ID (`+0x94`).
    pub name: String,
    /// Map name (`+0xBD`).
    pub map: String,
    /// Populated component slots (maximum 4).
    pub components: Vec<DoorComponent>,
    /// Raw component count at `+0x90`. Defaults to `components.len()`.
    pub component_count: Option<u8>,
    /// Initial state (`+0x91`).
    pub state: DoorState,
    /// Door flags (`+0x92`).
    pub flags: u8,
    /// Door speed (`+0xB4`).
    pub speed: f32,
    /// Closed ratio (`+0xB8`). Defaults to `0.0` for open, `1.0` otherwise.
    pub closed_ratio: Option<f32>,
    /// Door keys added by `AddDoorKey`.
    pub keys: Vec<String>,
    /// Optional raw `0xE0`-byte door record template.
    pub raw_record: Option<Vec<u8>>,
}

impl DoorSpawn {
    /// Create a closed door with default speed.
    pub fn new(name: impl Into<String>, map: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            map: map.into(),
            components: Vec::new(),
            component_count: None,
            state: DoorState::Closed,
            flags: 0,
            speed: DEFAULT_DOOR_SPEED,
            closed_ratio: None,
            keys: Vec::new(),
            raw_record: None,
        }
    }

    /// Append a component slot.
    pub fn with_component(mut self, component: DoorComponent) -> Self {
        self.components.push(component);
        self
    }

    /// Set the initial state.
    pub fn with_state(mut self, state: DoorState) -> Self {
        self.state = state;
        self
    }
}

/// Live door entity.
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    /// Stable store ID.
    pub id: DoorId,
    /// Door script ID (case-insensitive lookup key with the map).
    pub name: String,
    /// Map name (case-insensitive lookup key with the name).
    pub map: String,
    /// Raw component count at `+0x90`.
    pub component_count: u8,
    /// Four component slots.
    pub components: [DoorComponent; DOOR_COMPONENT_SLOT_COUNT],
    /// Current state (`+0x91`).
    pub state: DoorState,
    /// Door flags (`+0x92`). Bit 0 is `NotADoor`.
    pub flags: u8,
    /// Door speed (`+0xB4`).
    pub speed: f32,
    /// Closed ratio (`+0xB8`): `0.0` open, `1.0` closed.
    pub closed_ratio: f32,
    /// Key item IDs added by `AddDoorKey`.
    pub keys: Vec<String>,
    raw_record: RawBytes,
}

impl Door {
    pub(crate) fn from_spawn(id: DoorId, spawn: DoorSpawn) -> Result<Self, EntityError> {
        if spawn.name.is_empty() {
            return Err(EntityError::InvalidRecordData {
                kind: "door",
                message: "name is empty".to_owned(),
            });
        }
        if spawn.map.is_empty() {
            return Err(EntityError::InvalidRecordData {
                kind: "door",
                message: "map is empty".to_owned(),
            });
        }
        if spawn.components.len() > DOOR_COMPONENT_SLOT_COUNT {
            return Err(EntityError::InvalidDoorComponentCount(
                spawn.components.len(),
            ));
        }
        if !spawn.speed.is_finite() {
            return Err(EntityError::InvalidRecordData {
                kind: "door",
                message: "speed is not finite".to_owned(),
            });
        }
        let ratio = spawn.closed_ratio.unwrap_or(match spawn.state {
            DoorState::Open | DoorState::Opening => 0.0,
            _ => 1.0,
        });
        if !ratio.is_finite() {
            return Err(EntityError::InvalidRecordData {
                kind: "door",
                message: "closed ratio is not finite".to_owned(),
            });
        }
        for component in &spawn.components {
            if !component.angle_1.is_finite() || !component.angle_2.is_finite() {
                return Err(EntityError::InvalidRecordData {
                    kind: "door",
                    message: "component angle is not finite".to_owned(),
                });
            }
        }
        let raw = match spawn.raw_record {
            Some(bytes) => RawBytes::from_vec(bytes, DOOR_RECORD_SIZE).ok_or_else(|| {
                EntityError::InvalidRecordData {
                    kind: "door",
                    message: format!("raw record length must be {DOOR_RECORD_SIZE}"),
                }
            })?,
            None => RawBytes::zeroed(DOOR_RECORD_SIZE),
        };
        let mut components = [DoorComponent::default(); DOOR_COMPONENT_SLOT_COUNT];
        let populated = spawn
            .components
            .iter()
            .filter(|component| component.is_present())
            .count();
        for (slot, component) in spawn.components.into_iter().enumerate() {
            components[slot] = component;
        }
        let component_count = spawn
            .component_count
            .unwrap_or(populated.min(u8::MAX as usize) as u8);
        Ok(Self {
            id,
            name: spawn.name,
            map: spawn.map,
            component_count,
            components,
            state: spawn.state,
            flags: spawn.flags,
            speed: spawn.speed,
            closed_ratio: ratio,
            keys: spawn.keys,
            raw_record: raw,
        })
    }

    /// Raw stored record template (length `0xE0`).
    pub fn raw_bytes(&self) -> &[u8] {
        self.raw_record.as_slice()
    }

    /// Number of component slots with nonzero data.
    pub fn populated_component_count(&self) -> usize {
        self.components
            .iter()
            .filter(|component| component.is_present())
            .count()
    }

    /// True when bit 0 of the door flags is set (`NotADoor`).
    pub fn is_not_a_door(&self) -> bool {
        self.flags & DOOR_FLAG_NOT_A_DOOR != 0
    }

    /// Ground position of the present component nearest to `(world_x, world_y)`
    /// using the door's current interpolated pose.
    pub fn nearest_ground_position(&self, world_x: f32, world_y: f32) -> Option<[f32; 3]> {
        let ratio = self.closed_ratio.clamp(0.0, 1.0);
        self.components
            .iter()
            .filter(|component| component.is_present())
            .map(|component| component.interpolated_position(ratio))
            .min_by(|a, b| {
                let da = (a[0] - world_x).powi(2) + (a[1] - world_y).powi(2);
                let db = (b[0] - world_x).powi(2) + (b[1] - world_y).powi(2);
                da.total_cmp(&db)
            })
    }

    /// Open immediately: state `Open`, closed ratio `0.0`.
    pub fn open_direct(&mut self) {
        self.state = DoorState::Open;
        self.closed_ratio = 0.0;
    }

    /// Close immediately: state `Closed`, closed ratio `1.0`.
    pub fn close_direct(&mut self) {
        self.state = DoorState::Closed;
        self.closed_ratio = 1.0;
    }

    /// Lock immediately: state `Locked`, closed ratio `1.0`.
    pub fn lock_direct(&mut self) {
        self.state = DoorState::Locked;
        self.closed_ratio = 1.0;
    }

    /// Start an opening transition: state `Opening` (`8`).
    pub fn open_remote(&mut self) {
        self.state = DoorState::Opening;
    }

    /// Start a closing transition: state `Closing` (`4`).
    pub fn close_remote(&mut self) {
        self.state = DoorState::Closing;
    }

    /// Start a locking transition: state `Locking` (`0x10`).
    pub fn lock_remote(&mut self) {
        self.state = DoorState::Locking;
    }

    /// Complete a transitional state immediately at its final ratio.
    ///
    /// Returns the final state when the door was transitioning (`Closing`,
    /// `Opening`, or `Locking`). Used by cutscene fast-forward for
    /// `UUDoorStill` waits and skip cleanup.
    pub fn settle_transition(&mut self) -> Option<DoorState> {
        let final_state = self.state.final_state()?;
        self.closed_ratio = if final_state == DoorState::Open {
            0.0
        } else {
            1.0
        };
        self.state = final_state;
        Some(final_state)
    }

    /// Advance one transitional state by one tick.
    ///
    /// The closed ratio moves toward its target by `speed` per tick. A speed
    /// that is zero or negative snaps to the target in one tick. Returns the
    /// final state when the transition completes in this tick.
    pub fn tick_transition(&mut self) -> Option<DoorState> {
        let final_state = self.state.final_state()?;
        let target_ratio = if final_state == DoorState::Open {
            0.0
        } else {
            1.0
        };
        if !self.speed.is_finite() || self.speed <= 0.0 {
            self.closed_ratio = target_ratio;
            self.state = final_state;
            return Some(final_state);
        }
        if self.closed_ratio < target_ratio {
            self.closed_ratio = (self.closed_ratio + self.speed).min(target_ratio);
        } else if self.closed_ratio > target_ratio {
            self.closed_ratio = (self.closed_ratio - self.speed).max(target_ratio);
        }
        if self.closed_ratio == target_ratio {
            self.closed_ratio = target_ratio;
            self.state = final_state;
            Some(final_state)
        } else {
            None
        }
    }

    /// Build the raw `0xE0`-byte `D` record.
    pub fn save_body(&self) -> Vec<u8> {
        let mut out = self.raw_record.bytes.clone();
        for (slot, component) in self.components.iter().enumerate() {
            let offset = slot * 36;
            write_u32(&mut out, offset, component.object_index);
            for (index, value) in component.closed_position.iter().enumerate() {
                write_u32(&mut out, offset + 4 + index * 4, *value);
            }
            for (index, value) in component.open_position.iter().enumerate() {
                write_u32(&mut out, offset + 16 + index * 4, *value);
            }
            write_f32(&mut out, offset + 28, component.angle_1);
            write_f32(&mut out, offset + 32, component.angle_2);
        }
        out[0x90] = self.component_count;
        out[0x91] = self.state.raw();
        out[0x92] = self.flags;
        write_cstr(&mut out[0x94..0xB4], &self.name);
        write_f32(&mut out, 0xB4, self.speed);
        write_f32(&mut out, 0xB8, self.closed_ratio);
        write_cstr(&mut out[0xBD..0xDD], &self.map);
        out
    }

    /// Build the save record wrapper.
    pub fn save_record(&self) -> DoorSaveRecord {
        DoorSaveRecord {
            id: self.id,
            name: self.name.clone(),
            map: self.map.clone(),
            body: self.save_body(),
        }
    }
}
