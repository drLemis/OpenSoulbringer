//! Parser and writer for `s_main.sav`.
//!
//! The layout follows `ghidra/notes/save-serialization.md`. Every modeled field
//! is stored with its exact on-disk width. Fixed text buffers keep the original
//! bytes so trailing stale bytes survive a parse/write round trip.

use std::path::Path;

use super::bytes::{
    Cursor, corrupt, decode_fixed_cstr, make_fixed, sync_fixed, validate_finite,
    validate_finite_f64, write_f64, write_i32, write_u16, write_u32,
};
use super::error::SaveError;

const FILE: &str = "s_main.sav";

/// Size of one I-section record.
pub const I_RECORD_SIZE: usize = 0xC0;
/// Size of the fixed part of one P-section character record.
pub const P_BASE_SIZE: usize = 0x1D0;
/// Size of one D-section door record.
pub const D_RECORD_SIZE: usize = 0xE0;
/// Size of one door component inside a D record.
pub const DOOR_COMPONENT_SIZE: usize = 0x24;
/// Size of one shop record.
pub const SHOP_RECORD_SIZE: usize = 0xFD8;
/// Capacity of the stock index array in one shop record.
pub const SHOP_STOCK_CAPACITY: usize = 1000;
/// Size of the `CAM` payload.
pub const CAMERA_BYTES: usize = 80;
/// Size of one `EM` record.
pub const EM_RECORD_SIZE: usize = 0x34;
/// Size of one `L` record.
pub const L_RECORD_SIZE: usize = 0x278;
/// Number of `MAC` records from the first source array.
pub const MAC_RECORDS_A: usize = 16;
/// Size of one first-kind `MAC` record.
pub const MAC_RECORD_A_SIZE: usize = 0x208;
/// Number of `MAC` records from the second source array.
pub const MAC_RECORDS_B: usize = 10;
/// Size of one second-kind `MAC` record.
pub const MAC_RECORD_B_SIZE: usize = 0x2B0;
/// Number of `MINE` records before the pair table.
pub const MINE_RECORD_COUNT: usize = 7;
/// Size of one `MINE` record.
pub const MINE_RECORD_SIZE: usize = 0x18;
/// Fixed size of the `LINTER` message buffer.
pub const LINTER_BUFFER_SIZE: usize = 0x1000;
/// Maximum number of 256-byte queued message entries in the `LINTER` buffer.
pub const LINTER_MAX_ENTRIES: u32 = 16;
/// Number of dwords in the `AD` section.
pub const AD_WORD_COUNT: usize = 15;
/// Size of the `*RELEASE*` block.
pub const RELEASE_BYTES: usize = 256;

/// Header area buffer size.
pub const HEADER_AREA_BYTES: usize = 256;
/// Header world-map buffer size.
pub const HEADER_WORLD_MAP_BYTES: usize = 20;
/// Default IMID grid dimensions used by the retail save.
pub const DEFAULT_IMID_WIDTH: u32 = 128;
/// Default IMID grid height used by the retail save.
pub const DEFAULT_IMID_HEIGHT: u32 = 128;

fn le_u16(buf: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([buf[offset], buf[offset + 1]])
}

fn le_i16(buf: &[u8], offset: usize) -> i16 {
    i16::from_le_bytes([buf[offset], buf[offset + 1]])
}

fn le_u32(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn le_i32(buf: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        buf[offset],
        buf[offset + 1],
        buf[offset + 2],
        buf[offset + 3],
    ])
}

fn le_f32(buf: &[u8], offset: usize) -> f32 {
    f32::from_bits(le_u32(buf, offset))
}

fn read_array_i32<const N: usize>(buf: &[u8], offset: usize) -> [i32; N] {
    let mut out = [0i32; N];
    for (index, slot) in out.iter_mut().enumerate() {
        *slot = le_i32(buf, offset + index * 4);
    }
    out
}

/// Header strings plus their exact preserved buffers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveHeader {
    pub area: String,
    pub world_map: String,
    pub area_raw: [u8; HEADER_AREA_BYTES],
    pub world_map_raw: [u8; HEADER_WORLD_MAP_BYTES],
}

impl SaveHeader {
    pub fn new(area: &str, world_map: &str) -> Self {
        Self {
            area: area.to_owned(),
            world_map: world_map.to_owned(),
            area_raw: make_fixed(area),
            world_map_raw: make_fixed(world_map),
        }
    }
}

/// Last-teleport target between `LASTTELE_START\0` and `LASTTELE_END\0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastTeleport {
    /// First dword of the payload (`DAT_01e786a8`; zero in the retail save).
    pub prefix: u32,
    /// `u16` string length written before the NUL-terminated name.
    pub declared_length: u16,
    /// Target name, e.g. `ER_JETTY`.
    pub name: String,
}

impl LastTeleport {
    pub fn new(prefix: u32, name: &str) -> Self {
        Self {
            prefix,
            declared_length: name.len() as u16,
            name: name.to_owned(),
        }
    }
}

/// The fixed 256-byte `*RELEASE*` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseBlock {
    pub raw: [u8; RELEASE_BYTES],
}

impl ReleaseBlock {
    pub fn from_marker(marker: &str) -> Self {
        let mut raw = [0u8; RELEASE_BYTES];
        let bytes = marker.as_bytes();
        let take = bytes.len().min(RELEASE_BYTES - 1);
        raw[..take].copy_from_slice(&bytes[..take]);
        Self { raw }
    }

    pub fn marker(&self) -> String {
        decode_fixed_lossy(&self.raw)
    }
}

/// One 192-byte I-section object/item record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRecord {
    pub x: u16,
    /// Height/vertical candidate at `+0x02`.
    pub height: u16,
    pub y: u16,
    pub pad_06: u16,
    /// Model/definition index at `+0x08` (`-1` means null).
    pub model_index: i32,
    /// Current charges/uses at `+0x0C`.
    pub charges: u16,
    /// Current condition/durability at `+0x0E`.
    pub durability: u16,
    /// Placement layer at `+0x10` (`0xFF` means free slot).
    pub layer: u8,
    pub pad_11: u8,
    /// Placement index within the layer at `+0x12`.
    pub placement_index: u16,
    /// Cell-chain next pointer as an index at `+0x14` (`-1` means null).
    pub next: i32,
    pub name: String,
    pub name_raw: [u8; 32],
    pub tag: String,
    /// Tag/map-name buffer `char[16]` at `+0x38`.
    pub tag_raw: [u8; 16],
    /// Sub-slot/group index at `+0x48`.
    pub slot_index: u8,
    /// Item flags at `+0x49` (bit 0 created, bit 1 identified, bit 3 examined).
    pub flags: u8,
    /// Stack count at `+0x4A`.
    pub stack_count: u16,
    /// Container/child object indices at `+0x4C` (`-1` means null).
    pub children: [i32; 25],
    /// Child slot capacity/count at `+0xB0`.
    pub child_count: u8,
    /// Preserved bytes at `+0xB1..+0xBF`.
    pub tail: [u8; 15],
}

impl ItemRecord {
    pub fn new(name: &str, tag: &str) -> Self {
        Self {
            x: 0,
            height: 0,
            y: 0,
            pad_06: 0,
            model_index: -1,
            charges: 0,
            durability: 0,
            layer: 0xFF,
            pad_11: 0,
            placement_index: 0,
            next: -1,
            name: name.to_owned(),
            name_raw: make_fixed(name),
            tag: tag.to_owned(),
            tag_raw: make_fixed(tag),
            slot_index: 0,
            flags: 1,
            stack_count: 1,
            children: [-1; 25],
            child_count: 0,
            tail: [0u8; 15],
        }
    }

    fn parse(record: &[u8], offset: usize) -> Result<Self, SaveError> {
        if record.len() != I_RECORD_SIZE {
            return Err(corrupt(FILE, offset, "I record has wrong size"));
        }
        let name_raw: [u8; 32] = record[0x18..0x38]
            .try_into()
            .map_err(|_| corrupt(FILE, offset, "I record name slice"))?;
        let tag_raw: [u8; 16] = record[0x38..0x48]
            .try_into()
            .map_err(|_| corrupt(FILE, offset, "I record tag slice"))?;
        let name = decode_fixed_cstr(&name_raw, FILE, offset + 0x18, "I record name")?;
        let tag = decode_fixed_cstr(&tag_raw, FILE, offset + 0x38, "I record tag")?;
        let children = read_array_i32::<25>(record, 0x4C);
        let mut tail = [0u8; 15];
        tail.copy_from_slice(&record[0xB1..0xC0]);
        Ok(Self {
            x: le_u16(record, 0x00),
            height: le_u16(record, 0x02),
            y: le_u16(record, 0x04),
            pad_06: le_u16(record, 0x06),
            model_index: le_i32(record, 0x08),
            charges: le_u16(record, 0x0C),
            durability: le_u16(record, 0x0E),
            layer: record[0x10],
            pad_11: record[0x11],
            placement_index: le_u16(record, 0x12),
            next: le_i32(record, 0x14),
            name,
            name_raw,
            tag,
            tag_raw,
            slot_index: record[0x48],
            flags: record[0x49],
            stack_count: le_u16(record, 0x4A),
            children,
            child_count: record[0xB0],
            tail,
        })
    }

