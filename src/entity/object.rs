//! World objects, containers, placements, and save-record conversion.

use super::bytes::{RawBytes, copy_fixed, read_u16, write_cstr, write_i32, write_u16};
use super::error::EntityError;
use super::ids::{CellKey, ObjectId, PlacementKey, clamp_z};
use super::save::{CHILD_SLOT_COUNT, OBJECT_RECORD_SIZE, ObjectSaveRecord, SaveIndex};

/// Number of placement layers in the placement manager.
pub const PLACEMENT_LAYERS: usize = 8;
/// Placement flag bit copied from placement flags `0x70` to object flags bit 1.
pub const PLACEMENT_FLAG_IDENTIFIED: u32 = 0x2000;
/// Object flags bit 0: set on creation.
pub const OBJECT_FLAG_ACTIVE: u8 = 0x01;
/// Object flags bit 1: set by `IdentifyObject` or placement flag `0x2000`.
pub const OBJECT_FLAG_IDENTIFIED: u8 = 0x02;

/// One placement manager record in a layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementDef {
    /// Placement/object name used by script lookups.
    pub name: String,
    /// Object definition/type name.
    pub item_type: String,
    /// Value at placement `+0x44`, scaled by chance into object `+0x0E`.
    pub value: u32,
    /// Orientation candidate at placement `+0x6C`.
    pub orientation: u16,
    /// Placement flags at `+0x70`. Bit `0x2000` sets object flag bit 1.
    pub flags: u32,
}

impl PlacementDef {
    /// Create a placement definition with zero value, orientation, and flags.
    pub fn new(name: impl Into<String>, item_type: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            item_type: item_type.into(),
            value: 0,
            orientation: 0,
            flags: 0,
        }
    }
}

/// Placement table with eight ordered layers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlacementTable {
    layers: [Vec<PlacementDef>; PLACEMENT_LAYERS],
}

impl PlacementTable {
    /// Empty placement table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a placement in `layer` and return its key.
    pub fn register(&mut self, layer: u8, def: PlacementDef) -> Result<PlacementKey, EntityError> {
        let layer_index = usize::from(layer);
        if layer_index >= PLACEMENT_LAYERS {
            return Err(EntityError::InvalidPlacementLayer(layer));
        }
        let index = self.layers[layer_index].len();
        if index > usize::from(u16::MAX) {
            return Err(EntityError::IdSpaceExhausted("placement layer index"));
        }
        self.layers[layer_index].push(def);
        Ok(PlacementKey::new(layer, index as u16))
    }

    /// Find the first placement with a matching name.
    ///
    /// The search iterates layers `0..8` and then indices in registration
    /// order. Name comparison is case-insensitive.
    pub fn find_by_name(&self, name: &str) -> Option<(PlacementKey, &PlacementDef)> {
        for (layer, entries) in self.layers.iter().enumerate() {
            for (index, def) in entries.iter().enumerate() {
                if def.name.eq_ignore_ascii_case(name) {
                    return Some((PlacementKey::new(layer as u8, index as u16), def));
                }
            }
        }
        None
    }

    /// Find the first placement key with a matching name.
    pub fn key_for_name(&self, name: &str) -> Option<PlacementKey> {
        self.find_by_name(name).map(|(key, _)| key)
    }

    /// Look up a placement by key.
    pub fn get(&self, key: PlacementKey) -> Option<&PlacementDef> {
        self.layers
            .get(usize::from(key.layer))
            .and_then(|entries| entries.get(usize::from(key.index)))
    }

    /// Number of placements in one layer.
    pub fn layer_len(&self, layer: u8) -> Option<usize> {
        self.layers.get(usize::from(layer)).map(Vec::len)
    }

    /// Number of registered placements across all layers.
    pub fn len(&self) -> usize {
        self.layers.iter().map(Vec::len).sum()
    }

    /// True when no placement exists.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Iterate all placements in layer and index order.
    pub fn iter(&self) -> impl Iterator<Item = (PlacementKey, &PlacementDef)> {
        self.layers.iter().enumerate().flat_map(|(layer, entries)| {
            entries
                .iter()
                .enumerate()
                .map(move |(index, def)| (PlacementKey::new(layer as u8, index as u16), def))
        })
    }

    /// Return the existing placement key for `name`, or register a new
    /// placement in layer 0.
    pub fn ensure_by_name(
        &mut self,
        name: &str,
        item_type: &str,
    ) -> Result<PlacementKey, EntityError> {
        if let Some(key) = self.key_for_name(name) {
            return Ok(key);
        }
        self.register(0, PlacementDef::new(name, item_type))
    }
}

