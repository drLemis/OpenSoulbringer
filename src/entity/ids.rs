//! Entity identifiers, coordinates, placement keys, and cell keys.

use std::fmt;

/// Stable character identifier assigned by the entity store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CharacterId(pub u32);

impl CharacterId {
    /// Construct an ID from its raw value.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Raw numeric value.
    pub const fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for CharacterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "C{}", self.0)
    }
}

/// Stable object identifier assigned by the entity store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId(pub u32);

impl ObjectId {
    /// Construct an ID from its raw value.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Raw numeric value.
    pub const fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "O{}", self.0)
    }
}

/// Stable door identifier assigned by the entity store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DoorId(pub u32);

impl DoorId {
    /// Construct an ID from its raw value.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// Raw numeric value.
    pub const fn value(self) -> u32 {
        self.0
    }
}

impl fmt::Display for DoorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "D{}", self.0)
    }
}

/// Entity kind tag used by snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityKind {
    Character,
    Object,
    Door,
}

/// Reference to one entity in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntityRef {
    Character(CharacterId),
    Object(ObjectId),
    Door(DoorId),
}

impl EntityRef {
    /// Entity kind.
    pub const fn kind(self) -> EntityKind {
        match self {
            Self::Character(_) => EntityKind::Character,
            Self::Object(_) => EntityKind::Object,
            Self::Door(_) => EntityKind::Door,
        }
    }

    /// Raw numeric entity ID.
    pub const fn raw_id(self) -> u32 {
        match self {
            Self::Character(id) => id.0,
            Self::Object(id) => id.0,
            Self::Door(id) => id.0,
        }
    }
}

/// World-space position.
///
/// `x` and `y` use the original 24.8 fixed-point world units: one tile is
/// 256 units, and the tile coordinate is `x >> 8` or `y >> 8`. `z` is the
/// integer world height in the same units.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct WorldPosition {
    /// Raw 24.8 fixed-point X.
    pub x: u16,
    /// Raw 24.8 fixed-point Y.
    pub y: u16,
    /// World height in integer world units.
    pub z: i32,
}

impl WorldPosition {
    /// Construct a world position.
    pub const fn new(x: u16, y: u16, z: i32) -> Self {
        Self { x, y, z }
    }

    /// X coordinate in tiles (float).
    pub fn x_tiles(self) -> f32 {
        f32::from(self.x) / 256.0
    }

    /// Y coordinate in tiles (float).
    pub fn y_tiles(self) -> f32 {
        f32::from(self.y) / 256.0
    }

    /// Cell coordinates `(x >> 8, y >> 8)`.
    pub const fn cell(self) -> (u16, u16) {
        (self.x >> 8, self.y >> 8)
    }
}

/// Placement identity within the eight placement layers.
///
/// Layer values are `0..8`. Index is the zero-based position within the layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlacementKey {
    /// Placement layer.
    pub layer: u8,
    /// Placement index within the layer.
    pub index: u16,
}

impl PlacementKey {
    /// Construct a placement key.
    pub const fn new(layer: u8, index: u16) -> Self {
        Self { layer, index }
    }
}

/// Map-scoped object cell key with a case-folded map name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CellKey {
    /// Case-folded map tag.
    pub map: String,
    /// Cell X (`world_x >> 8`).
    pub cell_x: u16,
    /// Cell Y (`world_y >> 8`).
    pub cell_y: u16,
}

impl CellKey {
    /// Build a cell key from a map tag and world position.
    pub fn from_world(map: &str, x: u16, y: u16) -> Self {
        Self {
            map: map.to_ascii_lowercase(),
            cell_x: x >> 8,
            cell_y: y >> 8,
        }
    }
}

/// Case-folded lookup key for script names and map names.
pub(crate) fn name_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// Clamp an integer height into the unsigned 16-bit world coordinate field.
pub(crate) fn clamp_z(value: i32) -> u16 {
    value.clamp(0, i32::from(u16::MAX)) as u16
}

/// Tests for ID and coordinate helpers.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_position_converts_to_tiles_and_cells() {
        let pos = WorldPosition::new(20_102, 4_432, 1_728);
        assert_eq!(pos.cell(), (78, 17));
        assert!((pos.x_tiles() - 78.5234375).abs() < 1e-6);
        assert!((pos.y_tiles() - 17.3125).abs() < 1e-6);
    }

    #[test]
    fn cell_key_folds_map_name() {
        let key = CellKey::from_world("EXTRAS", 255, 256);
        assert_eq!(key.map, "extras");
        assert_eq!((key.cell_x, key.cell_y), (0, 1));
    }
}