    pub fn to_bytes(&self) -> Result<[u8; I_RECORD_SIZE], SaveError> {
        let name_raw = sync_fixed(&self.name, &self.name_raw, FILE, "I record name")?;
        let tag_raw = sync_fixed(&self.tag, &self.tag_raw, FILE, "I record tag")?;
        let mut out = [0u8; I_RECORD_SIZE];
        out[0x00..0x02].copy_from_slice(&self.x.to_le_bytes());
        out[0x02..0x04].copy_from_slice(&self.height.to_le_bytes());
        out[0x04..0x06].copy_from_slice(&self.y.to_le_bytes());
        out[0x06..0x08].copy_from_slice(&self.pad_06.to_le_bytes());
        out[0x08..0x0C].copy_from_slice(&self.model_index.to_le_bytes());
        out[0x0C..0x0E].copy_from_slice(&self.charges.to_le_bytes());
        out[0x0E..0x10].copy_from_slice(&self.durability.to_le_bytes());
        out[0x10] = self.layer;
        out[0x11] = self.pad_11;
        out[0x12..0x14].copy_from_slice(&self.placement_index.to_le_bytes());
        out[0x14..0x18].copy_from_slice(&self.next.to_le_bytes());
        out[0x18..0x38].copy_from_slice(&name_raw);
        out[0x38..0x48].copy_from_slice(&tag_raw);
        out[0x48] = self.slot_index;
        out[0x49] = self.flags;
        out[0x4A..0x4C].copy_from_slice(&self.stack_count.to_le_bytes());
        for (index, value) in self.children.iter().enumerate() {
            let offset = 0x4C + index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        out[0xB0] = self.child_count;
        out[0xB1..0xC0].copy_from_slice(&self.tail);
        Ok(out)
    }
}

fn decode_fixed_lossy(buf: &[u8]) -> String {
    match buf.iter().position(|&b| b == 0) {
        Some(nul) => String::from_utf8_lossy(&buf[..nul]).into_owned(),
        None => String::from_utf8_lossy(buf).into_owned(),
    }
}

fn infer_imid_dims(cell_count: usize) -> (u32, u32) {
    if cell_count == (DEFAULT_IMID_WIDTH as usize) * (DEFAULT_IMID_HEIGHT as usize) {
        return (DEFAULT_IMID_WIDTH, DEFAULT_IMID_HEIGHT);
    }
    if cell_count == 65_536 {
        return (256, 256);
    }
    if cell_count == 0 {
        return (0, 0);
    }
    let root = (cell_count as f64).sqrt().round() as usize;
    if root > 0 && root.checked_mul(root) == Some(cell_count) {
        return (root as u32, root as u32);
    }
    (cell_count as u32, 1)
}

/// `IMID` cell grid of object indices (`-1` means empty).
///
/// The file stores `W * H` i32 cells but does not store `W` and `H`. The reader
/// infers 128 x 128 for the retail size, square dimensions for perfect-square
/// cell counts, and `(cell_count, 1)` otherwise.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImidTable {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<i32>,
}

impl ImidTable {
    pub fn new(width: u32, height: u32, cells: Vec<i32>) -> Self {
        Self {
            width,
            height,
            cells,
        }
    }

    pub fn from_cells(cells: Vec<i32>) -> Self {
        let (width, height) = infer_imid_dims(cells.len());
        Self {
            width,
            height,
            cells,
        }
    }

    pub fn empty_default() -> Self {
        Self {
            width: DEFAULT_IMID_WIDTH,
            height: DEFAULT_IMID_HEIGHT,
            cells: vec![-1; (DEFAULT_IMID_WIDTH * DEFAULT_IMID_HEIGHT) as usize],
        }
    }

    pub fn index(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        (y as usize)
            .checked_mul(self.width as usize)
            .and_then(|base| base.checked_add(x as usize))
            .filter(|&idx| idx < self.cells.len())
    }

    pub fn cell(&self, x: u32, y: u32) -> Option<i32> {
        self.index(x, y).map(|idx| self.cells[idx])
    }

    fn validate(&self) -> Result<(), SaveError> {
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .ok_or_else(|| corrupt(FILE, 0, "IMID dimensions overflow"))?;
        if expected != self.cells.len() {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "IMID grid is {} x {} but has {} cells",
                    self.width,
                    self.height,
                    self.cells.len()
                ),
            ));
        }
        Ok(())
    }
}

/// One variable-length P-section character record.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterRecord {
    /// Script id string at `+0x00` (for example `P`, `ALLIS`).
    pub name: String,
    /// Raw 24-byte name buffer, including stale trailing bytes.
    pub name_raw: [u8; 24],
    /// Ten `u16` stat/attribute words at `+0x18`.
    pub stats: [u16; 10],
    /// Current HP (`i16` at `+0x2C`).
    pub hp: i16,
    /// Maximum HP (`i16` at `+0x2E`).
    pub max_hp: i16,
    /// Secondary resource pair at `+0x30` (mana/energy candidate).
    pub secondary: [i16; 2],
    /// EP / experience value at `+0x34`.
    pub ep: u32,
    /// Character flag word at `+0x38`.
    pub flags: u32,
    /// Zero field at `+0x3C`.
    pub field_3c: u32,
    /// Twenty-five profile/rate floats at `+0x40`.
    pub profile_floats: [f32; 25],
    /// Gold at `+0xA4`.
    pub gold: u32,
    pub field_a8: u32,
    /// Raw stale pointer-like value at `+0xAC`.
    pub field_ac: u32,
    /// Raw stale handle at `+0xB0`.
    pub field_b0: u32,
    /// Preserved bytes at `+0xB4..+0xFF`.
    pub stale_b4: [u8; 76],
    /// Backpack/top-level object indices at `+0x100` (`-1` means empty).
    pub inventory_refs: [i32; 25],
    /// Backpack capacity byte at `+0x164`.
    pub inventory_capacity: u8,
    /// Preserved bytes at `+0x165..+0x173`.
    pub stale_165: [u8; 15],
    /// Held/equipped references at `+0x174`: right hand, mirrored weapon,
    /// script left hand.
    pub held_refs: [i32; 3],
    /// Nineteen equipment slot references at `+0x180`.
    pub equipment_refs: [i32; 19],
    /// Character serial/sequence id at `+0x1CC`.
    pub sequence_id: u32,
    /// Variable actor profile array (count, then `count` dwords).
    pub actor_tail: Vec<u32>,
    /// Actor-model random value after the array (`sub+0x3C`).
    pub actor_3c: u32,
    /// Actor-model field after the array (`sub+0x40`).
    pub actor_40: u32,
}