/// Contained item template from an `NWOBJ.DAT` child row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectContentDef {
    /// Item/object type name.
    pub item_type: String,
    /// Item identifier.
    pub id: String,
    /// Stack count.
    pub count: u32,
    /// Chance value stored directly at child object `+0x0E`.
    pub chance: u32,
}

/// One top-level `NWOBJ.DAT` placement definition with runtime reveal state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectPlacementDef {
    /// Item/object type name.
    pub item_type: String,
    /// Object identifier / placement name.
    pub id: String,
    /// Map tag from the placement list.
    pub map: String,
    /// Stack count of the top-level object.
    pub count: u32,
    /// World X (24.8 raw, same numeric range as NWOBJ `x`).
    pub x: u16,
    /// World Y (24.8 raw, same numeric range as NWOBJ `y`).
    pub y: u16,
    /// Z offset added to terrain height (`field6`). `-1` snap to terrain.
    pub z_offset: i32,
    /// Initial visibility (`field7`).
    pub initially_visible: bool,
    /// Chance percentage passed to placement value scaling.
    pub chance: u32,
    /// Nested child/container item templates.
    pub contents: Vec<ObjectContentDef>,
    /// Placement key used when spawning this object.
    pub placement: Option<PlacementKey>,
    /// Runtime reveal/visibility flag (`+0x24`).
    pub visible: bool,
    /// Runtime placed/spawned flag (`+0x28`).
    pub placed: bool,
}

impl ObjectPlacementDef {
    /// Construct a top-level placement with runtime flags initialized.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        item_type: impl Into<String>,
        id: impl Into<String>,
        map: impl Into<String>,
        count: u32,
        x: u16,
        y: u16,
        z_offset: i32,
        initially_visible: bool,
        chance: u32,
    ) -> Self {
        Self {
            item_type: item_type.into(),
            id: id.into(),
            map: map.into(),
            count,
            x,
            y,
            z_offset,
            initially_visible,
            chance,
            contents: Vec::new(),
            placement: None,
            visible: initially_visible,
            placed: false,
        }
    }

    /// Convert a parsed `NWOBJ.DAT` record into an entity placement definition.
    pub fn from_nwobj(object: &crate::data::nwobj::WorldObject) -> Result<Self, EntityError> {
        let x = u16::try_from(object.x).map_err(|_| EntityError::InvalidRecordData {
            kind: "object placement",
            message: format!("x coordinate {} is out of u16 range", object.x),
        })?;
        let y = u16::try_from(object.y).map_err(|_| EntityError::InvalidRecordData {
            kind: "object placement",
            message: format!("y coordinate {} is out of u16 range", object.y),
        })?;
        let z_offset =
            i32::try_from(object.field6).map_err(|_| EntityError::InvalidRecordData {
                kind: "object placement",
                message: format!("z offset {} is out of i32 range", object.field6),
            })?;
        let contents = object
            .contents
            .iter()
            .map(|item| ObjectContentDef {
                item_type: item.item_type.clone(),
                id: item.id.clone(),
                count: item.count,
                chance: item.chance,
            })
            .collect();
        let mut def = Self::new(
            object.item_type.clone(),
            object.id.clone(),
            object.map.clone(),
            object.count,
            x,
            y,
            z_offset,
            object.field7 != 0,
            object.chance,
        );
        def.contents = contents;
        Ok(def)
    }

    /// Set the placement key for this definition.
    pub fn with_placement(mut self, placement: PlacementKey) -> Self {
        self.placement = Some(placement);
        self
    }
}

/// Parameters for spawning a live world/inventory object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSpawn {
    /// Object instance name (`+0x18`).
    pub name: String,
    /// Object definition/type name.
    pub item_type: String,
    /// Map tag (`+0x38`) or `"new"`.
    pub map: String,
    /// World X (`+0x00`).
    pub x: u16,
    /// World Y (`+0x04`).
    pub y: u16,
    /// World Z (`+0x02`).
    pub z: u16,
    /// Unknown word at `+0x06`.
    pub unknown_06: u16,
    /// Definition index (`+0x08`).
    pub definition_index: Option<u32>,
    /// Orientation candidate (`+0x0C`).
    pub orientation: u16,
    /// Scaled placement value (`+0x0E`).
    pub placement_value: u16,
    /// Placement identity (layer/index) when present.
    pub placement: Option<PlacementKey>,
    /// Sub-slot/group index (`+0x48`).
    pub sub_slot: u8,
    /// Flags (`+0x49`). Bit 0 is set on creation.
    pub flags: u8,
    /// Stack count (`+0x4A`).
    pub stack_count: u16,
    /// Child slot count (`+0xB0`). `0` for ordinary items, `25` for containers.
    pub child_slot_count: u8,
    /// Opaque tail `+0xB1..+0xC0` (15 bytes).
    pub raw_tail_b1: [u8; 15],
    /// Optional raw `0xC0`-byte record template.
    pub raw_record: Option<Vec<u8>>,
}