impl CharacterRecord {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            name_raw: make_fixed(name),
            stats: [0; 10],
            hp: 1,
            max_hp: 1,
            secondary: [0; 2],
            ep: 0,
            flags: 0,
            field_3c: 0,
            profile_floats: [0.0; 25],
            gold: 0,
            field_a8: 0,
            field_ac: 0,
            field_b0: 0,
            stale_b4: [0u8; 76],
            inventory_refs: [-1; 25],
            inventory_capacity: 25,
            stale_165: [0u8; 15],
            held_refs: [-1; 3],
            equipment_refs: [-1; 19],
            sequence_id: 0,
            actor_tail: Vec::new(),
            actor_3c: 0,
            actor_40: 0,
        }
    }

    /// Second NUL-terminated string stored after the first one in the 24-byte
    /// name buffer (record 0 holds `P\0name\0...`).
    pub fn secondary_name(&self) -> String {
        let Some(first) = self.name_raw.iter().position(|&b| b == 0) else {
            return String::new();
        };
        let rest = &self.name_raw[first + 1..];
        decode_fixed_lossy(rest)
    }

    pub fn tail_count(&self) -> u32 {
        self.actor_tail.len() as u32
    }

    fn parse_base(base: &[u8], offset: usize) -> Result<Self, SaveError> {
        if base.len() != P_BASE_SIZE {
            return Err(corrupt(FILE, offset, "P record base has wrong size"));
        }
        let name_raw: [u8; 24] = base[0x00..0x18]
            .try_into()
            .map_err(|_| corrupt(FILE, offset, "P record name slice"))?;
        let name = decode_fixed_cstr(&name_raw, FILE, offset, "P record name")?;
        let mut stats = [0u16; 10];
        for (index, slot) in stats.iter_mut().enumerate() {
            *slot = le_u16(base, 0x18 + index * 2);
        }
        let mut profile_floats = [0.0f32; 25];
        for (index, slot) in profile_floats.iter_mut().enumerate() {
            let pos = 0x40 + index * 4;
            let value = le_f32(base, pos);
            validate_finite(value, FILE, offset + pos, "P profile float")?;
            *slot = value;
        }
        let inventory_refs = read_array_i32::<25>(base, 0x100);
        let held_refs = read_array_i32::<3>(base, 0x174);
        let equipment_refs = read_array_i32::<19>(base, 0x180);
        let mut stale_b4 = [0u8; 76];
        stale_b4.copy_from_slice(&base[0xB4..0x100]);
        let mut stale_165 = [0u8; 15];
        stale_165.copy_from_slice(&base[0x165..0x174]);
        Ok(Self {
            name,
            name_raw,
            stats,
            hp: le_i16(base, 0x2C),
            max_hp: le_i16(base, 0x2E),
            secondary: [le_i16(base, 0x30), le_i16(base, 0x32)],
            ep: le_u32(base, 0x34),
            flags: le_u32(base, 0x38),
            field_3c: le_u32(base, 0x3C),
            profile_floats,
            gold: le_u32(base, 0xA4),
            field_a8: le_u32(base, 0xA8),
            field_ac: le_u32(base, 0xAC),
            field_b0: le_u32(base, 0xB0),
            stale_b4,
            inventory_refs,
            inventory_capacity: base[0x164],
            stale_165,
            held_refs,
            equipment_refs,
            sequence_id: le_u32(base, 0x1CC),
            actor_tail: Vec::new(),
            actor_3c: 0,
            actor_40: 0,
        })
    }

    /// Build the raw `0x1D0`-byte P base record (without actor tail) from the
    /// parsed fields, preserving raw name bytes and stale blocks. Used by the
    /// session loader to seed entity raw-record templates.
    pub fn base_bytes(&self) -> Result<[u8; P_BASE_SIZE], SaveError> {
        let name_raw = sync_fixed(&self.name, &self.name_raw, FILE, "P record name")?;
        for value in &self.profile_floats {
            validate_finite(*value, FILE, 0, "P profile float")?;
        }
        let mut out = [0u8; P_BASE_SIZE];
        out[0x00..0x18].copy_from_slice(&name_raw);
        for (index, value) in self.stats.iter().enumerate() {
            let offset = 0x18 + index * 2;
            out[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        out[0x2C..0x2E].copy_from_slice(&self.hp.to_le_bytes());
        out[0x2E..0x30].copy_from_slice(&self.max_hp.to_le_bytes());
        out[0x30..0x32].copy_from_slice(&self.secondary[0].to_le_bytes());
        out[0x32..0x34].copy_from_slice(&self.secondary[1].to_le_bytes());
        out[0x34..0x38].copy_from_slice(&self.ep.to_le_bytes());
        out[0x38..0x3C].copy_from_slice(&self.flags.to_le_bytes());
        out[0x3C..0x40].copy_from_slice(&self.field_3c.to_le_bytes());
        for (index, value) in self.profile_floats.iter().enumerate() {
            let offset = 0x40 + index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        out[0xA4..0xA8].copy_from_slice(&self.gold.to_le_bytes());
        out[0xA8..0xAC].copy_from_slice(&self.field_a8.to_le_bytes());
        out[0xAC..0xB0].copy_from_slice(&self.field_ac.to_le_bytes());
        out[0xB0..0xB4].copy_from_slice(&self.field_b0.to_le_bytes());
        out[0xB4..0x100].copy_from_slice(&self.stale_b4);
        for (index, value) in self.inventory_refs.iter().enumerate() {
            let offset = 0x100 + index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        out[0x164] = self.inventory_capacity;
        out[0x165..0x174].copy_from_slice(&self.stale_165);
        for (index, value) in self.held_refs.iter().enumerate() {
            let offset = 0x174 + index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        for (index, value) in self.equipment_refs.iter().enumerate() {
            let offset = 0x180 + index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        out[0x1CC..0x1D0].copy_from_slice(&self.sequence_id.to_le_bytes());
        Ok(out)
    }

    fn write_to(&self, out: &mut Vec<u8>) -> Result<(), SaveError> {
        let base = self.base_bytes()?;
        out.extend_from_slice(&base);
        let count = u32::try_from(self.actor_tail.len())
            .map_err(|_| corrupt(FILE, 0, "P actor tail is too long"))?;
        write_u32(out, count);
        for value in &self.actor_tail {
            write_u32(out, *value);
        }
        write_u32(out, self.actor_3c);
        write_u32(out, self.actor_40);
        Ok(())
    }
}

/// Door state byte at record offset `+0x91`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoorState {
    Open,
    Closed,
    Locked,
    Closing,
    Opening,
    Locking,
}

impl DoorState {
    pub fn from_byte(value: u8) -> Option<Self> {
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

    pub fn to_byte(self) -> u8 {
        match self {
            Self::Open => 0,
            Self::Closed => 1,
            Self::Locked => 2,
            Self::Closing => 4,
            Self::Opening => 8,
            Self::Locking => 0x10,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Closed => "closed",
            Self::Locked => "locked",
            Self::Closing => "closing",
            Self::Opening => "opening",
            Self::Locking => "locking",
        }
    }
}

/// One 36-byte door component.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorComponent {
    pub id: u32,
    /// Closed position in 24.8 fixed point (`value / 256.0`).
    pub pos_a: [i32; 3],
    /// Open position in 24.8 fixed point.
    pub pos_b: [i32; 3],
    pub angle_a: f32,
    pub angle_b: f32,
}

impl DoorComponent {
    pub const FIXED_SCALE: f32 = 256.0;

    pub fn pos_a_world(&self) -> [f32; 3] {
        [
            self.pos_a[0] as f32 / Self::FIXED_SCALE,
            self.pos_a[1] as f32 / Self::FIXED_SCALE,
            self.pos_a[2] as f32 / Self::FIXED_SCALE,
        ]
    }

    pub fn pos_b_world(&self) -> [f32; 3] {
        [
            self.pos_b[0] as f32 / Self::FIXED_SCALE,
            self.pos_b[1] as f32 / Self::FIXED_SCALE,
            self.pos_b[2] as f32 / Self::FIXED_SCALE,
        ]
    }

    /// Interpolate using the engine's closed ratio `f` (0 = open pose B,
    /// 1 = closed pose A) and return truncated fixed-point coordinates plus the
    /// wrapped angle.
    pub fn interpolate_fixed(&self, closed_ratio: f32) -> ([i32; 3], f32) {
        let f = if closed_ratio.is_finite() {
            closed_ratio
        } else {
            0.0
        };
        let mut pos = [0i32; 3];
        for axis in 0..3 {
            let b = self.pos_b[axis] as f32;
            let a = self.pos_a[axis] as f32;
            pos[axis] = (b + (a - b) * f) as i32;
        }
        let diff = wrap_angle(self.angle_a - self.angle_b);
        let angle = self.angle_b + diff * f;
        (pos, angle)
    }
}

fn wrap_angle(mut value: f32) -> f32 {
    const PI: f32 = std::f32::consts::PI;
    const TWO_PI: f32 = std::f32::consts::TAU;
    while value > PI {
        value -= TWO_PI;
    }
    while value < -PI {
        value += TWO_PI;
    }
    value
}

impl DoorComponent {
    fn to_bytes(self) -> [u8; DOOR_COMPONENT_SIZE] {
        let mut out = [0u8; DOOR_COMPONENT_SIZE];
        out[0..4].copy_from_slice(&self.id.to_le_bytes());
        for axis in 0..3 {
            let offset = 4 + axis * 4;
            out[offset..offset + 4].copy_from_slice(&self.pos_a[axis].to_le_bytes());
            let offset = 0x10 + axis * 4;
            out[offset..offset + 4].copy_from_slice(&self.pos_b[axis].to_le_bytes());
        }
        out[0x1C..0x20].copy_from_slice(&self.angle_a.to_le_bytes());
        out[0x20..0x24].copy_from_slice(&self.angle_b.to_le_bytes());
        out
    }

    fn parse(block: &[u8], offset: usize) -> Result<Self, SaveError> {
        if block.len() != DOOR_COMPONENT_SIZE {
            return Err(corrupt(FILE, offset, "door component has wrong size"));
        }
        let angle_a = le_f32(block, 0x1C);
        let angle_b = le_f32(block, 0x20);
        validate_finite(angle_a, FILE, offset + 0x1C, "door angle_a")?;
        validate_finite(angle_b, FILE, offset + 0x20, "door angle_b")?;
        Ok(Self {
            id: le_u32(block, 0),
            pos_a: [
                le_i32(block, 0x04),
                le_i32(block, 0x08),
                le_i32(block, 0x0C),
            ],
            pos_b: [
                le_i32(block, 0x10),
                le_i32(block, 0x14),
                le_i32(block, 0x18),
            ],
            angle_a,
            angle_b,
        })
    }
}

/// One 224-byte D-section door record.
#[derive(Debug, Clone, PartialEq)]
pub struct DoorRecord {
    pub components: [DoorComponent; 4],
    /// Populated component slot count at `+0x90`.
    pub component_slots: u8,
    pub state: DoorState,
    /// Door flags byte at `+0x92` (bit 0 = `NotADoor`).
    pub door_flags: u8,
    pub pad_93: u8,
    pub name: String,
    pub name_raw: [u8; 32],
    /// Open/close speed at `+0xB4` (script speed / 10000).
    pub speed: f32,
    /// Closed ratio at `+0xB8` (0.0 open, 1.0 closed).
    pub closed_ratio: f32,
    pub reserved_bc: u8,
    pub map: String,
    pub map_raw: [u8; 32],
    pub tail_pad: [u8; 3],
}

impl DoorRecord {
    pub fn new(name: &str, map: &str) -> Self {
        let component = DoorComponent {
            id: 0,
            pos_a: [0; 3],
            pos_b: [0; 3],
            angle_a: 0.0,
            angle_b: 0.0,
        };
        Self {
            components: [component; 4],
            component_slots: 0,
            state: DoorState::Closed,
            door_flags: 0,
            pad_93: 0,
            name: name.to_owned(),
            name_raw: make_fixed(name),
            speed: 0.03,
            closed_ratio: 1.0,
            reserved_bc: 0,
            map: map.to_owned(),
            map_raw: make_fixed(map),
            tail_pad: [0u8; 3],
        }
    }

    fn parse(record: &[u8], offset: usize) -> Result<Self, SaveError> {
        if record.len() != D_RECORD_SIZE {
            return Err(corrupt(FILE, offset, "D record has wrong size"));
        }
        let mut components = [DoorComponent {
            id: 0,
            pos_a: [0; 3],
            pos_b: [0; 3],
            angle_a: 0.0,
            angle_b: 0.0,
        }; 4];
        for (slot, component) in components.iter_mut().enumerate() {
            let start = slot * DOOR_COMPONENT_SIZE;
            *component =
                DoorComponent::parse(&record[start..start + DOOR_COMPONENT_SIZE], offset + start)?;
        }
        let component_slots = record[0x90];
        if component_slots > 4 {
            return Err(corrupt(
                FILE,
                offset + 0x90,
                format!("door component slot count {component_slots} exceeds 4"),
            ));
        }
        let state = DoorState::from_byte(record[0x91]).ok_or_else(|| {
            corrupt(
                FILE,
                offset + 0x91,
                format!("unknown door state {}", record[0x91]),
            )
        })?;
        let name_raw: [u8; 32] = record[0x94..0xB4]
            .try_into()
            .map_err(|_| corrupt(FILE, offset + 0x94, "door name slice"))?;
        let name = decode_fixed_cstr(&name_raw, FILE, offset + 0x94, "door name")?;
        let speed = le_f32(record, 0xB4);
        let closed_ratio = le_f32(record, 0xB8);
        validate_finite(speed, FILE, offset + 0xB4, "door speed")?;
        validate_finite(closed_ratio, FILE, offset + 0xB8, "door closed ratio")?;
        let map_raw: [u8; 32] = record[0xBD..0xDD]
            .try_into()
            .map_err(|_| corrupt(FILE, offset + 0xBD, "door map slice"))?;
        let map = decode_fixed_cstr(&map_raw, FILE, offset + 0xBD, "door map")?;
        let mut tail_pad = [0u8; 3];
        tail_pad.copy_from_slice(&record[0xDD..0xE0]);
        Ok(Self {
            components,
            component_slots,
            state,
            door_flags: record[0x92],
            pad_93: record[0x93],
            name,
            name_raw,
            speed,
            closed_ratio,
            reserved_bc: record[0xBC],
            map,
            map_raw,
            tail_pad,
        })
    }

    pub fn to_bytes(&self) -> Result<[u8; D_RECORD_SIZE], SaveError> {
        let name_raw = sync_fixed(&self.name, &self.name_raw, FILE, "door name")?;
        let map_raw = sync_fixed(&self.map, &self.map_raw, FILE, "door map")?;
        validate_finite(self.speed, FILE, 0, "door speed")?;
        validate_finite(self.closed_ratio, FILE, 0, "door closed ratio")?;
        let mut out = [0u8; D_RECORD_SIZE];
        for (slot, component) in self.components.iter().enumerate() {
            let start = slot * DOOR_COMPONENT_SIZE;
            out[start..start + DOOR_COMPONENT_SIZE].copy_from_slice(&component.to_bytes());
        }
        out[0x90] = self.component_slots;
        out[0x91] = self.state.to_byte();
        out[0x92] = self.door_flags;
        out[0x93] = self.pad_93;
        out[0x94..0xB4].copy_from_slice(&name_raw);
        out[0xB4..0xB8].copy_from_slice(&self.speed.to_le_bytes());
        out[0xB8..0xBC].copy_from_slice(&self.closed_ratio.to_le_bytes());
        out[0xBC] = self.reserved_bc;
        out[0xBD..0xDD].copy_from_slice(&map_raw);
        out[0xDD..0xE0].copy_from_slice(&self.tail_pad);
        Ok(out)
    }
}

/// `CAM` section: four float triples plus a preserved 32-byte tail.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraSection {
    pub triples: [[f32; 3]; 4],
    pub tail: [u8; 32],
}

impl Default for CameraSection {
    fn default() -> Self {
        Self {
            triples: [[0.0; 3]; 4],
            tail: [0u8; 32],
        }
    }
}

impl CameraSection {
    fn to_bytes(&self) -> Result<[u8; CAMERA_BYTES], SaveError> {
        let mut out = [0u8; CAMERA_BYTES];
        for (triple_index, triple) in self.triples.iter().enumerate() {
            for (axis, value) in triple.iter().enumerate() {
                validate_finite(*value, FILE, 0, "camera float")?;
                let offset = triple_index * 12 + axis * 4;
                out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        out[48..80].copy_from_slice(&self.tail);
        Ok(out)
    }
}

/// `MISC` section with its variable-length blocks modeled in order.
#[derive(Debug, Clone, PartialEq)]
pub struct MiscSection {
    pub prefix: [u8; 6],
    pub field_06: i32,
    pub count1: u32,
    pub list1: Vec<u8>,
    pub clock: f64,
    pub dwords_14: [u32; 4],
    pub byte_26: u8,
    pub byte_27: u8,
    pub field_28: u32,
    pub count2: u32,
    pub list2: Vec<u8>,
    pub value_30: u32,
    pub count3: u32,
    pub list3: Vec<u8>,
    pub tail: [u32; 7],
}

impl Default for MiscSection {
    fn default() -> Self {
        Self {
            prefix: [0u8; 6],
            field_06: -1,
            count1: 0,
            list1: Vec::new(),
            clock: 0.01,
            dwords_14: [0; 4],
            byte_26: 0,
            byte_27: 1,
            field_28: 0,
            count2: 0,
            list2: Vec::new(),
            value_30: 10_004,
            count3: 0,
            list3: Vec::new(),
            tail: [0; 7],
        }
    }
}

impl MiscSection {
    fn parse(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let prefix = cur.array::<6>("MISC prefix")?;
        let field_06 = cur.i32("MISC field_06")?;
        let count1 = cur.u32("MISC count1")?;
        let count1_usize = cur.check_records(count1, 4, "MISC list1")?;
        let list1 = cur.take(count1_usize * 4, "MISC list1")?.to_vec();
        let clock = cur.f64("MISC clock")?;
        validate_finite_f64(clock, FILE, cur.pos.saturating_sub(8), "MISC clock")?;
        let mut dwords_14 = [0u32; 4];
        for slot in &mut dwords_14 {
            *slot = cur.u32("MISC dword")?;
        }
        let byte_26 = cur.u8("MISC byte_26")?;
        let byte_27 = cur.u8("MISC byte_27")?;
        let field_28 = cur.u32("MISC field_28")?;
        let count2 = cur.u32("MISC count2")?;
        let count2_usize = cur.check_records(count2, 4, "MISC list2")?;
        let list2 = cur.take(count2_usize * 4, "MISC list2")?.to_vec();
        let value_30 = cur.u32("MISC value_30")?;
        let count3 = cur.u32("MISC count3")?;
        let count3_usize = cur.check_records(count3, 0x2AC, "MISC list3")?;
        let list3 = cur.take(count3_usize * 0x2AC, "MISC list3")?.to_vec();
        let mut tail = [0u32; 7];
        for slot in &mut tail {
            *slot = cur.u32("MISC tail dword")?;
        }
        Ok(Self {
            prefix,
            field_06,
            count1,
            list1,
            clock,
            dwords_14,
            byte_26,
            byte_27,
            field_28,
            count2,
            list2,
            value_30,
            count3,
            list3,
            tail,
        })
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        validate_finite_f64(self.clock, FILE, 0, "MISC clock")?;
        if self.list1.len() != self.count1 as usize * 4 {
            return Err(corrupt(FILE, 0, "MISC list1 length does not match count1"));
        }
        if self.list2.len() != self.count2 as usize * 4 {
            return Err(corrupt(FILE, 0, "MISC list2 length does not match count2"));
        }
        if self.list3.len() != self.count3 as usize * 0x2AC {
            return Err(corrupt(FILE, 0, "MISC list3 length does not match count3"));
        }
        let mut out = Vec::new();
        out.extend_from_slice(&self.prefix);
        write_i32(&mut out, self.field_06);
        write_u32(&mut out, self.count1);
        out.extend_from_slice(&self.list1);
        write_f64(&mut out, self.clock);
        for value in self.dwords_14 {
            write_u32(&mut out, value);
        }
        out.push(self.byte_26);
        out.push(self.byte_27);
        write_u32(&mut out, self.field_28);
        write_u32(&mut out, self.count2);
        out.extend_from_slice(&self.list2);
        write_u32(&mut out, self.value_30);
        write_u32(&mut out, self.count3);
        out.extend_from_slice(&self.list3);
        for value in self.tail {
            write_u32(&mut out, value);
        }
        Ok(out)
    }
}

/// One `EM` record (13 dwords).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmRecord {
    pub words: [i32; 13],
}

impl EmRecord {
    /// The three lookup-table indices stored at record offsets `+0x28`, `+0x2C`,
    /// and `+0x30`.
    pub fn table_refs(&self) -> [i32; 3] {
        [self.words[10], self.words[11], self.words[12]]
    }
}

/// `EM` section.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmSection {
    pub records: Vec<EmRecord>,
}

impl EmSection {
    fn parse(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let count = cur.u32("EM record count")?;
        let count = cur.check_records(count, EM_RECORD_SIZE, "EM record")?;
        let mut records = Vec::with_capacity(count);
        for _ in 0..count {
            let offset = cur.pos;
            let mut words = [0i32; 13];
            for (index, slot) in words.iter_mut().enumerate() {
                *slot = cur.i32("EM record word")?;
                if (4..=6).contains(&index) {
                    let value = f32::from_bits(*slot as u32);
                    validate_finite(value, FILE, offset + index * 4, "EM coordinate float")?;
                }
            }
            records.push(EmRecord { words });
        }
        Ok(Self { records })
    }

    fn write_to(&self, out: &mut Vec<u8>) -> Result<(), SaveError> {
        let count = u32::try_from(self.records.len())
            .map_err(|_| corrupt(FILE, 0, "EM record count overflow"))?;
        write_u32(out, count);
        for record in &self.records {
            for value in record.words {
                write_i32(out, value);
            }
        }
        Ok(())
    }
}

/// One raw 0x278-byte `L` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LRecord {
    pub raw: [u8; L_RECORD_SIZE],
}

/// One `L` group (a count followed by records).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LGroup {
    pub records: Vec<LRecord>,
}

/// `L` section: a sequence of per-group counts and records until `LEND`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LSection {
    pub groups: Vec<LGroup>,
}

impl LSection {
    fn parse(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let mut groups = Vec::new();
        loop {
            if cur.peek_starts_with(b"LEND") {
                break;
            }
            if cur.remaining() < 4 {
                return Err(SaveError::Truncated {
                    file: FILE,
                    offset: cur.pos,
                    needed: 4,
                    available: cur.remaining(),
                });
            }
            let count = cur.u32("L group record count")?;
            let count = cur.check_records(count, L_RECORD_SIZE, "L record")?;
            let mut records = Vec::with_capacity(count);
            for _ in 0..count {
                let raw = cur.array::<L_RECORD_SIZE>("L record")?;
                records.push(LRecord { raw });
            }
            groups.push(LGroup { records });
        }
        Ok(Self { groups })
    }

    fn write_to(&self, out: &mut Vec<u8>) -> Result<(), SaveError> {
        for group in &self.groups {
            let count = u32::try_from(group.records.len())
                .map_err(|_| corrupt(FILE, 0, "L group record count overflow"))?;
            write_u32(out, count);
            for record in &group.records {
                out.extend_from_slice(&record.raw);
            }
        }
        Ok(())
    }
}

/// `MAC` section with its fixed two record arrays and two trailing words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacSection {
    pub records_a: Vec<[u8; MAC_RECORD_A_SIZE]>,
    pub records_b: Vec<[u8; MAC_RECORD_B_SIZE]>,
    pub trailing: [u16; 2],
}