impl Default for ObjectSpawn {
    fn default() -> Self {
        Self {
            name: String::new(),
            item_type: String::new(),
            map: "new".to_owned(),
            x: 0,
            y: 0,
            z: 0,
            unknown_06: 0,
            definition_index: None,
            orientation: 0,
            placement_value: 0,
            placement: None,
            sub_slot: 0,
            flags: OBJECT_FLAG_ACTIVE,
            stack_count: 1,
            child_slot_count: 0,
            raw_tail_b1: [0; 15],
            raw_record: None,
        }
    }
}

impl ObjectSpawn {
    /// Create spawn parameters with a name and a type.
    pub fn new(name: impl Into<String>, item_type: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            item_type: item_type.into(),
            ..Self::default()
        }
    }

    /// Set the map tag.
    pub fn with_map(mut self, map: impl Into<String>) -> Self {
        self.map = map.into();
        self
    }

    /// Set world coordinates.
    pub fn with_position(mut self, x: u16, y: u16, z: u16) -> Self {
        self.x = x;
        self.y = y;
        self.z = z;
        self
    }

    /// Set the placement identity.
    pub fn with_placement(mut self, placement: PlacementKey) -> Self {
        self.placement = Some(placement);
        self
    }
}

/// Live object entity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Object {
    /// Stable store ID.
    pub id: ObjectId,
    /// Object instance name (`+0x18`).
    pub name: String,
    /// Object definition/type name.
    pub item_type: String,
    /// Map name or `"new"` (`+0x38`).
    pub map: String,
    /// World X (`+0x00`, 24.8 raw).
    pub x: u16,
    /// World Y (`+0x04`, 24.8 raw).
    pub y: u16,
    /// World Z (`+0x02`, integer world units).
    pub z: u16,
    /// Unknown word at `+0x06`.
    pub unknown_06: u16,
    /// Definition index (`+0x08`).
    pub definition_index: Option<u32>,
    /// Orientation candidate (`+0x0C`).
    pub orientation: u16,
    /// Scaled placement value (`+0x0E`).
    pub placement_value: u16,
    /// Placement identity (layer/index) when present.
    pub placement: Option<PlacementKey>,
    /// Next object in the same cell chain (`+0x14`).
    pub cell_next: Option<ObjectId>,
    /// Sub-slot/group index (`+0x48`).
    pub sub_slot: u8,
    /// Flags (`+0x49`). Bit 0 active, bit 1 identified.
    pub flags: u8,
    /// Stack count (`+0x4A`).
    pub stack_count: u16,
    /// Child/container object references (`+0x4C`).
    pub children: [Option<ObjectId>; CHILD_SLOT_COUNT],
    /// Child slot count (`+0xB0`).
    pub child_slot_count: u8,
    /// Opaque tail `+0xB1..+0xC0` (15 bytes).
    pub raw_tail_b1: [u8; 15],
    raw_record: RawBytes,
}

impl Object {
    pub(crate) fn from_spawn(id: ObjectId, spawn: ObjectSpawn) -> Result<Self, EntityError> {
        if spawn.name.is_empty() {
            return Err(EntityError::InvalidRecordData {
                kind: "object",
                message: "name is empty".to_owned(),
            });
        }
        if let Some(key) = spawn.placement {
            if usize::from(key.layer) >= PLACEMENT_LAYERS {
                return Err(EntityError::InvalidPlacementLayer(key.layer));
            }
        }
        if usize::from(spawn.child_slot_count) > CHILD_SLOT_COUNT {
            return Err(EntityError::InvalidChildSlotCount(spawn.child_slot_count));
        }
        let raw_input = spawn.raw_record.is_some();
        let raw = match spawn.raw_record.as_ref() {
            Some(bytes) => {
                RawBytes::from_vec(bytes.clone(), OBJECT_RECORD_SIZE).ok_or_else(|| {
                    EntityError::InvalidRecordData {
                        kind: "object",
                        message: format!("raw record length must be {OBJECT_RECORD_SIZE}"),
                    }
                })?
            }
            None => RawBytes::zeroed(OBJECT_RECORD_SIZE),
        };
        let mut unknown_06 = spawn.unknown_06;
        let mut raw_tail_b1 = spawn.raw_tail_b1;
        if raw_input {
            unknown_06 = read_u16(&raw.bytes, 0x06);
            let tail_len = raw_tail_b1.len();
            copy_fixed(&mut raw_tail_b1, 0, &raw.bytes[0xB1..0xB1 + tail_len]);
        }
        Ok(Self {
            id,
            name: spawn.name,
            item_type: spawn.item_type,
            map: spawn.map,
            x: spawn.x,
            y: spawn.y,
            z: spawn.z,
            unknown_06,
            definition_index: spawn.definition_index,
            orientation: spawn.orientation,
            placement_value: spawn.placement_value,
            placement: spawn.placement,
            cell_next: None,
            sub_slot: spawn.sub_slot,
            flags: spawn.flags,
            stack_count: spawn.stack_count,
            children: [None; CHILD_SLOT_COUNT],
            child_slot_count: spawn.child_slot_count,
            raw_tail_b1,
            raw_record: raw,
        })
    }