impl Default for MacSection {
    fn default() -> Self {
        Self {
            records_a: vec![[0u8; MAC_RECORD_A_SIZE]; MAC_RECORDS_A],
            records_b: vec![[0u8; MAC_RECORD_B_SIZE]; MAC_RECORDS_B],
            trailing: [0; 2],
        }
    }
}

impl MacSection {
    fn parse(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let mut records_a = Vec::with_capacity(MAC_RECORDS_A);
        for _ in 0..MAC_RECORDS_A {
            records_a.push(cur.array::<MAC_RECORD_A_SIZE>("MAC record A")?);
        }
        let mut records_b = Vec::with_capacity(MAC_RECORDS_B);
        for _ in 0..MAC_RECORDS_B {
            records_b.push(cur.array::<MAC_RECORD_B_SIZE>("MAC record B")?);
        }
        let trailing = [cur.u16("MAC trailing word")?, cur.u16("MAC trailing word")?];
        Ok(Self {
            records_a,
            records_b,
            trailing,
        })
    }

    fn write_to(&self, out: &mut Vec<u8>) -> Result<(), SaveError> {
        if self.records_a.len() != MAC_RECORDS_A {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "MAC requires {MAC_RECORDS_A} type-A records, found {}",
                    self.records_a.len()
                ),
            ));
        }
        if self.records_b.len() != MAC_RECORDS_B {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "MAC requires {MAC_RECORDS_B} type-B records, found {}",
                    self.records_b.len()
                ),
            ));
        }
        for record in &self.records_a {
            out.extend_from_slice(record);
        }
        for record in &self.records_b {
            out.extend_from_slice(record);
        }
        write_u16(out, self.trailing[0]);
        write_u16(out, self.trailing[1]);
        Ok(())
    }
}

/// `MINE` section: seven raw records, a pair table, and a final dword.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MineSection {
    pub records: Vec<[u8; MINE_RECORD_SIZE]>,
    pub pairs: Vec<(u32, u32)>,
    pub final_word: u32,
}

impl Default for MineSection {
    fn default() -> Self {
        Self {
            records: vec![[0u8; MINE_RECORD_SIZE]; MINE_RECORD_COUNT],
            pairs: Vec::new(),
            final_word: 0,
        }
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

impl MineSection {
    fn parse_after_start(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let mut records = Vec::with_capacity(MINE_RECORD_COUNT);
        for _ in 0..MINE_RECORD_COUNT {
            records.push(cur.array::<MINE_RECORD_SIZE>("MINE record")?);
        }
        let rest = cur
            .bytes
            .get(cur.pos..)
            .ok_or_else(|| corrupt(FILE, cur.pos, "invalid MINE offset"))?;
        let Some(relative) = find_subslice(rest, b"MINEENDLINTERSTART") else {
            return Err(corrupt(
                FILE,
                cur.pos,
                "missing MINEEND/LINTERSTART marker after MINE payload",
            ));
        };
        if relative < 4 || (relative - 4) % 8 != 0 {
            return Err(corrupt(
                FILE,
                cur.pos,
                "MINE pair table length is not a whole number of pairs plus final dword",
            ));
        }
        let pair_count = (relative - 4) / 8;
        let mut pairs = Vec::with_capacity(pair_count);
        for _ in 0..pair_count {
            let a = cur.u32("MINE pair first word")?;
            let b = cur.u32("MINE pair second word")?;
            pairs.push((a, b));
        }
        let final_word = cur.u32("MINE final word")?;
        cur.expect(b"MINEEND", "MINEEND")?;
        cur.expect(b"LINTERSTART", "LINTERSTART")?;
        Ok(Self {
            records,
            pairs,
            final_word,
        })
    }

    fn write_to(&self, out: &mut Vec<u8>) -> Result<(), SaveError> {
        if self.records.len() != MINE_RECORD_COUNT {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "MINE requires {MINE_RECORD_COUNT} records, found {}",
                    self.records.len()
                ),
            ));
        }
        for record in &self.records {
            out.extend_from_slice(record);
        }
        for (a, b) in &self.pairs {
            write_u32(out, *a);
            write_u32(out, *b);
        }
        write_u32(out, self.final_word);
        Ok(())
    }
}

/// `LINTER` section: queued message count plus the fixed 4 KiB buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinterSection {
    pub count: u32,
    pub buffer: Vec<u8>,
}

impl Default for LinterSection {
    fn default() -> Self {
        Self {
            count: 0,
            buffer: vec![0u8; LINTER_BUFFER_SIZE],
        }
    }
}

impl LinterSection {
    fn parse(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let count_offset = cur.pos;
        let count = cur.u32("LINTER count")?;
        if count > LINTER_MAX_ENTRIES {
            return Err(corrupt(
                FILE,
                count_offset,
                format!("LINTER message count {count} exceeds {LINTER_MAX_ENTRIES}"),
            ));
        }
        let buffer = cur.take(LINTER_BUFFER_SIZE, "LINTER buffer")?.to_vec();
        Ok(Self { count, buffer })
    }

    fn write_to(&self, out: &mut Vec<u8>) -> Result<(), SaveError> {
        if self.count > LINTER_MAX_ENTRIES {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "LINTER message count {} exceeds {LINTER_MAX_ENTRIES}",
                    self.count
                ),
            ));
        }
        if self.buffer.len() != LINTER_BUFFER_SIZE {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "LINTER buffer must be {LINTER_BUFFER_SIZE} bytes, found {}",
                    self.buffer.len()
                ),
            ));
        }
        write_u32(out, self.count);
        out.extend_from_slice(&self.buffer);
        Ok(())
    }
}

/// One 4056-byte shop record.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopRecord {
    pub name: String,
    pub name_raw: [u8; 32],
    pub field_20: u16,
    pub field_22: u16,
    pub scalar_24: f32,
    pub scalar_28: f32,
    /// 1000 stock object indices at `+0x2C` (`-1` means null).
    pub stock_refs: Vec<i32>,
    /// Stock item count at `+0xFCC` (stored as a dword).
    pub item_count: u32,
    pub tail_pad: [u8; 8],
}

impl ShopRecord {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            name_raw: make_fixed(name),
            field_20: 0,
            field_22: 0,
            scalar_24: 0.0,
            scalar_28: 1.0,
            stock_refs: vec![0; SHOP_STOCK_CAPACITY],
            item_count: 0,
            tail_pad: [0u8; 8],
        }
    }

    fn parse(record: &[u8], offset: usize) -> Result<Self, SaveError> {
        if record.len() != SHOP_RECORD_SIZE {
            return Err(corrupt(FILE, offset, "shop record has wrong size"));
        }
        let name_raw: [u8; 32] = record[0x00..0x20]
            .try_into()
            .map_err(|_| corrupt(FILE, offset, "shop name slice"))?;
        let name = decode_fixed_cstr(&name_raw, FILE, offset, "shop name")?;
        let scalar_24 = le_f32(record, 0x24);
        let scalar_28 = le_f32(record, 0x28);
        validate_finite(scalar_24, FILE, offset + 0x24, "shop scalar_24")?;
        validate_finite(scalar_28, FILE, offset + 0x28, "shop scalar_28")?;
        let mut stock_refs = Vec::with_capacity(SHOP_STOCK_CAPACITY);
        for index in 0..SHOP_STOCK_CAPACITY {
            stock_refs.push(le_i32(record, 0x2C + index * 4));
        }
        let item_count = le_u32(record, 0xFCC);
        if item_count as usize > SHOP_STOCK_CAPACITY {
            return Err(corrupt(
                FILE,
                offset + 0xFCC,
                format!("shop item count {item_count} exceeds {SHOP_STOCK_CAPACITY}"),
            ));
        }
        let mut tail_pad = [0u8; 8];
        tail_pad.copy_from_slice(&record[0xFD0..0xFD8]);
        Ok(Self {
            name,
            name_raw,
            field_20: le_u16(record, 0x20),
            field_22: le_u16(record, 0x22),
            scalar_24,
            scalar_28,
            stock_refs,
            item_count,
            tail_pad,
        })
    }

    fn to_record_bytes(&self) -> Result<[u8; SHOP_RECORD_SIZE], SaveError> {
        let name_raw = sync_fixed(&self.name, &self.name_raw, FILE, "shop name")?;
        validate_finite(self.scalar_24, FILE, 0, "shop scalar_24")?;
        validate_finite(self.scalar_28, FILE, 0, "shop scalar_28")?;
        if self.stock_refs.len() != SHOP_STOCK_CAPACITY {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "shop stock array must have {SHOP_STOCK_CAPACITY} entries, found {}",
                    self.stock_refs.len()
                ),
            ));
        }
        if self.item_count as usize > SHOP_STOCK_CAPACITY {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "shop item count {} exceeds {SHOP_STOCK_CAPACITY}",
                    self.item_count
                ),
            ));
        }
        let mut out = [0u8; SHOP_RECORD_SIZE];
        out[0x00..0x20].copy_from_slice(&name_raw);
        out[0x20..0x22].copy_from_slice(&self.field_20.to_le_bytes());
        out[0x22..0x24].copy_from_slice(&self.field_22.to_le_bytes());
        out[0x24..0x28].copy_from_slice(&self.scalar_24.to_le_bytes());
        out[0x28..0x2C].copy_from_slice(&self.scalar_28.to_le_bytes());
        for (index, value) in self.stock_refs.iter().enumerate() {
            let offset = 0x2C + index * 4;
            out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        out[0xFCC..0xFD0].copy_from_slice(&self.item_count.to_le_bytes());
        out[0xFD0..0xFD8].copy_from_slice(&self.tail_pad);
        Ok(out)
    }
}

/// `AD` section: seven object references interleaved with eight raw dwords.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdSection {
    pub refs: [i32; 7],
    pub raw: [u32; 8],
}

impl Default for AdSection {
    fn default() -> Self {
        Self {
            refs: [-1; 7],
            raw: [0; 8],
        }
    }
}

impl AdSection {
    pub fn words(&self) -> [u32; AD_WORD_COUNT] {
        [
            self.refs[0] as u32,
            self.raw[0],
            self.refs[1] as u32,
            self.raw[1],
            self.refs[2] as u32,
            self.raw[2],
            self.refs[3] as u32,
            self.raw[3],
            self.refs[4] as u32,
            self.raw[4],
            self.refs[5] as u32,
            self.raw[5],
            self.refs[6] as u32,
            self.raw[6],
            self.raw[7],
        ]
    }

    pub fn from_words(words: [u32; AD_WORD_COUNT]) -> Self {
        Self {
            refs: [
                words[0] as i32,
                words[2] as i32,
                words[4] as i32,
                words[6] as i32,
                words[8] as i32,
                words[10] as i32,
                words[12] as i32,
            ],
            raw: [
                words[1], words[3], words[5], words[7], words[9], words[11], words[13], words[14],
            ],
        }
    }

    fn parse(cur: &mut Cursor<'_>) -> Result<Self, SaveError> {
        let mut words = [0u32; AD_WORD_COUNT];
        for slot in &mut words {
            *slot = cur.u32("AD word")?;
        }
        Ok(Self::from_words(words))
    }

    fn write_to(&self, out: &mut Vec<u8>) {
        for word in self.words() {
            write_u32(out, word);
        }
    }
}

/// Parsed `s_main.sav`.
#[derive(Debug, Clone, PartialEq)]
pub struct MainSave {
    pub header: SaveHeader,
    pub last_teleport: LastTeleport,
    pub release: ReleaseBlock,
    pub items: Vec<ItemRecord>,
    pub imid: ImidTable,
    pub characters: Vec<CharacterRecord>,
    pub doors: Vec<DoorRecord>,
    pub camera: CameraSection,
    pub misc: MiscSection,
    pub em: EmSection,
    pub l: LSection,
    pub mac: MacSection,
    pub mine: MineSection,
    pub linter: LinterSection,
    pub shops: Vec<ShopRecord>,
    pub ad: AdSection,
}

impl MainSave {
    /// Build a minimal valid save with empty sections and a default 128 x 128
    /// empty `IMID` grid.
    pub fn empty() -> Self {
        Self {
            header: SaveHeader::new("", ""),
            last_teleport: LastTeleport::new(0, ""),
            release: ReleaseBlock::from_marker("*RELEASE*"),
            items: Vec::new(),
            imid: ImidTable::empty_default(),
            characters: Vec::new(),
            doors: Vec::new(),
            camera: CameraSection::default(),
            misc: MiscSection::default(),
            em: EmSection::default(),
            l: LSection::default(),
            mac: MacSection::default(),
            mine: MineSection::default(),
            linter: LinterSection::default(),
            shops: Vec::new(),
            ad: AdSection::default(),
        }
    }

    /// Validate decoded dimensions, cross-record references, and entity
    /// identities before a load mutates live session state or a write replaces
    /// an existing file.
    pub fn validate(&self) -> Result<(), SaveError> {
        let item_count = self.items.len();
        self.imid.validate()?;
        if self.imid.width == 0 || self.imid.height == 0 {
            return Err(corrupt(
                FILE,
                0,
                format!(
                    "IMID grid has invalid dimensions {} x {}",
                    self.imid.width, self.imid.height
                ),
            ));
        }
        for (index, &cell) in self.imid.cells.iter().enumerate() {
            check_ref_value(FILE, None, &format!("IMID cell[{index}]"), cell, item_count)?;
        }

        for (index, item) in self.items.iter().enumerate() {
            check_ref_value(
                FILE,
                None,
                &format!("I record {index} next reference"),
                item.next,
                item_count,
            )?;
            for (slot, &value) in item.children.iter().enumerate() {
                check_ref_value(
                    FILE,
                    None,
                    &format!("I record {index} children[{slot}]"),
                    value,
                    item_count,
                )?;
            }
        }

        for (index, character) in self.characters.iter().enumerate() {
            for (slot, &value) in character.inventory_refs.iter().enumerate() {
                check_ref_value(
                    FILE,
                    None,
                    &format!(
                        "P record {index} ({}) inventory_refs[{slot}]",
                        character.name
                    ),
                    value,
                    item_count,
                )?;
            }
            for (slot, &value) in character.held_refs.iter().enumerate() {
                check_ref_value(
                    FILE,
                    None,
                    &format!("P record {index} ({}) held_refs[{slot}]", character.name),
                    value,
                    item_count,
                )?;
            }
            for (slot, &value) in character.equipment_refs.iter().enumerate() {
                check_ref_value(
                    FILE,
                    None,
                    &format!(
                        "P record {index} ({}) equipment_refs[{slot}]",
                        character.name
                    ),
                    value,
                    item_count,
                )?;
            }
        }

        for (index, door) in self.doors.iter().enumerate() {
            if door.component_slots > 4 {
                return Err(corrupt(
                    FILE,
                    0,
                    format!(
                        "D record {index} ({}) component slot count {} exceeds 4",
                        door.name, door.component_slots
                    ),
                ));
            }
        }

        for (index, shop) in self.shops.iter().enumerate() {
            if shop.stock_refs.len() != SHOP_STOCK_CAPACITY {
                return Err(corrupt(
                    FILE,
                    0,
                    format!(
                        "shop record {index} has {} stock slots, expected {SHOP_STOCK_CAPACITY}",
                        shop.stock_refs.len()
                    ),
                ));
            }
            if shop.item_count as usize > SHOP_STOCK_CAPACITY {
                return Err(corrupt(
                    FILE,
                    0,
                    format!(
                        "shop record {index} item count {} exceeds {SHOP_STOCK_CAPACITY}",
                        shop.item_count
                    ),
                ));
            }
            for slot in 0..shop.item_count as usize {
                check_ref_value(
                    FILE,
                    None,
                    &format!("SHOPS record {index} stock_refs[{slot}]"),
                    shop.stock_refs[slot],
                    item_count,
                )?;
            }
        }

        for (slot, &value) in self.ad.refs.iter().enumerate() {
            check_ref_value(FILE, None, &format!("AD refs[{slot}]"), value, item_count)?;
        }

        if !self.release.raw.starts_with(b"*RELEASE*\0") {
            return Err(corrupt(FILE, 0, "release block lacks *RELEASE* marker"));
        }
        Ok(())
    }