    /// Raw stored record template (length `0xC0`).
    pub fn raw_bytes(&self) -> &[u8] {
        self.raw_record.as_slice()
    }

    /// True when flag bit 1 (identified) is set.
    pub fn is_identified(&self) -> bool {
        self.flags & OBJECT_FLAG_IDENTIFIED != 0
    }

    /// Cell key for this object's map and world coordinates.
    pub fn cell_key(&self) -> CellKey {
        CellKey::from_world(&self.map, self.x, self.y)
    }

    /// All child object IDs in slot order.
    pub fn child_ids(&self) -> Vec<ObjectId> {
        self.children.iter().flatten().copied().collect()
    }

    /// First free child slot, if any.
    pub fn find_free_child_slot(&self) -> Option<usize> {
        self.children.iter().position(Option::is_none)
    }

    /// True when the object references `object_id` as a child.
    pub fn references_child(&self, object_id: ObjectId) -> bool {
        self.children.iter().any(|slot| *slot == Some(object_id))
    }

    /// Remove all child references to `object_id`. Return the cleared count.
    pub fn clear_child_refs(&mut self, object_id: ObjectId) -> usize {
        let mut cleared = 0;
        for slot in &mut self.children {
            if *slot == Some(object_id) {
                *slot = None;
                cleared += 1;
            }
        }
        cleared
    }

    /// Build the raw `0xC0`-byte `I` record with definition, cell-next, and
    /// child pointers converted to indices or `-1`.
    pub fn save_body(&self, index: &SaveIndex) -> Vec<u8> {
        let mut out = self.raw_record.bytes.clone();
        write_u16(&mut out, 0x00, self.x);
        write_u16(&mut out, 0x02, self.z);
        write_u16(&mut out, 0x04, self.y);
        write_u16(&mut out, 0x06, self.unknown_06);
        let definition = self
            .definition_index
            .map(|value| value as i32)
            .unwrap_or(-1);
        write_i32(&mut out, 0x08, definition);
        write_u16(&mut out, 0x0C, self.orientation);
        write_u16(&mut out, 0x0E, self.placement_value);
        match self.placement {
            Some(key) => {
                out[0x10] = key.layer;
                write_u16(&mut out, 0x12, key.index);
            }
            None => {
                out[0x10] = 0xFF;
                write_u16(&mut out, 0x12, 0);
            }
        }
        write_i32(&mut out, 0x14, index.object_index_or_null(self.cell_next));
        write_cstr(&mut out[0x18..0x38], &self.name);
        write_cstr(&mut out[0x38..0x58], &self.map);
        out[0x48] = self.sub_slot;
        out[0x49] = self.flags;
        write_u16(&mut out, 0x4A, self.stack_count);
        for (slot, value) in self.children.iter().enumerate() {
            write_i32(
                &mut out,
                0x4C + slot * 4,
                index.object_index_or_null(*value),
            );
        }
        out[0xB0] = self.child_slot_count;
        copy_fixed(&mut out, 0xB1, &self.raw_tail_b1);
        out
    }

    /// Build the save record wrapper.
    pub fn save_record(&self, index: &SaveIndex) -> ObjectSaveRecord {
        ObjectSaveRecord {
            id: self.id,
            name: self.name.clone(),
            map: self.map.clone(),
            body: self.save_body(index),
        }
    }

    /// Clamp a computed world Z value into the object Z field.
    pub fn clamp_z(value: i32) -> u16 {
        clamp_z(value)
    }

    /// Read a raw u32 from the stored record template.
    pub fn raw_u32(&self, offset: usize) -> Option<u32> {
        if offset + 4 <= self.raw_record.bytes.len() {
            Some(u32::from_le_bytes([
                self.raw_record.bytes[offset],
                self.raw_record.bytes[offset + 1],
                self.raw_record.bytes[offset + 2],
                self.raw_record.bytes[offset + 3],
            ]))
        } else {
            None
        }
    }
}