    /// Extra checks applied when a parsed save is about to be loaded into a
    /// live session, beyond the structural/reference checks in
    /// [`MainSave::validate`].
    ///
    /// Character script ids must be nonempty and unique, and door
    /// `(map, name)` pairs must be nonempty and unique so the entity store can
    /// apply the whole bundle after validation.
    pub fn validate_loadable(&self) -> Result<(), SaveError> {
        self.validate()?;
        let mut character_names = std::collections::BTreeSet::new();
        for (index, character) in self.characters.iter().enumerate() {
            if character.name.is_empty() {
                return Err(corrupt(
                    FILE,
                    0,
                    format!("P record {index} has an empty character name"),
                ));
            }
            let key = character.name.to_ascii_lowercase();
            if !character_names.insert(key) {
                return Err(corrupt(
                    FILE,
                    0,
                    format!("duplicate character name {:?} in P records", character.name),
                ));
            }
        }
        let mut door_keys = std::collections::BTreeSet::new();
        for (index, door) in self.doors.iter().enumerate() {
            if door.name.is_empty() {
                return Err(corrupt(
                    FILE,
                    0,
                    format!("D record {index} has an empty door name"),
                ));
            }
            if door.map.is_empty() {
                return Err(corrupt(
                    FILE,
                    0,
                    format!("D record {index} ({}) has an empty map name", door.name),
                ));
            }
            let key = (
                door.map.to_ascii_lowercase(),
                door.name.to_ascii_lowercase(),
            );
            if !door_keys.insert(key) {
                return Err(corrupt(
                    FILE,
                    0,
                    format!(
                        "duplicate door {:?} on map {:?} in D records",
                        door.name, door.map
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Parse an `s_main.sav` byte buffer.
    pub fn parse(bytes: &[u8]) -> Result<Self, SaveError> {
        parse_main_save(bytes)
    }

    /// Read and parse `s_main.sav` from a path.
    pub fn read(path: &Path) -> Result<Self, SaveError> {
        read_main_save(path)
    }

    /// Serialize to `s_main.sav` bytes.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        self.validate()?;
        let mut out = Vec::new();

        // Header
        out.extend_from_slice(b"HEADERSTART");
        let area_raw = sync_fixed(
            &self.header.area,
            &self.header.area_raw,
            FILE,
            "header area",
        )?;
        let map_raw = sync_fixed(
            &self.header.world_map,
            &self.header.world_map_raw,
            FILE,
            "header world map",
        )?;
        out.extend_from_slice(&area_raw);
        out.extend_from_slice(&map_raw);
        out.extend_from_slice(b"HEADEREND");

        // Last teleport
        out.extend_from_slice(b"LASTTELE_START\0");
        write_u32(&mut out, self.last_teleport.prefix);
        let name_bytes = self.last_teleport.name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| corrupt(FILE, 0, "last-teleport name is too long"))?;
        write_u16(&mut out, name_len);
        out.extend_from_slice(name_bytes);
        out.push(0);
        out.extend_from_slice(b"LASTTELE_END\0");

        // Release block
        if !self.release.raw.starts_with(b"*RELEASE*\0") {
            return Err(corrupt(FILE, 0, "release block lacks *RELEASE* marker"));
        }
        out.extend_from_slice(&self.release.raw);

        // I section
        out.extend_from_slice(b"ISTART");
        let item_count = u32::try_from(self.items.len())
            .map_err(|_| corrupt(FILE, 0, "I record count overflow"))?;
        write_u32(&mut out, item_count);
        for item in &self.items {
            out.extend_from_slice(&item.to_bytes()?);
        }
        out.extend_from_slice(b"IMID");
        self.imid.validate()?;
        for cell in &self.imid.cells {
            write_i32(&mut out, *cell);
        }
        out.extend_from_slice(b"IEND");

        // P section
        out.extend_from_slice(b"PSTART");
        let p_count = u32::try_from(self.characters.len())
            .map_err(|_| corrupt(FILE, 0, "P record count overflow"))?;
        write_u32(&mut out, p_count);
        out.extend_from_slice(b"PBODY");
        for character in &self.characters {
            character.write_to(&mut out)?;
        }
        out.extend_from_slice(b"PEND");

        // D section
        out.extend_from_slice(b"DSTART");
        let d_count = u32::try_from(self.doors.len())
            .map_err(|_| corrupt(FILE, 0, "D record count overflow"))?;
        write_u32(&mut out, d_count);
        out.extend_from_slice(b"DBODY");
        for door in &self.doors {
            out.extend_from_slice(&door.to_bytes()?);
        }
        out.extend_from_slice(b"DEND");

        // CAM
        out.extend_from_slice(b"CAMSTART");
        out.extend_from_slice(&self.camera.to_bytes()?);
        out.extend_from_slice(b"CAMEND");

        // MISC
        out.extend_from_slice(b"MISCSTART");
        out.extend_from_slice(&self.misc.to_bytes()?);
        out.extend_from_slice(b"MISCEND");

        // EM
        out.extend_from_slice(b"EMSTART");
        self.em.write_to(&mut out)?;
        out.extend_from_slice(b"EMEND");

        // L
        out.extend_from_slice(b"LSTART");
        self.l.write_to(&mut out)?;
        out.extend_from_slice(b"LEND");

        // MAC
        out.extend_from_slice(b"MACSTART");
        self.mac.write_to(&mut out)?;
        out.extend_from_slice(b"MACEND");

        // MINE
        out.extend_from_slice(b"MINESTART");
        self.mine.write_to(&mut out)?;
        out.extend_from_slice(b"MINEEND");

        // LINTER
        out.extend_from_slice(b"LINTERSTART");
        self.linter.write_to(&mut out)?;
        out.extend_from_slice(b"LINTEREND");

        // SHOPS
        out.extend_from_slice(b"SHOPSSTART");
        let shop_count =
            u32::try_from(self.shops.len()).map_err(|_| corrupt(FILE, 0, "shop count overflow"))?;
        write_u32(&mut out, shop_count);
        for shop in &self.shops {
            out.extend_from_slice(&shop.to_record_bytes()?);
        }
        out.extend_from_slice(b"SHOPSEND");

        // AD
        out.extend_from_slice(b"ADSTART");
        self.ad.write_to(&mut out);
        out.extend_from_slice(b"ADEND");

        Ok(out)
    }

    /// Write `s_main.sav` to a path with atomic replacement and backups.
    pub fn write(&self, path: &Path) -> Result<(), SaveError> {
        write_main_save(path, self)
    }

    /// Write `s_main.sav` with explicit hardening options.
    pub fn write_with_options(
        &self,
        path: &Path,
        options: &super::hardening::WriteOptions,
    ) -> Result<(), SaveError> {
        write_main_save_with_options(path, self, options)
    }

    /// Write `s_main.sav` atomically with rolling backups (the default policy).
    pub fn write_atomic(&self, path: &Path) -> Result<(), SaveError> {
        self.write(path)
    }

    /// Find a character by script id (case-insensitive).
    pub fn find_character(&self, name: &str) -> Option<&CharacterRecord> {
        self.characters
            .iter()
            .find(|character| character.name.eq_ignore_ascii_case(name))
    }

    /// Find the player character (`"P"`).
    pub fn player_character(&self) -> Option<&CharacterRecord> {
        self.find_character("P")
    }
}

fn parse_header(cur: &mut Cursor<'_>) -> Result<SaveHeader, SaveError> {
    cur.expect(b"HEADERSTART", "HEADERSTART")?;
    let area_offset = cur.pos;
    let area_raw = cur.array::<HEADER_AREA_BYTES>("header area")?;
    let area = decode_fixed_cstr(&area_raw, FILE, area_offset, "header area")?;
    let map_offset = cur.pos;
    let world_map_raw = cur.array::<HEADER_WORLD_MAP_BYTES>("header world map")?;
    let world_map = decode_fixed_cstr(&world_map_raw, FILE, map_offset, "header world map")?;
    cur.expect(b"HEADEREND", "HEADEREND")?;
    Ok(SaveHeader {
        area,
        world_map,
        area_raw,
        world_map_raw,
    })
}

fn parse_last_teleport(cur: &mut Cursor<'_>) -> Result<LastTeleport, SaveError> {
    cur.expect(b"LASTTELE_START\0", "LASTTELE_START")?;
    let prefix = cur.u32("last-teleport prefix")?;
    let length_offset = cur.pos;
    let declared_length = cur.u16("last-teleport length")?;
    let length = declared_length as usize;
    let bytes = cur.take(length + 1, "last-teleport name")?;
    if bytes[length] != 0 {
        return Err(corrupt(
            FILE,
            cur.pos - 1,
            "last-teleport name is missing its NUL terminator",
        ));
    }
    if bytes[..length].contains(&0) {
        return Err(corrupt(
            FILE,
            length_offset,
            "last-teleport declared length spans an embedded NUL",
        ));
    }
    let name = String::from_utf8_lossy(&bytes[..length]).into_owned();
    cur.expect(b"LASTTELE_END\0", "LASTTELE_END")?;
    Ok(LastTeleport {
        prefix,
        declared_length,
        name,
    })
}

fn find_imid_end(bytes: &[u8], start: usize) -> Result<usize, SaveError> {
    let mut index = start;
    while index.saturating_add(10) <= bytes.len() {
        if &bytes[index..index + 4] == b"IEND"
            && &bytes[index + 4..index + 10] == b"PSTART"
            && (index - start) % 4 == 0
        {
            return Ok(index);
        }
        index += 1;
    }
    Err(corrupt(
        FILE,
        start,
        "missing IEND/PSTART marker after IMID table",
    ))
}

fn parse_i_section(cur: &mut Cursor<'_>) -> Result<(Vec<ItemRecord>, ImidTable), SaveError> {
    cur.expect(b"ISTART", "ISTART")?;
    let count = cur.u32("I record count")?;
    let count = cur.check_records(count, I_RECORD_SIZE, "I record")?;
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        let offset = cur.pos;
        let record = cur.take(I_RECORD_SIZE, "I record")?;
        items.push(ItemRecord::parse(record, offset)?);
    }
    cur.expect(b"IMID", "IMID")?;
    let table_start = cur.pos;
    let table_end = find_imid_end(cur.bytes, table_start)?;
    let table_bytes = cur.take(table_end - table_start, "IMID table")?;
    let mut cells = Vec::with_capacity(table_bytes.len() / 4);
    for chunk in table_bytes.chunks_exact(4) {
        cells.push(i32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    let imid = ImidTable::from_cells(cells);
    cur.expect(b"IEND", "IEND")?;
    Ok((items, imid))
}

fn parse_p_section(cur: &mut Cursor<'_>) -> Result<Vec<CharacterRecord>, SaveError> {
    cur.expect(b"PSTART", "PSTART")?;
    let count = cur.u32("P record count")?;
    cur.expect(b"PBODY", "PBODY")?;
    let count = cur.check_records(count, P_BASE_SIZE + 12, "P record")?;
    let mut characters = Vec::with_capacity(count);
    for _ in 0..count {
        let offset = cur.pos;
        let base = cur.take(P_BASE_SIZE, "P record")?;
        let mut record = CharacterRecord::parse_base(base, offset)?;
        let tail_count = cur.u32("P actor tail count")?;
        let tail_count = cur.check_records(tail_count, 4, "P actor tail")?;
        let mut actor_tail = Vec::with_capacity(tail_count);
        for _ in 0..tail_count {
            actor_tail.push(cur.u32("P actor tail entry")?);
        }
        record.actor_tail = actor_tail;
        record.actor_3c = cur.u32("P actor field 3C")?;
        record.actor_40 = cur.u32("P actor field 40")?;
        characters.push(record);
    }
    cur.expect(b"PEND", "PEND")?;
    Ok(characters)
}

fn parse_d_section(cur: &mut Cursor<'_>) -> Result<Vec<DoorRecord>, SaveError> {
    cur.expect(b"DSTART", "DSTART")?;
    let count = cur.u32("D record count")?;
    cur.expect(b"DBODY", "DBODY")?;
    let count = cur.check_records(count, D_RECORD_SIZE, "D record")?;
    let mut doors = Vec::with_capacity(count);
    for _ in 0..count {
        let offset = cur.pos;
        let record = cur.take(D_RECORD_SIZE, "D record")?;
        doors.push(DoorRecord::parse(record, offset)?);
    }
    cur.expect(b"DEND", "DEND")?;
    Ok(doors)
}

fn parse_shops(cur: &mut Cursor<'_>) -> Result<Vec<ShopRecord>, SaveError> {
    cur.expect(b"SHOPSSTART", "SHOPSSTART")?;
    let count = cur.u32("shop count")?;
    let count = cur.check_records(count, SHOP_RECORD_SIZE, "shop record")?;
    let mut shops = Vec::with_capacity(count);
    for _ in 0..count {
        let offset = cur.pos;
        let record = cur.take(SHOP_RECORD_SIZE, "shop record")?;
        shops.push(ShopRecord::parse(record, offset)?);
    }
    cur.expect(b"SHOPSEND", "SHOPSEND")?;
    Ok(shops)
}

/// Parse an `s_main.sav` byte buffer.
pub fn parse_main_save(bytes: &[u8]) -> Result<MainSave, SaveError> {
    let mut cur = Cursor::new(bytes, FILE);
    let header = parse_header(&mut cur)?;
    let last_teleport = parse_last_teleport(&mut cur)?;
    let release_raw = cur.array::<RELEASE_BYTES>("release block")?;
    let release_marker = decode_fixed_cstr(
        &release_raw,
        FILE,
        cur.pos - RELEASE_BYTES,
        "release marker",
    )?;
    if release_marker != "*RELEASE*" {
        return Err(corrupt(
            FILE,
            cur.pos - RELEASE_BYTES,
            format!("unexpected release marker {release_marker:?}"),
        ));
    }
    let release = ReleaseBlock { raw: release_raw };

    let (items, imid) = parse_i_section(&mut cur)?;
    let characters = parse_p_section(&mut cur)?;
    let doors = parse_d_section(&mut cur)?;

    cur.expect(b"CAMSTART", "CAMSTART")?;
    let camera_offset = cur.pos;
    let camera_raw = cur.array::<CAMERA_BYTES>("CAM payload")?;
    let mut camera_triples = [[0.0f32; 3]; 4];
    for (triple_index, triple) in camera_triples.iter_mut().enumerate() {
        for (axis, slot) in triple.iter_mut().enumerate() {
            let offset = triple_index * 12 + axis * 4;
            let value = le_f32(&camera_raw, offset);
            validate_finite(value, FILE, camera_offset + offset, "camera float")?;
            *slot = value;
        }
    }
    let mut camera_tail = [0u8; 32];
    camera_tail.copy_from_slice(&camera_raw[48..80]);
    cur.expect(b"CAMEND", "CAMEND")?;
    let camera = CameraSection {
        triples: camera_triples,
        tail: camera_tail,
    };

    cur.expect(b"MISCSTART", "MISCSTART")?;
    let misc = MiscSection::parse(&mut cur)?;
    cur.expect(b"MISCEND", "MISCEND")?;

    cur.expect(b"EMSTART", "EMSTART")?;
    let em = EmSection::parse(&mut cur)?;
    cur.expect(b"EMEND", "EMEND")?;

    cur.expect(b"LSTART", "LSTART")?;
    let l = LSection::parse(&mut cur)?;
    cur.expect(b"LEND", "LEND")?;

    cur.expect(b"MACSTART", "MACSTART")?;
    let mac = MacSection::parse(&mut cur)?;
    cur.expect(b"MACEND", "MACEND")?;

    cur.expect(b"MINESTART", "MINESTART")?;
    let mine = MineSection::parse_after_start(&mut cur)?;

    let linter = LinterSection::parse(&mut cur)?;
    cur.expect(b"LINTEREND", "LINTEREND")?;

    let shops = parse_shops(&mut cur)?;

    cur.expect(b"ADSTART", "ADSTART")?;
    let ad = AdSection::parse(&mut cur)?;
    cur.expect(b"ADEND", "ADEND")?;

    if !cur.is_empty() {
        return Err(corrupt(
            FILE,
            cur.pos,
            format!("{} trailing byte(s) after ADEND", cur.remaining()),
        ));
    }

    let save = MainSave {
        header,
        last_teleport,
        release,
        items,
        imid,
        characters,
        doors,
        camera,
        misc,
        em,
        l,
        mac,
        mine,
        linter,
        shops,
        ad,
    };
    save.validate()?;
    Ok(save)
}

fn check_ref_value(
    file: &'static str,
    _offset: Option<usize>,
    what: &str,
    value: i32,
    item_count: usize,
) -> Result<(), SaveError> {
    if value == -1 {
        return Ok(());
    }
    if value < 0 || value as usize >= item_count {
        return Err(corrupt(
            file,
            0,
            format!("{what} references item {value}, but the save has {item_count} item record(s)"),
        ));
    }
    Ok(())
}

/// Read and parse an `s_main.sav` file.
pub fn read_main_save(path: &Path) -> Result<MainSave, SaveError> {
    let bytes = super::read_file(path)?;
    parse_main_save(&bytes)
}

/// Write an `s_main.sav` file with the default hardening policy.
pub fn write_main_save(path: &Path, save: &MainSave) -> Result<(), SaveError> {
    write_main_save_with_options(path, save, &super::hardening::WriteOptions::default())
}

/// Write an `s_main.sav` file with explicit hardening options.
pub fn write_main_save_with_options(
    path: &Path,
    save: &MainSave,
    options: &super::hardening::WriteOptions,
) -> Result<(), SaveError> {
    let bytes = save.to_bytes()?;
    super::write_file_with_options(path, &bytes, options)
}
